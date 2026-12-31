//! A chart is never emptier than the run (RFC 017 rule 3; PR-72a): where the display lost
//! samples, a span without a bar is not a span without a trade; the chart says its bars are
//! incomplete while the run is running, and once it stops the series are filled from the trace
//! the view model reads, so that they equal those of a run without losses. Over the real Host,
//! with a display that loses whole batches, as both transports do (RFC 005 rule 14, version 3):
//! the model knows the loss by the number of the next batch it reads, and by nothing else.
use florn_admission::Admission;
use florn_conformance::host;
use florn_conformance::scenario::Scenario;
use florn_conformance::shipped;
use florn_control::display::{DisplayPath, Record};
use florn_control::message::{Progress, Query};
use florn_control::{Answer, At, Command, Envelope, ExportKind, Message, RunState, Unit};
use florn_host::Controller;
use florn_platform::FixedPlatform;
use florn_ui_model::ViewModel;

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

/// What the display reads of a take: all of it, or, through a lossy display, all but the batches
/// that carry samples. With the records lost.
fn read(take: &[Record], lossy: bool) -> (Vec<Record>, u64) {
    let (mut read, mut lost) = (Vec::new(), 0);
    for batch in take.split_inclusive(|r| matches!(r, Record::Instant { .. })) {
        if lossy && batch.iter().any(|r| matches!(r, Record::Sample { .. })) {
            lost += batch.len() as u64;
        } else {
            read.extend_from_slice(batch);
        }
    }
    (read, lost)
}

/// Pump the model's messages through the Host. The records a lossy display loses are counted
/// into the run's log, as the transport counts them.
fn pump(c: &mut C, vm: &mut ViewModel, lossy: bool) {
    // A model that asks without end is a defect, not a long test.
    for _ in 0..100_000 {
        let out = vm.take_outbox();
        if out.is_empty() {
            return;
        }
        for m in out {
            for reply in c.handle(Envelope::new(m)) {
                vm.apply(&reply);
            }
            let (batches, lost) = read(&c.take_display(), lossy);
            vm.display(&batches);
            if lost > 0 {
                tell_drops(c, vm, lost);
            }
        }
    }
    panic!("the model's messages do not end");
}

/// The next batch the Host writes reaches the page: a loss before it is seen by its number.
fn read_the_next_batch(c: &mut C, vm: &mut ViewModel) {
    let next = c.take_display();
    vm.display(&next);
}

/// The transport counted records dropped; the Host logs them and tells them on demand.
fn tell_drops(c: &mut C, vm: &mut ViewModel, lost: u64) {
    c.display_dropped(lost, DisplayPath::Ring);
    for n in c.drain() {
        vm.apply(&n);
    }
}

fn scenario(name: &str) -> Scenario {
    shipped::all()
        .into_iter()
        .find(|s| s.scenario.name == name)
        .unwrap_or_else(|| panic!("shipped scenario {name}"))
        .scenario
}

fn started(s: &Scenario, lossy: bool) -> (C, ViewModel) {
    open(controller(), s, lossy)
}

fn open(mut c: C, s: &Scenario, lossy: bool) -> (C, ViewModel) {
    let mut vm = ViewModel::new();
    vm.connect();
    pump(&mut c, &mut vm, false);
    vm.open_scenario(s.text(&s.hashes()).into_bytes());
    pump(&mut c, &mut vm, false);
    for bytes in s.modules().into_values() {
        vm.load_module(bytes);
    }
    pump(&mut c, &mut vm, false);
    vm.new_run(Some(1));
    pump(&mut c, &mut vm, lossy);
    (c, vm)
}

fn run_to(c: &mut C, vm: &mut ViewModel, tick: u64, lossy: bool) {
    vm.step(Unit::ToTick(tick));
    pump(c, vm, lossy);
    pump(c, vm, lossy);
}

/// Every series' samples, by series, as the model holds them.
fn samples(vm: &ViewModel) -> Vec<Vec<(u64, u32)>> {
    vm.series
        .list()
        .iter()
        .map(|s| s.samples().map(|p| (p.tick, p.value.to_bits())).collect())
        .collect()
}

