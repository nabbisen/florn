//! What a domain hears and may say (RFC 015 findings C-5 and C-7; RFC 008 rules 1, 5 and 14;
//! checklist B-60): a fault is heard in the instant it happens, a notice from a delivery and from a
//! built-in reaches the log, a request of `host-fault` ends the run, a delivery back to its own
//! sender draws no `flight`, and a `message` to a built-in is refused unless its domain accepts one.
//! The kit's test domain does what its `[test]` table says.
use florn_conformance::host::{self, reports, sends};
use florn_conformance::shipped;
use florn_conformance::test_domain::steps::STEP;
use florn_conformance::test_domain::{self as td};
use florn_host::domain::Composite;
use florn_host::{EndReason, Intervention};
use florn_kernel::World;
use florn_model::canonical::Encoder;
use florn_model::manifest::{ActorKind, DomainMap, DomainValue};

fn text(table: &str, wire_attrs: &str) -> String {
    td::text(
        "hooks",
        100,
        13,
        &format!(
            "{}{}{}{}\n[test]\n{table}\n",
            td::prober(1, 1),
            td::prober(2, 1),
            td::sink(3),
            td::wire(100, &[(1, 0), (2, 0), (3, 0)], wire_attrs)
        ),
    )
}

fn map(pairs: &[(&str, DomainValue)]) -> Vec<u8> {
    let mut m = DomainMap::new();
    for (k, v) in pairs {
        m.insert((*k).into(), v.clone());
    }
    let mut e = Encoder::default();
    florn_model::canonical::domain_map(&mut e, &m);
    e.finish()
}

/// Make actor 1 trap at `tick` by a step of the test domain's wire 100.
fn trap_at(text: &str, tick: u64) -> host::Host {
    let mut run = td::try_start(text, host::options()).unwrap_or_else(|e| panic!("{e}"));
    run.intervene_map(
        Some(tick),
        100,
        &map(&[
            ("kind", DomainValue::Text(STEP.into())),
            ("actor", DomainValue::Integer(1)),
            ("script", DomainValue::Text("open:0 eval:-1".into())),
        ]),
    )
    .unwrap_or_else(|n| panic!("{}", n.code));
    run.run_to_end();
    run
}

fn entries<'a>(
    run: &'a host::Host,
    code: &str,
    event: Option<&str>,
) -> Vec<(usize, &'a florn_control::Notification)> {
    run.log()
        .entries()
        .iter()
        .enumerate()
        .filter(|(_, e)| e.notification.code == code)
        .filter(|(_, e)| {
            event.is_none_or(|ev| {
                e.notification
                    .params
                    .iter()
                    .any(|(k, v)| k == "event" && *v == florn_control::Value::Name(ev.into()))
            })
        })
        .map(|(i, e)| (i, &e.notification))
        .collect()
}

fn detail(n: &florn_control::Notification) -> String {
    match n.params.iter().find(|(k, _)| k == "detail") {
        Some((_, florn_control::Value::Text(t))) => t.clone(),
        other => panic!("a detail: {other:?}"),
    }
}

// ---------------------------------------------------------------------------------------------
// C-5 (a): a fault is heard at once.
// ---------------------------------------------------------------------------------------------

#[test]
fn a_domain_hears_a_guest_fault_in_the_instant_it_happens() {
    let run = trap_at(&text("hear-faults = true", ""), 40);
    let faults = entries(&run, "actor.faulted", None);
    assert_eq!(faults.len(), 1);
    let heard = entries(&run, "domain.event", Some("fault-heard"));
    assert_eq!(heard.len(), 1, "told once");
    // It was told the instant of the fault, and what it said is in the log at that instant,
    // straight after the fault, before anything the run did next.
    let (fault_at, heard_at) = (faults[0].1.at, heard[0].1.at);
    assert_eq!(fault_at, heard_at);
    assert!(heard[0].0 > faults[0].0, "after the fault in the log");
    for e in &run.log().entries()[faults[0].0..=heard[0].0] {
        assert_eq!(
            e.notification.at.unwrap_or(fault_at.unwrap()),
            fault_at.unwrap(),
            "nothing of a later instant stands between the fault and what the domain said: {}",
            e.notification.code
        );
    }
    let at = fault_at.expect("an instant");
    assert_eq!(detail(heard[0].1), format!("{}.{}", at.tick, at.microstep));
    assert_eq!(at.tick, 40);
    let target = heard[0]
        .1
        .params
        .iter()
        .find(|(k, _)| k == "target")
        .map(|(_, v)| v.clone());
    assert_eq!(target, Some(florn_control::Value::Identity(1)));
}

#[test]
fn a_domain_that_does_not_ask_hears_the_same_and_says_nothing() {
    let run = trap_at(&text("note = \"quiet\"", ""), 40);
    assert_eq!(entries(&run, "actor.faulted", None).len(), 1);
    assert!(entries(&run, "domain.event", Some("fault-heard")).is_empty());
}

// ---------------------------------------------------------------------------------------------
// C-5 (b): a notice from a delivery and from a built-in.
// ---------------------------------------------------------------------------------------------

#[test]
fn a_notice_from_a_delivery_and_from_a_builtin_reaches_the_log() {
    let run = td::run(&text(
        "notice-on-deliver = true\nnotice-on-builtin = true",
        "delay = \"1ns\"",
    ));
    let delivered = entries(&run, "domain.event", Some("delivered"));
    let saw = entries(&run, "domain.event", Some("builtin-saw"));
    // One notice per committed send of the probers, and one per frame the built-in handled: each
    // told once, at the instant it was found.
    let committed = sends(&run, 1).len() + sends(&run, 2).len();
    assert!(committed > 2, "{committed}");
    assert_eq!(delivered.len(), committed);
    assert_eq!(saw.len(), reports(&run, 3, 1).len());
    assert!(!saw.is_empty());
    for (_, n) in &delivered {
        let at = n.at.expect("an instant");
        assert_eq!(detail(n), format!("{}.{}", at.tick, at.microstep));
    }
    assert_eq!(host::ended(&run), EndReason::EndReached);
}

