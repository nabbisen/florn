//! "Keep as scheduled changes" over the real Host (RFC 004 rule 20; external design section 3.5
//! item 5; checklist B-57): the round trip of every kind of intervention (run, intervene, keep,
//! save, reload). A `link` and a `source` intervention become a scheduled change at their instant,
//! and the reloaded scenario applies it with the intervention's effect; a `node`, a `message` and a
//! `signal` intervention are addressed to an actor or to a signal, so they stay in the list with
//! their reason and the draft holds no change for them.
use florn_admission::Admission;
use florn_conformance::circuit_scenarios::{cps_loop, motor_loop};
use florn_conformance::host;
use florn_conformance::scenario::Scenario;
use florn_conformance::shipped;
use florn_control::display::Record;
use florn_control::{Envelope, FieldValue, RunState, Unit};
use florn_host::Controller;
use florn_model::canonical::hex;
use florn_platform::FixedPlatform;
use florn_ui_model::{NotKept, ViewModel};

type C = Controller<florn_engine_wasmtime::WasmtimeEngine>;

fn controller() -> C {
    Controller::new(
        host::engine(),
        Admission::default(),
        Box::new(FixedPlatform::default()),
        host::domains(),
        host::options(),
    )
}

fn pump(c: &mut C, vm: &mut ViewModel) {
    loop {
        let out = vm.take_outbox();
        if out.is_empty() {
            break;
        }
        for m in out {
            for reply in c.handle(Envelope::new(m)) {
                vm.apply(&reply);
            }
            let batch: Vec<Record> = c.take_display();
            if !batch.is_empty() {
                vm.display(&batch);
            }
        }
    }
}

/// The scenario open with its modules, a run ready.
fn opened(s: &Scenario) -> (C, ViewModel) {
    let mut c = controller();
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
    (c, vm)
}

fn step_to(c: &mut C, vm: &mut ViewModel, tick: u64) {
    vm.step(Unit::ToTick(tick));
    pump(c, vm);
}

fn to_end(c: &mut C, vm: &mut ViewModel) {
    vm.run();
    pump(c, vm);
    assert_eq!(vm.run.state, RunState::Ended);
}

/// The run has ended; a new run is started, which is when the ended run's interventions are
/// offered to be kept.
fn offered(c: &mut C, vm: &mut ViewModel) {
    vm.new_run(Some(1));
    pump(c, vm);
}

/// Save the draft as text and open it again, a run ready.
fn reloaded(c: &mut C, vm: &mut ViewModel) {
    let text = vm.draft.to_toml();
    // A scenario is opened when no run is in progress (the Host refuses it with `control.not-now`
    // while one is running or paused): the second run goes to its end first.
    if vm.run.state != RunState::Ended {
        to_end(c, vm);
    }
    vm.open_scenario(text.into_bytes());
    pump(c, vm);
    assert!(
        vm.notices
            .iter()
            .all(|n| n.notification.code != "control.not-now"),
        "the saved scenario loads: {:?}",
        vm.notices
    );
    vm.new_run(Some(1));
    pump(c, vm);
}

fn triangle() -> (C, ViewModel) {
    let s = shipped::dv_triangle(100);
    let (mut c, mut vm) = opened(&s);
    step_to(&mut c, &mut vm, 500);
    (c, vm)
}

#[test]
fn a_link_intervention_kept_is_a_change_that_takes_the_link_down_at_the_same_instant() {
    let (mut c, mut vm) = triangle();
    vm.set_link(1001, false);
    pump(&mut c, &mut vm);
    to_end(&mut c, &mut vm);
    let at = vm.interventions[0].applied_at.expect("applied").tick;
    offered(&mut c, &mut vm);
    assert_eq!(vm.kept.len(), 1);
    assert_eq!(vm.kept[0].keep(&vm.draft), Ok(()));
    let before = vm.draft.changes.len();
    vm.keep_as_changes();
    assert!(vm.kept.is_empty(), "kept: nothing left in the list");
    assert_eq!(vm.draft.changes.len(), before + 1);
    let text = vm.draft.to_toml();
    assert!(text.contains("[[changes]]"), "{text}");
    reloaded(&mut c, &mut vm);
    to_end(&mut c, &mut vm);
    assert!(
        !vm.topology.link(1001).expect("the link").up,
        "the reloaded scenario takes the link down"
    );
    assert!(
        vm.timeline
            .entries
            .iter()
            .any(|e| e.code == "link-changed" && e.target == 1001 && e.at.tick == at),
        "at the instant the intervention was applied"
    );
}

#[test]
fn a_node_intervention_stays_in_the_list_with_its_reason_and_the_draft_holds_no_change() {
    let (mut c, mut vm) = triangle();
    vm.set_node(2, false);
    pump(&mut c, &mut vm);
    to_end(&mut c, &mut vm);
    offered(&mut c, &mut vm);
    assert_eq!(vm.kept.len(), 1);
    assert_eq!(vm.kept[0].kind, "node");
    assert_eq!(vm.kept[0].keep(&vm.draft), Err(NotKept::Kind));
    let before = vm.draft.to_toml();
    vm.keep_as_changes();
    assert_eq!(vm.kept.len(), 1, "it stays");
    assert_eq!(
        vm.draft.to_toml(),
        before,
        "the draft holds no change for it"
    );
}

