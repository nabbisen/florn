//! A request received and not yet applied stays waiting through everything that re-executes and
//! returns to the present (RFC 009 rule 9; RFC 001 rule 38; PR-62b): a trace window older than
//! the records held, with or without payloads, and the whole trace of a record's export; and
//! through what leaves the present as it was without re-executing, a refused restore.
use florn_admission::Admission;
use florn_conformance::host::{self, options};
use florn_conformance::scenario::Scenario;
use florn_conformance::shipped;
use florn_control::display::Record as DisplayRecord;
use florn_control::{Answer, Command, Envelope, ExportKind, Message, Query, Unit};
use florn_host::{Advance, Controller, Options, Run};
use florn_kernel::trace::Comparison;
use florn_model::canonical::Encoder;
use florn_model::manifest::{DomainMap, DomainValue};
use florn_platform::FixedPlatform;
use florn_ui_model::ViewModel;

type Host = florn_conformance::host::Host;

/// As the browser keeps them: only the records since the last checkpoint.
fn since_checkpoint() -> Options {
    Options {
        checkpoint_interval: 0,
        records_since_checkpoint: true,
        ..options()
    }
}

fn scenario() -> Scenario {
    shipped::dv_triangle(100)
}

fn link(r: &mut Host, enabled: bool) {
    let mut m = DomainMap::new();
    m.insert("kind".into(), DomainValue::Text("link".into()));
    m.insert("enabled".into(), DomainValue::Boolean(enabled));
    let mut e = Encoder::default();
    florn_model::canonical::domain_map(&mut e, &m);
    r.intervene_map(None, 1001, &e.finish()).unwrap();
}

/// A checkpoint after the start, then on to tick 500: the early records are no longer held.
fn past_a_checkpoint(r: &mut Host) {
    r.advance(Advance::ToTick(300));
    assert!(r.request_checkpoint());
    r.advance(Advance::ToTick(500));
    let held = r.records().expect("kept").len() as u64;
    assert!(held < r.kernel().trace.records(), "the first are gone");
}

fn at_500() -> Host {
    let mut r = host::try_start(&scenario(), since_checkpoint()).unwrap();
    past_a_checkpoint(&mut r);
    r
}

fn applied(r: &Host) -> Vec<(u64, u32, Vec<u8>)> {
    r.kernel()
        .applied_interventions()
        .iter()
        .map(|i| (i.instant.tick, i.instant.microstep, i.content.clone()))
        .collect()
}

fn replays(r: &Host, s: &Scenario) {
    let mut again = Run::replay(
        host::engine(),
        host::admission(),
        &mut FixedPlatform::default(),
        &host::domains(),
        s.manifest(),
        &s.modules(),
        &r.run_toml(),
        options(),
    )
    .unwrap();
    again.run_to_end();
    let c = again.comparison().unwrap();
    assert!(matches!(c, Comparison::Matched { .. }), "{c:?}");
}

/// Two requests waiting, `look` at the past, then on: both applied at the first boundary, in the
/// order requested, as in a run that never looked.
fn waiting_through(look: impl Fn(&mut Host)) {
    let ask = |r: &mut Host| {
        link(r, false);
        link(r, true);
    };
    let mut never = at_500();
    ask(&mut never);
    never.run_to_end();
    let mut r = at_500();
    let now = r.kernel().now();
    ask(&mut r);
    look(&mut r);
    assert_eq!(r.kernel().requests_waiting(), 2, "still waiting");
    assert_eq!(r.kernel().now(), now);
    r.advance(Advance::ToTick(600));
    let first = applied(&r);
    assert_eq!(first.len(), 2);
    assert_eq!((first[0].0, first[0].1), (now.tick, now.microstep + 1));
    assert_ne!(first[0].2, first[1].2);
    r.run_to_end();
    assert_eq!(applied(&r), applied(&never));
    assert_eq!(r.chain_hex(), never.chain_hex());
    replays(&r, &scenario());
}

#[test]
fn a_trace_window_older_than_the_records_held_keeps_the_waiting_requests() {
    waiting_through(|r| assert_eq!(r.trace_window(0, 10).unwrap().len(), 10));
}

#[test]
fn a_trace_window_with_its_payloads_keeps_them() {
    waiting_through(|r| assert_eq!(r.trace_window_payloads(0, 10).unwrap().0.len(), 10));
}

#[test]
fn the_whole_trace_of_an_export_keeps_them() {
    waiting_through(|r| {
        let total = r.kernel().trace.records();
        assert_eq!(r.full_trace().expect("a trace").len() as u64, total);
    });
}

#[test]
fn a_refused_restore_keeps_them() {
    waiting_through(|r| {
        let mut damaged = r.checkpoint().unwrap();
        damaged
            .domains
            .get_mut("network")
            .expect("the network's state")
            .clear();
        r.restore_in_place(&damaged).expect_err("refused");
    });
}

#[test]
fn a_request_waiting_in_a_replay_stays_waiting_too() {
    let s = scenario();
    let mut first = at_500();
    first.run_to_end();
    let record = first.run_toml();
    let mut r = Run::replay(
        host::engine(),
        host::admission(),
        &mut FixedPlatform::default(),
        &host::domains(),
        s.manifest(),
        &s.modules(),
        &record,
        since_checkpoint(),
    )
    .unwrap();
    past_a_checkpoint(&mut r);
    link(&mut r, false);
    assert_eq!(r.trace_window(0, 10).unwrap().len(), 10);
    assert_eq!(r.kernel().requests_waiting(), 1);
    r.run_to_end();
    assert_eq!(applied(&r).len(), 1);
    replays(&r, &s);
}

