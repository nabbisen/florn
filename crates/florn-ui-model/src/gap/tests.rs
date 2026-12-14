use super::*;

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
