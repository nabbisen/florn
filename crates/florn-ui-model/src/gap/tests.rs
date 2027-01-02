use super::*;
use florn_control::message::{Answer, control_invalid, control_not_now};
use florn_control::{At, Message};

#[test]
fn a_window_of_a_fill_that_was_on_its_way_when_the_run_was_forgotten_is_dropped_on_arrival() {
    let mut vm = ViewModel::new();
    vm.gap.from = Some(5);
    vm.gap.inflight = Some(0);
    vm.window_pending = true;
    vm.reset_gap(None);
    assert_eq!(vm.incomplete_from(), None);
    assert!(
        vm.fill_from_window(&[]),
        "the answer of the old fill is taken and forgotten"
    );
    assert!(
        !vm.fill_from_window(&[]),
        "the next answer is the timeline's"
    );
}

#[test]
fn a_new_run_forgets_the_drop_and_what_was_to_be_read_again() {
    let mut vm = ViewModel::new();
    vm.gap.from = Some(9);
    vm.gap.refill = Some((1, 5));
    vm.forget_run();
    assert_eq!(vm.incomplete_from(), None);
    assert_eq!(vm.gap.refill, None);
}

#[test]
fn a_move_back_keeps_a_drop_before_the_instant_it_reaches_and_forgets_one_after_it() {
    let mut vm = ViewModel::new();
    vm.gap.from = Some(10);
    vm.reset_gap(Some(20));
    assert_eq!(vm.incomplete_from(), Some(10));
    vm.reset_gap(Some(10));
    assert_eq!(
        vm.incomplete_from(),
        None,
        "a drop at the instant is after the move"
    );
}

/// A stopped run with a trace of 30,000 records the timeline has read, its samples lost from
/// tick 10 on, and the fill's first window on its way.
fn filling() -> ViewModel {
    let mut vm = ViewModel::new();
    vm.run.state = RunState::Paused;
    vm.run.now = Some(At {
        tick: 100,
        microstep: 0,
    });
    vm.records_available = 30_000;
    vm.trace_seen = 30_000;
    vm.gap.from = Some(10);
    vm.gap.refill = Some((0, 30_000));
    vm.step_fill();
    vm
}

/// The first record of every window asked for since the last look.
fn asked(vm: &mut ViewModel) -> Vec<u64> {
    vm.take_outbox()
        .into_iter()
        .filter_map(|m| match m {
            Message::Query(Query::TraceWindow { from, .. }) => Some(from),
            _ => None,
        })
        .collect()
}

fn window_at(tick: u64) -> Message {
    Message::Answer(Answer::TraceWindow(vec![TraceEntry::Intervention {
        at: At { tick, microstep: 0 },
        seq: 0,
        len: 0,
    }]))
}

#[test]
fn a_window_refused_as_out_of_range_is_not_held_alone_and_the_fill_goes_on() {
    let mut vm = filling();
    assert_eq!(asked(&mut vm), [0]);
    vm.apply(&Message::Notification(control_invalid(
        "trace-window",
        "out-of-range",
        "from",
    )));
    assert_eq!(asked(&mut vm), [10_000], "the rest is still read");
    vm.apply(&window_at(40));
    assert_eq!(
        vm.unheld(),
        [(10, 40)],
        "only what lies in what was refused"
    );
    assert!(vm.filling());
}

fn refuse(vm: &mut ViewModel) {
    vm.apply(&Message::Notification(control_invalid(
        "trace-window",
        "out-of-range",
        "from",
    )));
}

#[test]
fn refused_records_with_none_read_after_them_are_not_held_up_to_the_instant() {
    let mut vm = filling();
    for from in [0, 10_000, 20_000] {
        assert_eq!(asked(&mut vm), [from]);
        refuse(&mut vm);
    }
    assert_eq!(asked(&mut vm), [0u64; 0], "nothing is asked twice");
    assert_eq!(vm.unheld(), [(10, 100)]);
    assert!(!vm.filling(), "all that can be read has been");
}

#[test]
fn a_refused_window_of_the_timeline_is_passed_alone_while_something_is_lost() {
    let mut vm = filling();
    vm.gap = Gap {
        from: Some(10),
        ..Gap::default()
    };
    vm.window_pending = false;
    vm.take_outbox();
    vm.trace_seen = 1_000;
    vm.step_fill();
    vm.fetch_trace();
    assert_eq!(asked(&mut vm), [1_000]);
    refuse(&mut vm);
    assert_eq!(asked(&mut vm), [11_000], "not on from the end");
    assert_eq!(vm.unheld(), [(0, 0); 0], "until the next is read");
    vm.apply(&window_at(60));
    assert_eq!(vm.unheld(), [(10, 60)]);
    assert!(vm.filling());
}

#[test]
fn a_refused_window_of_a_fill_backward_keeps_what_was_read_after_it() {
    let mut vm = filling();
    vm.take_outbox();
    vm.gap = Gap {
        from: Some(0),
        whole: true,
        backward: true,
        refill: Some((0, 20_000)),
        inflight: Some(10_000),
        read_from: Some(80),
        ..Gap::default()
    };
    refuse(&mut vm);
    assert_eq!(asked(&mut vm), [0u64; 0]);
    assert_eq!(vm.unheld(), [(0, 80)]);
    assert!(!vm.filling());
}

fn not_now(vm: &mut ViewModel) {
    vm.apply(&Message::Notification(control_not_now(
        "trace-window",
        RunState::Ended,
    )));
}

#[test]
fn only_a_run_that_has_ended_with_its_window_refused_needs_a_move_back_to_fill() {
    let mut vm = filling();
    assert!(!vm.fill_needs_move_back(), "the window is on its way");
    not_now(&mut vm);
    assert!(
        !vm.fill_needs_move_back(),
        "a paused run has a later stop, as after a step of one event"
    );
    vm.run.state = RunState::Ended;
    assert!(vm.fill_needs_move_back());
    vm.step_fill();
    assert!(!vm.fill_needs_move_back(), "asked again: not yet answered");
    // An answer that holds nothing leaves what is to be read, with nothing on its way.
    vm.apply(&Message::Answer(Answer::TraceWindow(Vec::new())));
    assert!(vm.incomplete_from().is_some());
    assert!(
        !vm.fill_needs_move_back(),
        "an answered window is no refusal"
    );
}

#[test]
fn a_run_that_ended_and_is_still_being_filled_does_not_ask_for_a_move_back() {
    let mut vm = filling();
    vm.run.state = RunState::Ended;
    assert!(!vm.fill_needs_move_back());
    not_now(&mut vm);
    vm.reset_gap(Some(100));
    assert!(
        !vm.fill_needs_move_back(),
        "a move back forgets the refusal"
    );
}