/// The present comes back unchanged (rule 9), the count towards the next automatic checkpoint
/// with it: a front end that looks often does not stop them.
#[test]
fn looking_at_the_past_moves_no_automatic_checkpoint() {
    let every = Options {
        checkpoint_interval: 30,
        ..since_checkpoint()
    };
    let taken = |look: bool| {
        let mut r = host::try_start(&scenario(), every.clone()).unwrap();
        for tick in 1..60 {
            r.advance(Advance::ToTick(tick * 50));
            if look && tick > 10 {
                assert_eq!(r.trace_window(0, 10).unwrap().len(), 10);
            }
        }
        r.kept().iter().map(|k| k.handled).collect::<Vec<_>>()
    };
    let unlooked = taken(false);
    assert!(unlooked.len() > 3, "{unlooked:?}");
    assert_eq!(taken(true), unlooked);
}

/// A branch is a new run with the interventions applied at or before its instant (RFC 009 rule
/// 10): a request still waiting is not among them, so it is not the parent's, which ends (rule
/// 11), and follows as the branch's own, once.
#[test]
fn a_request_waiting_at_a_branch_is_applied_once_in_the_branch() {
    let mut r = at_500();
    let now = r.kernel().now();
    link(&mut r, false);
    let parent = r.branch(&mut FixedPlatform::default()).unwrap();
    let parent = parent.run.expect("the parent's record");
    assert!(parent.inputs.interventions.is_empty(), "not the parent's");
    assert_eq!(r.kernel().requests_waiting(), 1);
    r.advance(Advance::ToTick(600));
    let first = applied(&r);
    assert_eq!(first.len(), 1);
    assert_eq!((first[0].0, first[0].1), (now.tick, now.microstep + 1));
    r.run_to_end();
    assert_eq!(applied(&r).len(), 1, "once");
    assert_eq!(r.run_toml().inputs.interventions.len(), 1);
    replays(&r, &scenario());
}

type C = Controller<florn_engine_wasmtime::WasmtimeEngine>;

fn deliver(c: &mut C, vm: &mut ViewModel, replies: Vec<Message>) {
    for reply in replies {
        vm.apply(&reply);
    }
    let batch: Vec<DisplayRecord> = c.take_display();
    if !batch.is_empty() {
        vm.display(&batch);
    }
}

fn pump(c: &mut C, vm: &mut ViewModel) {
    loop {
        let out = vm.take_outbox();
        if out.is_empty() {
            break;
        }
        for m in out {
            let replies = c.handle(Envelope::new(m));
            deliver(c, vm, replies);
        }
    }
}

fn send(c: &mut C, vm: &mut ViewModel, m: Message) -> Vec<Message> {
    let replies = c.handle(Envelope::new(m));
    deliver(c, vm, replies.clone());
    pump(c, vm);
    replies
}

/// A run over the control interface with a checkpoint after the start, link 1001 taken down and
/// not yet applied.
fn asked_over_control() -> (C, ViewModel) {
    let s = scenario();
    let mut c = Controller::new(
        host::engine(),
        Admission::default(),
        Box::new(FixedPlatform::default()),
        host::domains(),
        since_checkpoint(),
    );
    let mut vm = ViewModel::new();
    vm.connect();
    pump(&mut c, &mut vm);
    vm.open_scenario(s.text(&s.hashes()).into_bytes());
    pump(&mut c, &mut vm);
    for bytes in s.modules().into_values() {
        vm.load_module(bytes);
    }
    pump(&mut c, &mut vm);
    vm.new_run(Some(1));
    pump(&mut c, &mut vm);
    vm.step(Unit::ToTick(300));
    pump(&mut c, &mut vm);
    send(&mut c, &mut vm, Message::Command(Command::Checkpoint));
    vm.step(Unit::ToTick(500));
    pump(&mut c, &mut vm);
    vm.set_link(1001, false);
    pump(&mut c, &mut vm);
    assert!(vm.interventions[0].applied_at.is_none(), "paused: waiting");
    (c, vm)
}

fn goes_on_to_be_applied(c: &mut C, vm: &mut ViewModel) {
    vm.step(Unit::ToTick(600));
    pump(c, vm);
    assert_eq!(vm.interventions.len(), 1);
    assert!(vm.interventions[0].applied_at.is_some(), "applied");
    assert!(!vm.topology.link(1001).expect("the link").up);
}

#[test]
fn the_trace_window_query_keeps_a_waiting_request() {
    let (mut c, mut vm) = asked_over_control();
    let replies = send(
        &mut c,
        &mut vm,
        Message::Query(Query::TraceWindow { from: 0, count: 10 }),
    );
    assert!(
        replies
            .iter()
            .any(|m| matches!(m, Message::Answer(Answer::TraceWindow(w)) if w.len() == 10))
    );
    goes_on_to_be_applied(&mut c, &mut vm);
}

#[test]
fn an_export_of_the_record_with_its_trace_keeps_a_waiting_request() {
    let (mut c, mut vm) = asked_over_control();
    send(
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
    goes_on_to_be_applied(&mut c, &mut vm);
}

#[test]
fn a_branch_over_control_applies_the_waiting_request_once() {
    let (mut c, mut vm) = asked_over_control();
    vm.branch();
    pump(&mut c, &mut vm);
    assert!(vm.run.parent.is_some(), "branched");
    goes_on_to_be_applied(&mut c, &mut vm);
}