#[test]
fn a_stopped_run_whose_display_dropped_samples_is_filled_to_what_a_run_without_drops_holds() {
    let s = scenario("market-latency");
    let (mut whole_c, mut whole) = started(&s, false);
    run_to(&mut whole_c, &mut whole, s.end, false);
    assert_eq!(whole.run.state, RunState::Ended);
    assert!(whole.incomplete_from().is_none());
    let want = samples(&whole);
    assert!(want.iter().any(|v| v.len() >= 3), "the run has samples");

    let (mut c, mut vm) = started(&s, true);
    run_to(&mut c, &mut vm, s.end, true);
    assert_eq!(vm.run.state, RunState::Ended);
    assert!(vm.status.dropped > 0, "the display dropped samples");
    assert_eq!(
        samples(&vm),
        want,
        "the series are what a run without drops holds"
    );
    assert_eq!(vm.market().unwrap().bars, whole.market().unwrap().bars);
    assert!(vm.incomplete_from().is_none(), "nothing is incomplete now");
}

#[test]
fn a_loss_in_a_run_the_timeline_had_read_is_filled_from_the_records_read_again() {
    // The first part of the run is read whole, with no loss; the rest loses samples: what the
    // timeline had read before the loss was seen is read again when the run stops.
    let s = scenario("market-latency");
    let (mut whole_c, mut whole) = started(&s, false);
    run_to(&mut whole_c, &mut whole, s.end, false);
    let (mut c, mut vm) = started(&s, true);
    run_to(&mut c, &mut vm, s.end / 3, false);
    assert!(vm.incomplete_from().is_none());
    run_to(&mut c, &mut vm, s.end, true);
    assert!(vm.status.dropped > 0);
    assert_eq!(samples(&vm), samples(&whole));
    assert!(vm.incomplete_from().is_none());
}

/// The state the run is told to be in, at the instant it has.
fn told(vm: &mut ViewModel, state: RunState) {
    let now = vm.run.now.unwrap_or(At {
        tick: 0,
        microstep: 0,
    });
    vm.apply(&Message::Progress(Progress {
        state,
        now,
        handled: vm.run.handled,
        records: vm.run.records,
    }));
}

/// The run advanced to `tick` through a lossy display, held at running as the shell's pace holds
/// it: the loss is seen, and nothing is read again until it stops.
fn run_held_running(c: &mut C, vm: &mut ViewModel, tick: u64) {
    vm.step(Unit::ToTick(tick));
    for m in vm.take_outbox() {
        for reply in c.handle(Envelope::new(m)) {
            vm.apply(&reply);
        }
        let (batches, lost) = read(&c.take_display(), true);
        told(vm, RunState::Running);
        vm.display(&batches);
        if lost > 0 {
            tell_drops(c, vm, lost);
        }
    }
}

#[test]
fn while_the_run_runs_a_span_the_display_lost_is_not_a_span_with_no_trade() {
    let s = scenario("market-latency");
    let (mut c, mut vm) = started(&s, true);
    run_held_running(&mut c, &mut vm, s.end);
    assert_eq!(vm.run.state, RunState::Running);
    assert!(vm.incomplete_from().is_some(), "the chart says so");
    // The display kept half of each report's samples: no bar is whole, and where a bar is lacking
    // the reading is not "no trade".
    assert!(vm.market().unwrap().bars.iter().all(|b| b.in_progress));
    vm.plots.put_cursor(s.end / 2);
    let reading = vm.market_reading().expect("a reading");
    assert!(
        reading.bar.is_none() && reading.incomplete,
        "not 'no trade'"
    );
    // The run stops: the series are filled and the note goes.
    told(&mut vm, RunState::Paused);
    pump(&mut c, &mut vm, true);
    assert!(vm.incomplete_from().is_none());
    let reading = vm.market_reading().expect("a reading");
    assert!(!reading.incomplete);
}

