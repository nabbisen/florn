//! A built-in's quotas are the Host's maxima, and a built-in that faults ends the run (RFC 015
//! finding C-6; RFC 003 rule 19 and RFC 008 rule 19 as amended by PR-59; RFC 007 section 4.3,
//! `run.builtin-faulted`; checklist B-59). The kit's test domain has the two switches: its
//! `test/sink` built-in makes N effects on its first frame (`[test] builtin-effects`), or a call the
//! sink refuses (`[test] builtin-fault`, the fault-injection switch: no scenario of a domain a user
//! runs can reach it).
use florn_conformance::host::{self, faults, log_param, reports};
use florn_conformance::test_domain::{self as td};
use florn_host::{EndReason, Options};
use florn_kernel::FaultKind;
use florn_model::HostMaxima;

/// The effects of the `test/sink` built-in's first activation under the largest work the market's
/// venue bounds allow in one activation (RFC 015 finding C-6's example: 60,002).
const WORK: u64 = 60_002;

fn scenario(table: &str) -> String {
    let body = format!(
        "{}{}{}\n[test]\n{table}\n",
        td::prober(1, 1),
        td::sink(2),
        td::wire(100, &[(1, 0), (2, 0)], "delay = \"1ns\"")
    );
    td::text("builtin", 60, 4, &body)
}

fn options_with(effects_per_activation: u64) -> Options {
    Options {
        host: HostMaxima {
            effects_per_activation,
            ..HostMaxima::native()
        },
        ..host::options()
    }
}

fn run_of(table: &str, options: Options) -> host::Host {
    let mut run = td::try_start(&scenario(table), options).expect("starts");
    run.run_to_end();
    run
}

fn builtin_faulted(run: &host::Host) -> usize {
    run.log()
        .entries()
        .iter()
        .filter(|e| e.notification.code == "run.builtin-faulted")
        .count()
}

/// The `actor` of the first `run.builtin-faulted`, a name.
fn builtin_name(run: &host::Host) -> String {
    let e = run
        .log()
        .entries()
        .iter()
        .find(|e| e.notification.code == "run.builtin-faulted")
        .expect("the code");
    match e.notification.params.iter().find(|(k, _)| k == "actor") {
        Some((_, florn_control::Value::Name(n))) => n.clone(),
        other => panic!("a name: {other:?}"),
    }
}

#[test]
fn a_builtin_activation_at_the_hosts_maxima_commits() {
    // 60,002 effects in one activation: far beyond a guest's 1,000 and within the Host's 100,000.
    let run = run_of(&format!("builtin-effects = {WORK}"), host::options());
    assert_eq!(run.ended(), Some(EndReason::EndReached));
    assert_eq!(builtin_faulted(&run), 0);
    assert!(faults(&run).is_empty(), "{:?}", faults(&run));
    let first_frame: Vec<_> = reports(&run, 2, 1);
    assert!(
        first_frame.len() as u64 > WORK,
        "the first activation's {WORK} reports and the later frames' one each: {}",
        first_frame.len()
    );
}

#[test]
fn the_quota_is_the_hosts_and_not_a_constant() {
    // The same work under a Host whose maximum is lower: one more than the maximum faults, the
    // maximum itself commits.
    let fits = run_of("builtin-effects = 5000", options_with(5_000));
    assert_eq!(fits.ended(), Some(EndReason::EndReached));
    assert_eq!(builtin_faulted(&fits), 0);
    let over = run_of("builtin-effects = 5001", options_with(5_000));
    assert_eq!(over.ended(), Some(EndReason::HostFault));
    assert_eq!(builtin_faulted(&over), 1);
    assert_eq!(builtin_name(&over), "a2");
    let reason = log_param(&over, "run.builtin-faulted", "reason").expect("a reason");
    assert!(reason.starts_with("fault.quota"), "{reason}");
    assert!(reason.contains("5000"), "{reason}");
}

#[test]
fn the_fault_switch_ends_the_run_with_host_fault_and_the_code() {
    let run = run_of("builtin-fault = true", host::options());
    assert_eq!(run.ended(), Some(EndReason::HostFault));
    assert_eq!(builtin_faulted(&run), 1, "once");
    assert_eq!(builtin_name(&run), "a2", "it names the actor");
    let reason = log_param(&run, "run.builtin-faulted", "reason").expect("a reason");
    assert!(reason.starts_with("fault.contract"), "{reason}");
    assert!(reason.contains("test.fault-injection"), "{reason}");
    // The trace holds the fault of the activation, and the log the guest's `actor.faulted` is not
    // used for a built-in: there is no policy to apply.
    assert_eq!(
        faults(&run).iter().map(|f| (f.0, f.1)).collect::<Vec<_>>(),
        vec![(2, FaultKind::Contract)]
    );
    assert!(log_param(&run, "actor.faulted", "actor").is_none());
    // The run ended at the fault, not later: the prober's frames after it were never handled.
    assert!(run.kernel().now().tick < 60, "{:?}", run.kernel().now());
}

#[test]
fn no_run_without_the_switch_has_the_code() {
    for table in ["note = \"nothing\"", "builtin-fault = false"] {
        let run = run_of(table, host::options());
        assert_eq!(run.ended(), Some(EndReason::EndReached), "{table}");
        assert_eq!(builtin_faulted(&run), 0, "{table}");
    }
}

#[test]
fn the_switch_and_the_work_are_refused_when_they_are_not_what_they_say() {
    for table in [
        "builtin-fault = 1",
        "builtin-effects = 0",
        "builtin-effects = \"many\"",
    ] {
        let err = td::try_start(&scenario(table), host::options());
        assert!(err.is_err(), "{table}");
    }
}
