//! A move back as the front end sees it, over the real Host (RFC 009 rules 7, 8 and 19; PR-62a):
//! what was applied at or before the tick moved to is still applied and listed once, what the Host
//! says again on the way forward takes the place of what the views had, and nothing the run has
//! passed is lost from them. The Host's own side is in `navigation.rs`.
use florn_admission::Admission;
use florn_conformance::circuit_scenarios::motor_loop;
use florn_conformance::host;
use florn_conformance::scenario::Scenario;
use florn_conformance::shipped;
use florn_control::display::Record;
use florn_control::{Envelope, Message, Pacing, RunState, Unit, Value};
use florn_host::{Controller, Options};
use florn_platform::FixedPlatform;
use florn_ui_model::{Selection, ViewModel, inspector::Inspector, timeline};

type C = Controller<florn_engine_wasmtime::WasmtimeEngine>;

fn deliver(c: &mut C, vm: &mut ViewModel, replies: Vec<florn_control::Message>) {
    for reply in replies {
        vm.apply(&reply);
    }
    let batch: Vec<Record> = c.take_display();
    if !batch.is_empty() {
        vm.display(&batch);
    }
}

/// Every command the view asks, then, while the run is paced, its slices.
fn pump(c: &mut C, vm: &mut ViewModel) {
    loop {
        let out = vm.take_outbox();
        if out.is_empty() {
            let slice = c.pump(70);
            if slice.is_empty() {
                break;
            }
            deliver(c, vm, slice);
            continue;
        }
        for m in out {
            let replies = c.handle(Envelope::new(m));
            deliver(c, vm, replies);
        }
    }
}

