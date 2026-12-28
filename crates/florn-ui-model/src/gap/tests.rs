use super::*;
use crate::timeline::{Entry, Kind};
use florn_control::At;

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

#[test]
fn a_drop_told_when_nothing_was_recorded_since_the_fill_reads_nothing_again() {
    let mut vm = ViewModel::new();
    vm.records_available = 100;
    vm.trace_seen = 100;
    vm.note_drop();
    assert!(!vm.filling(), "the trace read whole: filled at once");
    // The timeline holds what it read, so that a fill would ask for those records again, and the
    // answer to that query would be told as a drop in its turn.
    vm.timeline.entries.push(Entry {
        at: At {
            tick: 5,
            microstep: 0,
        },
        kind: Kind::Notice,
        class: 0,
        origin: 0,
        target: 0,
        code: String::new(),
        metered: 0,
        detail: String::new(),
        params: Vec::new(),
        sends: Vec::new(),
        record: Some(90),
        delivered: None,
    });
    vm.note_drop();
    assert!(!vm.filling(), "nothing recorded since");
    assert!(!vm.window_pending);
    vm.records_available = 140;
    vm.trace_seen = 140;
    vm.run.state = RunState::Running;
    vm.note_drop();
    assert!(vm.filling(), "records since: their samples may be gone");
    vm.run.state = RunState::Paused;
    vm.step_fill();
    assert!(vm.window_pending, "and they are read again");
    // A move back or a new run forgets what was filled.
    vm.reset_gap(None);
    vm.run.state = RunState::Running;
    vm.note_drop();
    assert!(vm.filling());
}
