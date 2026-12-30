//! A trace window whose present cannot be restored ends the run with `host-fault` and says so
//! (RFC 009 rule 9; RFC 001 rule 65; PR-63): the run never goes on from the window's end as if
//! that were the present. The kit's test domain refuses its second restore, which is the
//! window's return (`[test] refuse-restore = 2`).
use florn_admission::Admission;
use florn_conformance::host::{self, log_param};
use florn_conformance::test_domain::{self as td};
use florn_control::{Answer, Command, Envelope, ExportKind, Message, Query, RunState, Unit};
use florn_host::{Advance, Controller, EndReason, Options, WindowRefusal};
use florn_model::canonical::Encoder;
use florn_model::manifest::{DomainMap, DomainValue};
use florn_platform::FixedPlatform;
use florn_ui_model::ViewModel;

type Host = florn_conformance::host::Host;

fn scenario(table: &str) -> String {
    let body = format!(
        "{}{}{}\n[test]\n{table}\n",
        td::prober(1, 1),
        td::sink(2),
        td::wire(100, &[(1, 0), (2, 0)], "delay = \"1ns\"")
    );
    td::text("window", 600, 4, &body)
}

const REFUSES: &str = "refuse-restore = 2";

fn since_checkpoint() -> Options {
    Options {
        checkpoint_interval: 0,
        records_since_checkpoint: true,
        ..host::options()
    }
}

/// A checkpoint after the start and one intervention after it, paused at tick 500: the early
/// records are no longer held.
fn at_500(table: &str) -> Host {
    let mut r = td::try_start(&scenario(table), since_checkpoint()).expect("starts");
    r.advance(Advance::ToTick(300));
    assert!(r.request_checkpoint());
    let mut m = DomainMap::new();
    m.insert("kind".into(), DomainValue::Text(td::CUT.into()));
    m.insert("delay".into(), DomainValue::Integer(2));
    let mut e = Encoder::default();
    florn_model::canonical::domain_map(&mut e, &m);
    r.intervene_map(None, 100, &e.finish()).unwrap();
    r.advance(Advance::ToTick(500));
    let held = r.records().expect("kept").len() as u64;
    assert!(held < r.kernel().trace.records(), "the first are gone");
    r
}

fn said(r: &Host) -> usize {
    r.log()
        .entries()
        .iter()
        .filter(|e| e.notification.code == "host.not-reproducible")
        .count()
}

#[test]
fn the_run_ends_with_host_fault_at_its_present_and_the_notice_names_the_window() {
    let mut r = at_500(REFUSES);
    let before = (r.kernel().now(), r.chain_hex(), r.run_toml().inputs);
    assert_eq!(before.2.interventions.len(), 1);
    assert_eq!(r.ended(), None);
    let _ = r.trace_window(0, 10);
    assert_eq!(r.ended(), Some(EndReason::HostFault));
    assert!(!r.reproducible());
    assert_eq!(said(&r), 1);
    assert_eq!(
        log_param(&r, "host.not-reproducible", "reason").as_deref(),
        Some("host-defect")
    );
    let text = log_param(&r, "host.not-reproducible", "text").expect("a text");
    assert!(text.starts_with("trace window:"), "{text}");
    // The present's instant, chain and inputs, not the window's end.
    assert_eq!(
        (r.kernel().now(), r.chain_hex(), r.run_toml().inputs),
        before
    );
    assert_eq!(r.advance(Advance::ToTick(550)), 0, "it goes no further");
}

#[test]
fn nothing_is_made_of_the_state_afterwards() {
    let mut r = at_500(REFUSES);
    let _ = r.trace_window(0, 10);
    let kept = r.kept().len();
    assert_eq!(
        r.trace_window(0, 10),
        Err(WindowRefusal::NotNow),
        "no second look"
    );
    assert_eq!(said(&r), 1);
    assert!(!r.request_checkpoint(), "no checkpoint");
    assert_eq!(r.kept().len(), kept);
    assert!(r.checkpoint().is_err());
    assert!(
        r.branch(&mut FixedPlatform::default()).is_err(),
        "no branch"
    );
}

#[test]
fn an_export_has_no_trace_rather_than_a_part_of_one() {
    let mut r = at_500(REFUSES);
    assert_eq!(r.full_trace(), None);
    assert_eq!(r.ended(), Some(EndReason::HostFault));
    assert_eq!(r.full_trace(), None, "nor asked again");
}

#[test]
fn a_move_back_to_a_kept_checkpoint_gives_a_sound_run_again() {
    let mut never = at_500(REFUSES);
    never.restore_kept(0).unwrap();
    never.run_to_end();
    let mut r = at_500(REFUSES);
    let _ = r.trace_window(0, 10);
    r.restore_kept(0).unwrap();
    assert_eq!(r.ended(), None);
    assert!(r.checkpoint().is_ok());
    r.run_to_end();
    assert_eq!(r.chain_hex(), never.chain_hex());
}

#[test]
fn a_domain_that_takes_its_state_back_is_looked_at_as_ever() {
    let mut r = at_500("note = \"nothing\"");
    assert_eq!(r.trace_window(0, 10).unwrap().len(), 10);
    assert_eq!(r.ended(), None);
    assert_eq!(said(&r), 0);
    assert!(r.full_trace().is_some());
}