#[test]
fn a_fill_on_its_way_when_a_new_run_starts_is_not_taken_for_the_new_runs() {
    let s = scenario("market-latency");
    let (mut whole_c, mut whole) = started(&s, false);
    let (mut c, mut vm) = started(&s, true);
    run_held_running(&mut c, &mut vm, s.end / 2);
    assert!(vm.incomplete_from().is_some());
    // It stops, and the fill's window is asked for; the new run is asked for before it is answered.
    told(&mut vm, RunState::Paused);
    vm.reset();
    pump(&mut c, &mut vm, false);
    assert_eq!(vm.run.now.map(|a| a.tick), Some(0), "the new run");
    assert!(
        vm.incomplete_from().is_none(),
        "a new run has nothing to fill"
    );
    run_to(&mut c, &mut vm, s.end / 4, false);
    run_to(&mut whole_c, &mut whole, s.end / 4, false);
    assert_eq!(samples(&vm), samples(&whole));
    let trace_entries = |vm: &ViewModel| {
        vm.timeline
            .entries
            .iter()
            .filter(|e| e.record.is_some())
            .count()
    };
    assert_eq!(
        trace_entries(&vm),
        trace_entries(&whole),
        "the window of the old run is not in the new run's timeline"
    );
}

/// The run to `tick` with a page that reads nothing of the display meanwhile, as a tab behind
/// another: the replies arrive, the timeline reads the records, and the series lack samples that
/// nothing has said are lost.
fn run_unread(c: &mut C, vm: &mut ViewModel, tick: u64) {
    vm.step(Unit::ToTick(tick));
    for _ in 0..100_000 {
        let out = vm.take_outbox();
        if out.is_empty() {
            return;
        }
        for m in out {
            for reply in c.handle(Envelope::new(m)) {
                vm.apply(&reply);
            }
            let _ = c.take_display();
        }
    }
    panic!("the model's messages do not end");
}

#[test]
fn a_loss_seen_after_the_timeline_read_the_records_is_filled_from_them_read_again() {
    let s = scenario("market-latency");
    let (mut whole_c, mut whole) = started(&s, false);
    run_to(&mut whole_c, &mut whole, s.end, false);
    let (mut c, mut vm) = started(&s, true);
    run_unread(&mut c, &mut vm, s.end);
    assert!(vm.incomplete_from().is_none(), "nothing has arrived since");
    assert_ne!(samples(&vm), samples(&whole), "the series lack samples");
    // The loss is seen while the run is told to be running: nothing is read again until it stops.
    told(&mut vm, RunState::Running);
    read_the_next_batch(&mut c, &mut vm);
    assert!(vm.incomplete_from().is_some());
    assert!(
        !vm.take_outbox()
            .iter()
            .any(|m| matches!(m, Message::Query(Query::TraceWindow { .. }))),
        "no record is read again while the run runs"
    );
    told(&mut vm, RunState::Ended);
    pump(&mut c, &mut vm, true);
    assert!(vm.incomplete_from().is_none());
    assert_eq!(samples(&vm), samples(&whole));
}

#[test]
fn a_move_back_keeps_a_drop_before_it_to_be_filled() {
    let s = scenario("market-latency");
    let (mut whole_c, mut whole) = started(&s, false);
    run_to(&mut whole_c, &mut whole, s.end, false);
    // The display loses the first bar's samples and keeps the second's; the person goes back to
    // just after the second bar, where the first is before the instant and only the fill has it.
    let ticks: Vec<u64> = whole
        .market()
        .unwrap()
        .bars
        .iter()
        .filter(|b| !b.in_progress)
        .map(|b| b.end)
        .collect();
    assert!(ticks.len() >= 2, "two bars were reported");
    let target = ticks[1] + 1;
    assert!(whole.goto(target));
    pump(&mut whole_c, &mut whole, false);
    let (mut c, mut vm) = started(&s, false);
    run_unread(&mut c, &mut vm, ticks[1] - 1);
    // The rest of the run is read, and the loss seen by the first batch of it.
    vm.step(Unit::ToTick(s.end));
    for m in vm.take_outbox() {
        for reply in c.handle(Envelope::new(m)) {
            vm.apply(&reply);
        }
        told(&mut vm, RunState::Running);
        read_the_next_batch(&mut c, &mut vm);
    }
    assert!(vm.incomplete_from().is_some());
    // The way back is read whole, so that what fills the series is the loss seen before and not
    // one of the way back (which would make a gap of its own); the first bar is older than what
    // the series kept, and the series do not take it again from the way back.
    assert!(vm.goto(target));
    pump(&mut c, &mut vm, false);
    assert!(vm.incomplete_from().is_none());
    assert_eq!(samples(&vm), samples(&whole));
}