/// The scenario open with its modules and a run ready, the Host keeping only the start.
fn opened(s: &Scenario) -> (C, ViewModel) {
    let mut c = Controller::new(
        host::engine(),
        Admission::default(),
        Box::new(FixedPlatform::default()),
        host::domains(),
        Options {
            checkpoint_interval: 0,
            display: true,
            ..host::options()
        },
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
    (c, vm)
}

fn step_to(c: &mut C, vm: &mut ViewModel, tick: u64) {
    vm.step(Unit::ToTick(tick));
    pump(c, vm);
}

fn to_end(c: &mut C, vm: &mut ViewModel) {
    vm.set_speed(Pacing::Fastest);
    vm.run();
    pump(c, vm);
    assert_eq!(vm.run.state, RunState::Ended);
}

/// The distance-vector triangle at 500 with link 1001 taken down there, then run to 2,200.
fn cut_at_500() -> (C, ViewModel) {
    let (mut c, mut vm) = opened(&shipped::dv_triangle(100));
    step_to(&mut c, &mut vm, 500);
    vm.set_link(1001, false);
    pump(&mut c, &mut vm);
    step_to(&mut c, &mut vm, 2_200);
    (c, vm)
}

fn link_up(vm: &ViewModel) -> bool {
    vm.topology.link(1001).expect("the link").up
}

/// How often a link's changes are told: in the world inspector's events and in the timeline. The
/// intervened link's is one; with `None`, every link's, the scenario's own changes included.
fn told(vm: &mut ViewModel, link: Option<u32>) -> (usize, usize) {
    vm.select(Selection::World);
    let Inspector::World(world) = &vm.inspector else {
        panic!("the world's inspector");
    };
    let of = |target: u32| link.is_none_or(|l| l == target);
    let events = world
        .events
        .iter()
        .filter(|(_, t, e, _)| e == "link-changed" && of(*t))
        .count();
    let lines = vm
        .timeline
        .entries
        .iter()
        .filter(|e| e.kind == timeline::Kind::Event && e.code == "link-changed" && of(e.target))
        .count();
    (events, lines)
}

/// The chain of a run that took the link down at 500 and never moved back.
fn never_moved() -> Option<String> {
    let (mut c, mut vm) = cut_at_500();
    to_end(&mut c, &mut vm);
    vm.run.chain.clone()
}

fn survives(c: &mut C, vm: &mut ViewModel) {
    assert!(
        vm.go_back.is_none() && vm.undone.is_empty(),
        "{:?}",
        vm.undone
    );
    assert_eq!(vm.interventions.len(), 1, "{:?}", vm.interventions);
    assert!(vm.interventions[0].applied_at.is_some());
    assert!(!link_up(vm), "the link is still down");
    assert_eq!(
        told(vm, Some(1001)),
        (1, 1),
        "said again on the way, listed once"
    );
    to_end(c, vm);
    assert_eq!(vm.interventions.len(), 1, "{:?}", vm.interventions);
    assert_eq!(told(vm, Some(1001)), (1, 1));
    assert_eq!(told(vm, None), (3, 3), "and the scenario's two, once each");
    assert!(!link_up(vm));
    assert_eq!(vm.run.chain, never_moved());
}

#[test]
fn an_intervention_before_the_tick_survives_a_move_back_and_is_listed_once() {
    let (mut c, mut vm) = cut_at_500();
    assert_eq!(told(&mut vm, Some(1001)), (1, 1));
    assert_eq!(
        told(&mut vm, None),
        (3, 3),
        "two more by the scenario's own changes"
    );
    assert!(vm.goto(1_500), "nothing to ask: nothing is undone");
    pump(&mut c, &mut vm);
    assert!(vm.run.now.is_some_and(|a| a.tick < 1_500));
    // And again, further back, still after it.
    assert!(vm.goto(900));
    pump(&mut c, &mut vm);
    survives(&mut c, &mut vm);
}

#[test]
fn it_survives_a_paced_move_back_too() {
    let (mut c, mut vm) = cut_at_500();
    vm.set_speed(Pacing::TicksPerSecond(1_000));
    pump(&mut c, &mut vm);
    assert!(vm.goto(1_500));
    pump(&mut c, &mut vm);
    assert_eq!(vm.run.state, RunState::Paused, "the way forward is done");
    assert!(vm.run.now.is_some_and(|a| a.tick > 500 && a.tick < 1_500));
    survives(&mut c, &mut vm);
}

#[test]
fn a_move_to_before_it_asks_undoes_it_and_the_link_is_up() {
    let (mut c, mut vm) = cut_at_500();
    assert!(!vm.goto(300), "asked first");
    vm.confirm_go_back();
    pump(&mut c, &mut vm);
    assert_eq!((vm.interventions.len(), vm.undone.len()), (0, 1));
    assert!(link_up(&vm));
    assert_eq!(told(&mut vm, None), (0, 0));
}

#[test]
fn a_scheduled_change_stays_listed_and_a_series_is_not_taken_twice_after_a_move_back() {
    let (mut c, mut vm) = opened(&motor_loop());
    let changes = |vm: &ViewModel| {
        vm.timeline
            .entries
            .iter()
            .filter(|e| e.kind == timeline::Kind::Change)
            .count()
    };
    let samples = |vm: &ViewModel| -> Vec<Vec<(u64, u32)>> {
        vm.series
            .list()
            .iter()
            .map(|s| s.samples().map(|p| (p.tick, p.value.to_bits())).collect())
            .collect()
    };
    let listed = changes(&vm);
    assert!(listed > 0, "the motor loop has a scheduled change");
    step_to(&mut c, &mut vm, 100_000_000);
    let first = samples(&vm);
    assert!(first.iter().any(|s| s.len() > 50), "the series are drawn");
    step_to(&mut c, &mut vm, 150_000_000);
    step_to(&mut c, &mut vm, 100_000_000);
    assert_eq!(changes(&vm), listed, "the scenario's, not the run's");
    assert_eq!(samples(&vm), first);
    // Paced, the way forward is told in slices.
    step_to(&mut c, &mut vm, 150_000_000);
    vm.set_speed(Pacing::TicksPerSecond(1_000_000_000));
    pump(&mut c, &mut vm);
    vm.step(Unit::ToTick(100_000_000));
    for m in vm.take_outbox() {
        let replies = c.handle(Envelope::new(m));
        deliver(&mut c, &mut vm, replies);
    }
    loop {
        let slice = c.pump(5_000_000);
        if slice.is_empty() {
            break;
        }
        deliver(&mut c, &mut vm, slice);
    }
    pump(&mut c, &mut vm);
    assert_eq!(samples(&vm), first);
}

#[test]
fn the_questions_list_and_the_notices_count_agree_with_a_request_not_yet_applied() {
    let (mut c, mut vm) = cut_at_500();
    step_to(&mut c, &mut vm, 2_500);
    // Taken and not applied: the run is paused.
    vm.set_link(1001, true);
    pump(&mut c, &mut vm);
    assert!(!vm.goto(1_500), "asked first");
    let named = vm.go_back.as_ref().expect("the question").undone.len();
    vm.confirm_go_back();
    let mut counted = None;
    for m in vm.take_outbox() {
        let replies = c.handle(Envelope::new(m));
        for reply in &replies {
            if let Message::Notification(n) = reply
                && n.code == "run.rewound"
            {
                counted = n.params.iter().find(|(k, _)| k == "undone").cloned();
            }
        }
        deliver(&mut c, &mut vm, replies);
    }
    pump(&mut c, &mut vm);
    assert_eq!(named, 1);
    assert_eq!(counted, Some(("undone".into(), Value::Count(named as u64))));
    assert_eq!(vm.undone.len(), named);
}