#[test]
fn a_message_intervention_stays_in_the_list_with_its_reason_and_the_draft_holds_no_change() {
    let (mut c, mut vm) = opened(&cps_loop());
    step_to(&mut c, &mut vm, 600_000_000);
    // The networked controller's set point frame: port 1, the little-endian f64 (RFC 012 rule 27).
    vm.intervene(
        5,
        "message",
        vec![
            ("actor".into(), FieldValue::Integer(5)),
            ("port".into(), FieldValue::Integer(1)),
            (
                "payload".into(),
                FieldValue::Text(hex(&40.0f64.to_le_bytes())),
            ),
        ],
        None,
    );
    pump(&mut c, &mut vm);
    to_end(&mut c, &mut vm);
    assert_eq!(vm.interventions[0].kind, "message");
    offered(&mut c, &mut vm);
    assert_eq!(vm.kept.len(), 1);
    assert_eq!(vm.kept[0].keep(&vm.draft), Err(NotKept::Kind));
    let before = vm.draft.to_toml();
    vm.keep_as_changes();
    assert_eq!(vm.kept.len(), 1);
    assert_eq!(
        vm.draft.to_toml(),
        before,
        "the draft holds no change for it"
    );
}

#[test]
fn a_signal_intervention_stays_in_the_list_with_its_reason_and_the_draft_holds_no_change() {
    let (mut c, mut vm) = opened(&motor_loop());
    step_to(&mut c, &mut vm, 600_000_000);
    // The sensor failure: the speed signal (a connection of the circuit) frozen at its held value.
    vm.intervene(
        102,
        "signal",
        vec![
            ("connection".into(), FieldValue::Integer(102)),
            ("held".into(), FieldValue::Boolean(true)),
        ],
        None,
    );
    pump(&mut c, &mut vm);
    to_end(&mut c, &mut vm);
    assert_eq!(vm.interventions[0].kind, "signal");
    offered(&mut c, &mut vm);
    assert_eq!(vm.kept.len(), 1);
    assert_eq!(vm.kept[0].keep(&vm.draft), Err(NotKept::Kind));
    let before = vm.draft.to_toml();
    vm.keep_as_changes();
    assert_eq!(vm.kept.len(), 1);
    assert_eq!(
        vm.draft.to_toml(),
        before,
        "the draft holds no change for it"
    );
}

#[test]
fn a_source_intervention_kept_is_a_change_of_the_world_that_sets_the_value_at_the_same_instant() {
    let (mut c, mut vm) = opened(&motor_loop());
    step_to(&mut c, &mut vm, 900_000_000);
    // The set point (identity 3) to 150 rad/s.
    assert!(vm.set_source(3, "150rad/s"));
    pump(&mut c, &mut vm);
    to_end(&mut c, &mut vm);
    let speed = |vm: &ViewModel| vm.series.get(2, 0).and_then(|s| s.latest()).expect("speed");
    assert!(
        (f64::from(speed(&vm).value) - 150.0).abs() < 4.5,
        "the intervention's effect: {}",
        speed(&vm).value
    );
    let at = vm.interventions[0].applied_at.expect("applied").tick;
    offered(&mut c, &mut vm);
    assert_eq!(vm.kept.len(), 1);
    assert_eq!(vm.kept[0].kind, "source");
    vm.keep_as_changes();
    assert!(vm.kept.is_empty());
    assert_eq!(
        vm.draft.changes.len(),
        2,
        "the scenario's own load step and this one"
    );
    let text = vm.draft.to_toml();
    assert!(text.contains("target = \"world:circuit\""), "{text}");
    reloaded(&mut c, &mut vm);
    // Before the instant the set point is the scenario's; after it, the intervention's.
    step_to(&mut c, &mut vm, at.saturating_sub(10_000_000));
    assert!(
        (f64::from(speed(&vm).value) - 100.0).abs() < 4.5,
        "before: {}",
        speed(&vm).value
    );
    to_end(&mut c, &mut vm);
    assert!(
        (f64::from(speed(&vm).value) - 150.0).abs() < 4.5,
        "the reloaded scenario applies the change: {}",
        speed(&vm).value
    );
}

#[test]
fn an_intervention_a_replay_listed_without_its_content_is_not_kept() {
    let (mut c, mut vm) = triangle();
    vm.set_link(1001, false);
    pump(&mut c, &mut vm);
    to_end(&mut c, &mut vm);
    // A replay's list: the kind and the instant, not what was changed (the view did not ask).
    let mut listed = vm.interventions[0].clone();
    listed.content.clear();
    listed.target = 0;
    assert_eq!(listed.keep(&vm.draft), Err(NotKept::Content));
    listed.content = vm.interventions[0].content.clone();
    assert_eq!(listed.keep(&vm.draft), Err(NotKept::Target));
    listed.applied_at = None;
    assert_eq!(listed.keep(&vm.draft), Err(NotKept::Pending));
}