#[test]
fn a_run_that_goes_on_while_the_fill_is_on_its_way_is_read_to_its_end_and_the_note_goes() {
    // The run stops and the fill asks for its window; before the answer arrives the run goes on
    // and ends, so that the timeline cannot ask for its own window meanwhile.
    let s = scenario("market-latency");
    let (mut whole_c, mut whole) = started(&s, false);
    run_to(&mut whole_c, &mut whole, s.end, false);
    let (mut c, mut vm) = started(&s, true);
    // The timeline has read all there is, so that the window asked for next is the fill's.
    run_unread(&mut c, &mut vm, s.end / 2);
    told(&mut vm, RunState::Running);
    read_the_next_batch(&mut c, &mut vm);
    let _ = vm.take_outbox();
    let read = |vm: &ViewModel| {
        vm.timeline
            .entries
            .iter()
            .filter(|e| e.record.is_some())
            .count()
    };
    let half = read(&vm);
    told(&mut vm, RunState::Paused);
    let asked = vm.take_outbox();
    assert!(
        matches!(
            asked.as_slice(),
            [
                Message::Query(Query::RunState),
                Message::Query(Query::TraceWindow { from: 0, .. }),
                ..
            ]
        ),
        "the fill's window, from a record the timeline has read: {asked:?}"
    );
    // Everything else is answered first, the run's state among it, so that nothing is left
    // that would ask for the trace again.
    vm.step(Unit::ToTick(s.end));
    pump(&mut c, &mut vm, false);
    assert_eq!(vm.run.state, RunState::Ended);
    assert_eq!(read(&vm), half, "the timeline has not asked for more yet");
    for m in asked {
        for reply in c.handle(Envelope::new(m)) {
            vm.apply(&reply);
        }
    }
    pump(&mut c, &mut vm, false);
    assert!(vm.incomplete_from().is_none(), "nothing is incomplete now");
    assert_eq!(read(&vm), read(&whole), "the timeline holds the whole run");
    assert_eq!(samples(&vm), samples(&whole));
}

#[test]
fn a_refused_open_changes_neither_the_chart_nor_the_timeline() {
    let s = scenario("market-latency");
    let (mut c, mut vm) = started(&s, false);
    run_to(&mut c, &mut vm, s.end / 2, false);
    let held = |vm: &ViewModel| {
        let read = vm.timeline.entries.iter().filter(|e| e.record.is_some());
        (samples(vm), read.count(), vm.run.state)
    };
    vm.plots.put_cursor(s.end / 4);
    let before = held(&vm);
    assert_eq!(before.2, RunState::Paused);
    assert!(
        before.0.iter().any(|v| !v.is_empty()),
        "the run has samples"
    );
    let loaded = vm.scenario.clone();
    let other = scenario("market-lab");
    vm.open_scenario(other.text(&other.hashes()).into_bytes());
    let mut refused = false;
    for m in vm.take_outbox() {
        for reply in c.handle(Envelope::new(m)) {
            refused |= format!("{reply:?}").contains("control.not-now");
            vm.apply(&reply);
        }
    }
    pump(&mut c, &mut vm, false);
    assert!(refused, "a paused run takes no other scenario");
    assert_eq!(
        vm.scenario, loaded,
        "the Host answers the scenario it holds, whole, while a run exists"
    );
    assert_eq!(vm.plots.cursor, Some(s.end / 4), "nothing was reset");
    assert_eq!(held(&vm), before);
}