type C = Controller<florn_engine_wasmtime::WasmtimeEngine>;

fn handle(c: &mut C, vm: &mut ViewModel, m: Message) -> Vec<Message> {
    let replies = c.handle(Envelope::new(m));
    for reply in &replies {
        vm.apply(reply);
    }
    replies
}

fn pump(c: &mut C, vm: &mut ViewModel) {
    loop {
        let out = vm.take_outbox();
        if out.is_empty() {
            break;
        }
        for m in out {
            handle(c, vm, m);
        }
    }
}

fn paused_over_control() -> (C, ViewModel) {
    let mut c = Controller::new(
        host::engine(),
        Admission::default(),
        Box::new(FixedPlatform::default()),
        td::domains(),
        since_checkpoint(),
    );
    let mut vm = ViewModel::new();
    vm.connect();
    pump(&mut c, &mut vm);
    vm.open_scenario(scenario(REFUSES).into_bytes());
    pump(&mut c, &mut vm);
    for bytes in td::modules().into_values() {
        vm.load_module(bytes);
    }
    pump(&mut c, &mut vm);
    vm.new_run(Some(4));
    pump(&mut c, &mut vm);
    vm.step(Unit::ToTick(300));
    pump(&mut c, &mut vm);
    handle(&mut c, &mut vm, Message::Command(Command::Checkpoint));
    vm.step(Unit::ToTick(500));
    pump(&mut c, &mut vm);
    (c, vm)
}

/// The front end is told with the reply: the notice, the end, and the run's state.
fn told(c: &mut C, vm: &mut ViewModel, ask: Message) {
    let replies = handle(c, vm, ask);
    let codes: Vec<&str> = replies
        .iter()
        .filter_map(|m| match m {
            Message::Notification(n) => Some(n.code.as_str()),
            _ => None,
        })
        .collect();
    assert!(codes.contains(&"host.not-reproducible"), "{codes:?}");
    assert!(codes.contains(&"run.ended"), "{codes:?}");
    let state = handle(c, vm, Message::Query(Query::RunState));
    let Some(Message::Answer(Answer::RunState(info))) = state.first() else {
        panic!("{state:?}");
    };
    assert_eq!(info.state, RunState::Ended);
    assert_eq!(info.ended.as_deref(), Some("host-fault"));
    assert!(!info.reproducible);
}

#[test]
fn the_trace_window_query_tells_the_front_end() {
    let (mut c, mut vm) = paused_over_control();
    told(
        &mut c,
        &mut vm,
        Message::Query(Query::TraceWindow { from: 0, count: 10 }),
    );
}

#[test]
fn an_export_tells_the_front_end() {
    let (mut c, mut vm) = paused_over_control();
    told(
        &mut c,
        &mut vm,
        Message::Command(Command::Export {
            kind: ExportKind::RunRecord {
                trace: true,
                payloads: false,
            },
            confirmed: true,
        }),
    );
}

/// The wire the cut changed: its delay is not the same at the window's end and at the present.
const WIRE: u32 = 100;

/// After the fault the domains may hold the window's end while the run's instant is the present:
/// no inspection is answered with it, until a move back replaces the state (the review of
/// PR-63; RFC 001 rule 65).
#[test]
fn no_inspection_after_the_fault_until_a_move_back() {
    let mut r = at_500(REFUSES);
    let present = r.inspect(WIRE).expect("inspected");
    let _ = r.trace_window(0, 10);
    assert_eq!(r.inspect(WIRE), None);
    assert_eq!(r.inspect(2), None, "no element's");
    r.restore_kept(0).unwrap();
    let back = r.inspect(WIRE).expect("answers again");
    assert_ne!(back, present, "the cut was after the checkpoint");
}

/// Over the control interface the refusal says why, in the words the run gave when it ended, and
/// the query still has its one answer, which says nothing.
#[test]
fn the_inspect_query_is_refused_with_the_runs_own_reason() {
    let (mut c, mut vm) = paused_over_control();
    let ask = || Message::Query(Query::Inspect { id: WIRE });
    let sound = handle(&mut c, &mut vm, ask());
    assert!(
        matches!(&sound[..], [Message::Answer(Answer::Inspection(Some(_)))]),
        "{sound:?}"
    );
    let ended = handle(
        &mut c,
        &mut vm,
        Message::Query(Query::TraceWindow { from: 0, count: 10 }),
    );
    let said = ended
        .iter()
        .find_map(|m| match m {
            Message::Notification(n) if n.code == "host.not-reproducible" => Some(n.clone()),
            _ => None,
        })
        .expect("said when it ended");
    for _ in 0..2 {
        let refused = handle(&mut c, &mut vm, ask());
        assert_eq!(
            refused,
            [
                Message::Notification(said.clone()),
                Message::Answer(Answer::Inspection(None)),
            ]
        );
    }
    handle(
        &mut c,
        &mut vm,
        Message::Command(Command::Restore { checkpoint: 0 }),
    );
    let again = handle(&mut c, &mut vm, ask());
    assert!(
        again
            .iter()
            .any(|m| matches!(m, Message::Answer(Answer::Inspection(Some(_))))),
        "{again:?}"
    );
    assert!(
        !again
            .iter()
            .any(|m| matches!(m, Message::Notification(n) if n.code == "host.not-reproducible")),
        "{again:?}"
    );
}
