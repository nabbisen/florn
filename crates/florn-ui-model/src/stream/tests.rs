use super::*;

impl ViewModel {
    /// What a test shows without a Host: `records` as the next batch of display run 0, closed by
    /// the instant among them, else by the tick 0, which moves nothing.
    pub(crate) fn show(&mut self, records: &[Record]) {
        let is_instant = |r: &&Record| matches!(r, Record::Instant { .. });
        let tick = match records.iter().rev().find(is_instant) {
            Some(&Record::Instant { tick, .. }) => tick,
            _ => 0,
        };
        let mut batch: Vec<Record> = records.iter().filter(|r| !is_instant(r)).copied().collect();
        self.stream.run = Some(0);
        batch.push(Record::Instant {
            tick,
            run: 0,
            batch: self.stream.next,
        });
        self.display(&batch);
    }
}

fn sample(tick: u64) -> Record {
    Record::Sample {
        index: 0,
        actor: 1,
        value: 1.0,
        tick,
    }
}

/// A batch of one sample, closed at `tick` as the batch `batch` of the display run `run`.
fn batch(run: u16, batch: u32, tick: u64) -> Vec<Record> {
    vec![sample(tick), Record::Instant { tick, run, batch }]
}

fn at(run: u16, batches: u32) -> Option<DisplayPosition> {
    Some(DisplayPosition { run, batches })
}

/// A model that reads display run 1 with a trace of `records` it has read all of, the run
/// running, so that what is lost stays noted.
fn running() -> ViewModel {
    let mut vm = ViewModel::new();
    vm.run.state = florn_control::RunState::Running;
    vm.stream_position(at(1, 0), 0);
    vm
}

#[test]
fn a_missing_batch_is_a_loss_from_the_instant_of_the_last_batch_received() {
    let mut vm = running();
    vm.display(&batch(1, 0, 10));
    vm.display(&batch(1, 1, 20));
    assert_eq!(vm.incomplete_from(), None);
    // Batches 2 and 3 never come.
    vm.display(&batch(1, 4, 50));
    assert_eq!(vm.incomplete_from(), Some(20));
    // A later loss leaves the first where it is.
    vm.display(&batch(1, 9, 100));
    assert_eq!(vm.incomplete_from(), Some(20));
}

#[test]
fn a_first_batch_that_is_not_number_0_has_lost_those_before_it() {
    let mut vm = running();
    vm.display(&batch(1, 3, 40));
    assert_eq!(vm.incomplete_from(), Some(0));
}

#[test]
fn batches_of_one_read_are_each_counted() {
    let mut vm = running();
    let mut read = batch(1, 0, 10);
    read.extend(batch(1, 1, 20));
    read.extend(batch(1, 3, 40));
    vm.display(&read);
    assert_eq!(vm.incomplete_from(), Some(20));
}

#[test]
fn a_batch_of_another_display_run_is_not_read_into_this_one() {
    let mut vm = running();
    vm.display(&batch(2, 0, 90));
    assert_eq!(vm.topology.instant, 0, "not read");
    vm.display(&batch(1, 0, 10));
    assert_eq!(vm.topology.instant, 10);
    assert_eq!(vm.incomplete_from(), None);
    // A new run: what was on show is forgotten, and run 2's batch, read before the run state
    // named it, is read then; run 1's late batch is not.
    vm.forget_run();
    vm.display(&batch(1, 1, 20));
    assert_eq!(vm.topology.instant, 0);
    vm.stream_position(at(2, 1), 90);
    assert_eq!(vm.topology.instant, 90);
    vm.display(&[]);
    assert_eq!(vm.incomplete_from(), None, "nothing of run 2 is missing");
}

#[test]
fn batches_read_before_any_run_state_are_held_and_read_when_it_names_them() {
    let mut vm = ViewModel::new();
    vm.display(&batch(1, 0, 10));
    assert_eq!(vm.topology.instant, 0);
    vm.stream_position(at(1, 1), 10);
    assert_eq!(vm.topology.instant, 10);
    vm.display(&[]);
    assert_eq!(vm.incomplete_from(), None);
}

#[test]
fn what_the_host_had_written_and_was_not_read_is_lost() {
    let mut vm = running();
    vm.display(&batch(1, 0, 10));
    // The run state says three batches were written; the read that follows brings none.
    vm.stream_position(at(1, 3), 50);
    assert_eq!(vm.incomplete_from(), None, "they may be on their way");
    vm.display(&[]);
    assert_eq!(vm.incomplete_from(), Some(10));
    // Nothing more is missing: the next batch is the fourth.
    let mut vm = running();
    vm.display(&batch(1, 0, 10));
    vm.stream_position(at(1, 2), 20);
    vm.display(&batch(1, 1, 20));
    assert_eq!(vm.incomplete_from(), None);
}

#[test]
fn a_display_run_that_goes_on_from_the_one_on_show_loses_what_was_not_read_of_it() {
    // A branch at the tick 50, of which the old display run was read up to 10.
    let mut vm = running();
    vm.display(&batch(1, 0, 10));
    vm.stream_position(at(2, 0), 50);
    assert_eq!(vm.incomplete_from(), Some(10));
    // Read up to the instant and past it (a move back): nothing is lost.
    let mut vm = running();
    vm.display(&batch(1, 0, 60));
    vm.stream_position(at(2, 0), 50);
    vm.display(&batch(2, 0, 55));
    assert_eq!(vm.incomplete_from(), None);
    // What the new display run loses is from the instant moved to, not from before the move.
    vm.display(&batch(2, 2, 70));
    assert_eq!(vm.incomplete_from(), Some(55));
}

#[test]
fn no_more_than_a_bound_of_other_runs_batches_is_held_and_the_rest_is_missed() {
    let mut vm = ViewModel::new();
    vm.run.state = florn_control::RunState::Running;
    for n in 0..HELD_BATCHES as u32 + 1 {
        vm.display(&batch(1, n, u64::from(n)));
    }
    vm.stream_position(at(1, HELD_BATCHES as u32 + 1), 200);
    assert_eq!(vm.incomplete_from(), Some(0), "batch 0 was let go");
}