#[test]
fn what_is_left_unread_of_a_run_is_not_read_into_the_next_and_its_drops_are_not_counted() {
    let s = scenario("market-latency");
    let (mut c, mut vm) = started(&s, false);
    // The first run's display is written and not read before the person resets.
    vm.step(Unit::ToTick(s.end / 2));
    for m in vm.take_outbox() {
        for reply in c.handle(Envelope::new(m)) {
            vm.apply(&reply);
        }
    }
    let unread = c.take_display();
    let old = unread
        .iter()
        .find_map(|r| match r {
            Record::Instant { run, .. } => Some(*run),
            _ => None,
        })
        .expect("a batch");
    pump(&mut c, &mut vm, false);
    vm.reset();
    pump(&mut c, &mut vm, false);
    assert_eq!(vm.run.now.map(|a| a.tick), Some(0), "the new run");
    let fresh = samples(&vm);
    vm.display(&unread);
    assert_eq!(samples(&vm), fresh, "nothing of the old run");
    assert!(vm.incomplete_from().is_none());
    // What the transport counted of the old run is not the new run's loss.
    c.display_dropped_of(old, 5, DisplayPath::Ring);
    for n in c.drain() {
        vm.apply(&n);
    }
    assert_eq!(vm.status.dropped, 0);
    c.display_dropped_of(old.wrapping_add(1), 5, DisplayPath::Ring);
    for n in c.drain() {
        vm.apply(&n);
    }
    assert_eq!(vm.status.dropped, 5);
}

#[test]
fn a_move_back_a_restore_and_a_branch_each_start_a_display_run() {
    // What was written before and is still unread must not be read into the history that
    // follows (RFC 005 rule 14).
    let s = scenario("market-latency");
    let (mut c, _vm) = started(&s, false);
    let mut run_after = |command: Command| {
        for reply in c.handle(Envelope::new(Message::Command(command.clone()))) {
            let said = format!("{reply:?}");
            assert!(!said.contains("\"control."), "{command:?}: {said}");
        }
        match c.take_display().last() {
            Some(Record::Instant { run, .. }) => *run,
            other => panic!("{command:?}: {other:?}"),
        }
    };
    let to = |tick: u64| Command::Advance {
        unit: Unit::ToTick(tick),
    };
    let first = run_after(to(s.end / 2));
    assert_eq!(run_after(to(s.end * 3 / 4)), first, "going on is the same");
    let back = run_after(to(s.end / 4));
    assert_ne!(back, first, "a move back");
    let restored = run_after(Command::Restore { checkpoint: 0 });
    assert_ne!(restored, back, "a restore");
    let branched = run_after(Command::Branch);
    assert_ne!(branched, restored, "a branch");
}

// PR-77e: a fill ends only when it has read what was lost (RFC 017 rule 3, amended 2026-12-30;
// RFC 009 rule 9). Over a Host that keeps only the records since its last checkpoint, as the
// browser's does, so that a window of what was lost needs a re-execution.

fn started_as_the_browser_does(s: &Scenario) -> (C, ViewModel) {
    let c = Controller::new(
        host::engine(),
        Admission::default(),
        Box::new(FixedPlatform::default()),
        host::domains(),
        florn_host::Options {
            checkpoint_interval: 20,
            checkpoint_memory: u64::MAX,
            records_since_checkpoint: true,
            ..host::options()
        },
    );
    open(c, s, true)
}

/// A run to a quarter of the scenario read whole, then to three quarters unread; the loss is
/// noticed by the next batch while the model is told that the run runs, so that nothing of it
/// has been asked for again, and the Host stands at an instant boundary.
fn lost_and_not_yet_asked(c: &mut C, vm: &mut ViewModel, s: &Scenario) {
    run_to(c, vm, s.end / 4, false);
    run_unread(c, vm, s.end / 4 * 3);
    told(vm, RunState::Running);
    read_the_next_batch(c, vm);
    assert!(vm.incomplete_from().is_some(), "the loss is seen");
}

/// Whether the Host stands within an instant, where it cannot make its first records again.
fn within_an_instant(c: &mut C) -> bool {
    let ask = Message::Query(Query::TraceWindow { from: 0, count: 1 });
    c.handle(Envelope::new(ask))
        .iter()
        .any(|m| matches!(m, Message::Notification(n) if n.code == "control.not-now"))
}

/// The spans the chart says had no trade, or does not hold, or may lack, by where they begin and
/// end: (from, to, not held, incomplete).
fn without_bar(vm: &ViewModel) -> Vec<(u64, u64, bool, bool)> {
    vm.market()
        .unwrap()
        .stops()
        .iter()
        .filter(|r| r.bar.is_none() && !r.pending)
        .map(|r| (r.from, r.to, r.not_held, r.incomplete))
        .collect()
}