#[test]
fn nothing_is_said_that_was_not_found() {
    let run = td::run(&text("note = \"quiet\"", "delay = \"1ns\""));
    assert!(entries(&run, "domain.event", Some("delivered")).is_empty());
    assert!(entries(&run, "domain.event", Some("builtin-saw")).is_empty());
}

// ---------------------------------------------------------------------------------------------
// C-5 (c): `EndRequest::HostFault`.
// ---------------------------------------------------------------------------------------------

#[test]
fn a_host_fault_request_ends_the_run_with_host_fault_after_its_notice() {
    let run = td::run(&text(
        "notice-on-deliver = true\nend-from-tick = 20\nend-reason = \"host-fault\"",
        "delay = \"1ns\"",
    ));
    assert_eq!(host::ended(&run), EndReason::HostFault);
    // The run stopped where the request was made, not later.
    let last = run
        .records()
        .unwrap()
        .iter()
        .filter_map(|r| match r {
            florn_kernel::Record::Handled { key, .. } => Some(key.tick),
            _ => None,
        })
        .max()
        .unwrap();
    assert!(last < 40, "{last}");
    // The notice of the delivery that found it is in the log, before the end.
    let delivered = entries(&run, "domain.event", Some("delivered"));
    let late = delivered
        .iter()
        .filter(|(_, n)| n.at.is_some_and(|a| a.tick >= 20))
        .count();
    assert!(late >= 1, "the notice of what was found is written");
    let ended = entries(&run, "run.ended", None);
    if let (Some(last_notice), Some(end)) = (delivered.last(), ended.last()) {
        assert!(last_notice.0 < end.0, "notices before the end");
    }
}

#[test]
fn a_run_without_the_request_is_the_run_it_was() {
    let run = td::run(&text("notice-on-deliver = true", "delay = \"1ns\""));
    assert_eq!(host::ended(&run), EndReason::EndReached);
}

// ---------------------------------------------------------------------------------------------
// C-5 (d): no `flight` back to the sender.
// ---------------------------------------------------------------------------------------------

#[test]
fn a_delivery_back_to_its_own_sender_draws_no_flight() {
    let flights = |echo: bool| -> (usize, usize) {
        let table = if echo { "echo = true" } else { "note = \"x\"" };
        let manifest = td::manifest(&text(table, "delay = \"3ns\""));
        let domains = td::domains().instantiate(&manifest).expect("the domains");
        let mut world = Composite::new(&manifest, domains, 1).expect("composed");
        world.set_display(true);
        let now = florn_kernel::Instant::new(5, 0);
        let deliveries = world.deliver(now, 1, 1, 0, b"frame");
        let drawn = world.take_display().len();
        (deliveries.len(), drawn)
    };
    // Without the echo: two receivers, a flight for each. With it: three deliveries, the one to the
    // sender among them, and still only the two flights.
    assert_eq!(flights(false), (2, 2));
    assert_eq!(flights(true), (3, 2));
}

// ---------------------------------------------------------------------------------------------
// C-7: no `message` to a built-in unless its domain accepts one.
// ---------------------------------------------------------------------------------------------

fn message(actor: u32) -> Vec<u8> {
    Intervention::Message {
        actor,
        port: 0,
        payload: vec![1, 2, 3],
    }
    .encode()
}

#[test]
fn a_message_to_a_builtin_is_refused_with_control_invalid_naming_the_target() {
    let mut run = td::start(&text("note = \"x\"", ""));
    let refused = run
        .intervene_map(Some(10), 3, &message(3))
        .expect_err("a built-in of a domain that accepts none");
    assert_eq!(refused.code, "control.invalid");
    assert!(
        refused
            .params
            .contains(&("field".into(), florn_control::Value::Text("target".into())))
    );
    // A guest takes it, as before.
    run.intervene_map(Some(10), 1, &message(1))
        .expect("a guest is addressed");
}

#[test]
fn a_domain_may_accept_a_message_for_its_builtin() {
    let mut run = td::start(&text("accept-message = true", ""));
    run.intervene_map(Some(10), 3, &message(3))
        .expect("the domain accepts it");
    run.run_to_end();
    assert_eq!(host::ended(&run), EndReason::EndReached);
}

#[test]
fn a_message_to_any_builtin_of_every_shipped_scenario_is_refused() {
    let (mut network, mut circuit) = (0, 0);
    for shipped in shipped::all() {
        let builtins: Vec<(u32, String)> = shipped
            .scenario
            .manifest()
            .actors
            .iter()
            .filter_map(|a| match &a.kind {
                ActorKind::Builtin(kind) => Some((a.id, kind.clone())),
                _ => None,
            })
            .collect();
        if builtins.is_empty() {
            continue;
        }
        let mut run = host::start(&shipped.scenario);
        for (id, kind) in builtins {
            let refused = run
                .intervene_map(Some(10), id, &message(id))
                .expect_err(&format!("{}: {kind}", shipped.scenario.name));
            assert_eq!(refused.code, "control.invalid", "{kind}");
            if kind.starts_with("network/") {
                network += 1;
            }
            if kind.starts_with("circuit/") {
                circuit += 1;
            }
        }
    }
    assert!(network >= 1, "a built-in of the network was asked");
    assert!(circuit >= 1, "a built-in of the circuit was asked");
}