/// No span the chart says had no trade has a bar in the run without losses.
fn no_false_no_trade(vm: &ViewModel, whole: &ViewModel, what: &str) {
    let bars = whole.market().unwrap().bars;
    for (from, to, not_held, incomplete) in without_bar(vm) {
        if not_held || incomplete {
            continue;
        }
        let lost: Vec<_> = bars
            .iter()
            .filter(|b| !b.in_progress && b.start >= from && b.end <= to)
            .collect();
        assert!(
            lost.is_empty(),
            "{what}: {from} to {to} reads no trade over {lost:?}"
        );
    }
}

/// The run of `s` to `tick` with nothing lost.
fn whole_to(s: &Scenario, tick: u64) -> ViewModel {
    let (mut c, mut vm) = started(s, false);
    run_to(&mut c, &mut vm, tick, false);
    vm
}

fn refusals_are_not_told(vm: &ViewModel) {
    assert!(
        !vm.notices
            .iter()
            .any(|n| n.notification.code.starts_with("control.")),
        "the view's own question is not a person's to hear: {:?}",
        vm.notices
    );
}

#[test]
fn a_step_during_the_fill_keeps_the_note_until_a_window_can_be_answered() {
    let s = scenario("market-latency");
    let (mut c, mut vm) = started_as_the_browser_does(&s);
    run_to(&mut c, &mut vm, s.end / 4, false);
    run_unread(&mut c, &mut vm, s.end / 4 * 3);
    // Stepped, one event at a time, to where the Host stands within an instant; the loss is
    // noticed by the last step's batch and only then is anything read again.
    for _ in 0..200 {
        vm.step(Unit::OneEvent);
        for m in vm.take_outbox() {
            for reply in c.handle(Envelope::new(m)) {
                vm.apply(&reply);
            }
        }
        if within_an_instant(&mut c) {
            break;
        }
        let _ = c.take_display();
    }
    assert!(within_an_instant(&mut c), "no instant of two events");
    told(&mut vm, RunState::Running);
    read_the_next_batch(&mut c, &mut vm);
    assert!(vm.incomplete_from().is_some(), "the loss is seen");
    told(&mut vm, RunState::Paused);
    pump(&mut c, &mut vm, false);
    assert_eq!(vm.run.state, RunState::Paused);
    assert!(
        vm.incomplete_from().is_some(),
        "the lost range has not been read: the note stays"
    );
    refusals_are_not_told(&vm);
    let now = vm.run.now.unwrap().tick;
    no_false_no_trade(&vm, &whole_to(&s, now), "within an instant");
    // At the next stop that can be answered, the fill goes on and the note goes.
    vm.step(Unit::OneInstant);
    pump(&mut c, &mut vm, false);
    assert!(vm.incomplete_from().is_none(), "nothing is incomplete now");
    let now = vm.run.now.unwrap().tick;
    let whole = whole_to(&s, now);
    assert_eq!(vm.market().unwrap().bars, whole.market().unwrap().bars);
    no_false_no_trade(&vm, &whole, "after the next instant");
    refusals_are_not_told(&vm);
}

#[test]
fn a_branch_during_the_fill_leaves_the_parents_lost_spans_not_held() {
    let s = scenario("market-latency");
    let (mut c, mut vm) = started_as_the_browser_does(&s);
    lost_and_not_yet_asked(&mut c, &mut vm, &s);
    let point = vm.run.now.unwrap().tick;
    let whole = whole_to(&s, point);
    // Branched before the loss could be filled: the records before the point are the parent's.
    vm.branch();
    pump(&mut c, &mut vm, false);
    assert!(vm.run.parent.is_some(), "branched");
    assert!(
        vm.incomplete_from().is_none(),
        "all that can be read has been"
    );
    refusals_are_not_told(&vm);
    no_false_no_trade(&vm, &whole, "after the branch");
    assert!(
        without_bar(&vm).iter().any(|r| r.2),
        "the parent's lost spans are not held: {:?}",
        without_bar(&vm)
    );
    assert!(!vm.unheld().is_empty());
    // The branch goes on: its own spans are held, from the live stream and from a fill.
    run_to(&mut c, &mut vm, s.end, true);
    assert!(vm.incomplete_from().is_none());
    let whole = whole_to(&s, s.end);
    no_false_no_trade(&vm, &whole, "the branch ended");
    let after = |vm: &ViewModel| {
        let bars = vm.market().unwrap().bars;
        bars.into_iter()
            .filter(|b| b.start >= point)
            .collect::<Vec<_>>()
    };
    assert!(!after(&whole).is_empty(), "spans after the point");
    assert_eq!(after(&vm), after(&whole));
    let records = |vm: &ViewModel| vm.timeline.entries.iter().filter_map(|e| e.record).max();
    assert_eq!(records(&vm), records(&whole), "the timeline went on");
}

#[test]
fn an_empty_answer_does_not_end_a_fill() {
    let s = scenario("market-latency");
    let (mut c, mut vm) = started(&s, false);
    lost_and_not_yet_asked(&mut c, &mut vm, &s);
    told(&mut vm, RunState::Paused);
    let mut asked = 0;
    for m in vm.take_outbox() {
        // The fill's window reads again what the timeline has read.
        if let Message::Query(Query::TraceWindow { from, .. }) = m {
            assert!(from < vm.run.records, "the fill's window: from {from}");
            asked += 1;
            vm.apply(&Message::Answer(Answer::TraceWindow(Vec::new())));
        }
    }
    assert_eq!(asked, 1, "the fill's window");
    assert!(vm.incomplete_from().is_some(), "nothing has been read");
    // The next stop asks again.
    told(&mut vm, RunState::Paused);
    pump(&mut c, &mut vm, false);
    assert!(vm.incomplete_from().is_none());
    let now = vm.run.now.unwrap().tick;
    assert_eq!(samples(&vm), samples(&whole_to(&s, now)));
}

/// A branch made while the page was away, the loss running across its point: what is before the
/// point is not held, and what the branch has of its own is read.
#[test]
fn a_loss_across_a_branchs_point_is_read_from_the_point_on() {
    let s = scenario("market-latency");
    let (mut c, mut vm) = started_as_the_browser_does(&s);
    run_to(&mut c, &mut vm, s.end / 4, false);
    run_unread(&mut c, &mut vm, s.end / 2);
    let point = vm.run.now.unwrap().tick;
    vm.branch();
    for _ in 0..100 {
        for m in vm.take_outbox() {
            for reply in c.handle(Envelope::new(m)) {
                vm.apply(&reply);
            }
            let _ = c.take_display();
        }
    }
    assert!(vm.run.parent.is_some(), "branched");
    run_unread(&mut c, &mut vm, s.end / 4 * 3);
    assert!(vm.incomplete_from().is_none(), "nothing has arrived since");
    told(&mut vm, RunState::Running);
    read_the_next_batch(&mut c, &mut vm);
    assert!(vm.incomplete_from().is_some(), "the loss is seen");
    told(&mut vm, RunState::Paused);
    pump(&mut c, &mut vm, false);
    assert!(vm.incomplete_from().is_none());
    refusals_are_not_told(&vm);
    let now = vm.run.now.unwrap().tick;
    let whole = whole_to(&s, now);
    no_false_no_trade(&vm, &whole, "across the point");
    let after = |vm: &ViewModel| {
        let bars = vm.market().unwrap().bars;
        bars.into_iter()
            .filter(|b| b.start >= point)
            .collect::<Vec<_>>()
    };
    assert!(!after(&whole).is_empty(), "spans after the point");
    assert_eq!(after(&vm), after(&whole), "the branch's own spans");
    assert!(
        without_bar(&vm).iter().all(|r| !r.2 || r.1 <= point),
        "nothing after the point is not held: {:?}",
        without_bar(&vm)
    );
    assert!(without_bar(&vm).iter().any(|r| r.2), "the parent's are");
}

// PR-77f: a run continued from a checkpoint file keeps its resume point as its start (RFC 009,
// amended 2026-12-31).

/// The scenario open in a page over `c`, with no run yet.
fn scenario_open(c: &mut C, s: &Scenario) -> ViewModel {
    let mut vm = ViewModel::new();
    vm.connect();
    pump(c, &mut vm, false);
    vm.open_scenario(s.text(&s.hashes()).into_bytes());
    pump(c, &mut vm, false);
    for bytes in s.modules().into_values() {
        vm.load_module(bytes);
    }
    pump(c, &mut vm, false);
    vm
}

/// The checkpoint file of a run of `s` taken at `tick`, and the events it had handled.
fn checkpoint_at(s: &Scenario, tick: u64) -> (Vec<u8>, u64) {
    let (mut c, mut vm) = started(s, false);
    run_to(&mut c, &mut vm, tick, false);
    vm.take_checkpoint();
    pump(&mut c, &mut vm, false);
    let index = vm.checkpoints.len() as u32 - 1;
    vm.confirm_export(ExportKind::Checkpoint { index });
    pump(&mut c, &mut vm, false);
    let file = vm.take_exported().expect("the checkpoint file").bytes;
    (file, vm.run.handled)
}

/// A page that loads `file`, over a Host that keeps only the records since its last checkpoint
/// and takes its first one `interval` events into the whole run.
fn resumed(s: &Scenario, file: Vec<u8>, interval: u64) -> (C, ViewModel) {
    let mut c = Controller::new(
        host::engine(),
        Admission::default(),
        Box::new(FixedPlatform::default()),
        host::domains(),
        florn_host::Options {
            checkpoint_interval: interval,
            checkpoint_memory: u64::MAX,
            records_since_checkpoint: true,
            ..host::options()
        },
    );
    let mut vm = scenario_open(&mut c, s);
    vm.load_checkpoint(file);
    pump(&mut c, &mut vm, false);
    assert_eq!(vm.run.state, RunState::Paused);
    (c, vm)
}

#[test]
fn a_loaded_checkpoint_stands_at_its_instant_before_anything_happens() {
    let s = scenario("market-latency");
    let (file, _) = checkpoint_at(&s, s.end / 4);
    let (_, vm) = resumed(&s, file, 1_000_000);
    let now = vm.run.now.expect("an instant").tick;
    assert!(now > 0);
    assert_eq!(vm.topology.instant, now, "the status line's instant");
}

#[test]
fn a_loss_across_a_resumed_runs_first_checkpoint_is_filled_from_the_resume_point() {
    let s = scenario("market-latency");
    let (file, handled) = checkpoint_at(&s, s.end / 4);
    let (mut c, mut vm) = resumed(&s, file, handled + 20);
    let resume = vm.run.now.unwrap().tick;
    let span = vm.bar_span().expect("a market");
    // Everything from just after the resume point is lost, across the run's first checkpoint.
    run_unread(&mut c, &mut vm, s.end / 4 * 3);
    told(&mut vm, RunState::Running);
    read_the_next_batch(&mut c, &mut vm);
    assert!(vm.incomplete_from().is_some(), "the loss is seen");
    told(&mut vm, RunState::Paused);
    pump(&mut c, &mut vm, false);
    assert!(
        vm.incomplete_from().is_none(),
        "all that can be read has been"
    );
    refusals_are_not_told(&vm);
    let now = vm.run.now.unwrap().tick;
    let whole = whole_to(&s, now);
    let from_the_next_span = |vm: &ViewModel| {
        let bars = vm.market().unwrap().bars;
        bars.into_iter()
            .filter(|b| b.start >= resume.next_multiple_of(span))
            .collect::<Vec<_>>()
    };
    assert!(!from_the_next_span(&whole).is_empty(), "spans after it");
    assert_eq!(from_the_next_span(&vm), from_the_next_span(&whole));
    no_false_no_trade(&vm, &whole, "after the resume point");
    let not_held: Vec<_> = without_bar(&vm).into_iter().filter(|r| r.2).collect();
    assert!(
        not_held
            .iter()
            .all(|r| r.1 <= resume.next_multiple_of(span)),
        "only what is before the resume point is not held: {not_held:?} (resumed at {resume})"
    );
}
