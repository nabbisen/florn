//! A chart is never emptier than the run (RFC 017 rule 3; PR-72a): where the display dropped
//! samples, a span without a bar is not a span without a trade; the chart says its bars are
//! incomplete while the run is running, and once it stops the series are filled from the trace
//! the view model reads, so that they equal those of a run without drops. Over the real Host,
//! with a display that drops every second sample and a Host that tells it (`telemetry.dropped`).
use florn_admission::Admission;
use florn_conformance::host;
use florn_conformance::scenario::Scenario;
use florn_conformance::shipped;
use florn_control::display::{DisplayPath, Record};
use florn_control::message::{Progress, Query};
use florn_control::{At, Envelope, Message, RunState, Unit};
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

thread_local! {
    /// When above 0, a lossy display drops exactly the samples before this tick (the test's own).
    static EARLIEST_KEPT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// The records the display keeps: all of them, or all but every second sample and the bars'
/// highs (the series 7 of the venue, whose reports are the only ones of the market it draws).
fn kept(batch: &[Record], lossy: bool) -> Vec<Record> {
    batch
        .iter()
        .enumerate()
        .filter(|(i, r)| {
            // Every second sample, and every bar's high: no bar is whole in a lossy display.
            let earliest = EARLIEST_KEPT.with(|e| e.get());
            !(lossy
                && match r {
                    Record::Sample { tick, .. } if earliest > 0 => *tick < earliest,
                    Record::Sample { index, .. } => *index == 7 || i % 2 == 1,
                    _ => false,
                })
        })
        .map(|(_, r)| *r)
        .collect()
}

fn pump(c: &mut C, vm: &mut ViewModel, lossy: bool) {
    pump_telling(c, vm, lossy, true, &mut 0);
}

/// Pump the model's messages through the Host. A lossy display drops every second sample; the
/// drops are told (`telemetry.dropped`) as they happen when `tell`, and counted into `lost`.
fn pump_telling(c: &mut C, vm: &mut ViewModel, lossy: bool, tell: bool, lost_total: &mut u64) {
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
            let batch: Vec<Record> = c.take_display();
            let shown = kept(&batch, lossy);
            let lost = batch.len() - shown.len();
            if !shown.is_empty() {
                vm.display(&shown);
            }
            *lost_total += lost as u64;
            if lost > 0 && tell {
                tell_drops(c, vm, lost as u64);
            }
        }
    }
    panic!("the model's messages do not end");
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
    let mut c = controller();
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
fn a_drop_in_a_run_the_timeline_had_read_is_filled_from_the_records_read_again() {
    // The first part of the run is read whole, with no drop; the rest loses samples: what the
    // timeline had read before the drop was told is read again when the run stops.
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
/// it: the drops are told, and nothing is read again until it stops.
fn run_held_running(c: &mut C, vm: &mut ViewModel, tick: u64) {
    vm.step(Unit::ToTick(tick));
    for m in vm.take_outbox() {
        for reply in c.handle(Envelope::new(m)) {
            vm.apply(&reply);
        }
        let batch: Vec<Record> = c.take_display();
        let shown = kept(&batch, true);
        let lost = batch.len() - shown.len();
        vm.display(&shown);
        told(vm, RunState::Running);
        if lost > 0 {
            c.display_dropped(lost as u64, DisplayPath::Ring);
            for n in c.drain() {
                vm.apply(&n);
            }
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
    vm.new_run(Some(1));
    pump(&mut c, &mut vm, false);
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

/// The run to `tick` through a lossy display that tells nothing of its drops until later: the
/// timeline reads the records, and the series lack samples nobody has said so of.
fn run_silently_lossy(c: &mut C, vm: &mut ViewModel, tick: u64) -> u64 {
    let mut lost = 0;
    vm.step(Unit::ToTick(tick));
    pump_telling(c, vm, true, false, &mut lost);
    pump_telling(c, vm, true, false, &mut lost);
    lost
}

#[test]
fn a_drop_told_after_the_timeline_read_the_records_is_filled_from_them_read_again() {
    let s = scenario("market-latency");
    let (mut whole_c, mut whole) = started(&s, false);
    run_to(&mut whole_c, &mut whole, s.end, false);
    let (mut c, mut vm) = started(&s, true);
    let lost = run_silently_lossy(&mut c, &mut vm, s.end);
    assert!(
        lost > 0 && vm.incomplete_from().is_none(),
        "nobody has said so"
    );
    assert_ne!(samples(&vm), samples(&whole), "the series lack samples");
    // The drop is told while the run is told to be running: nothing is read again until it stops.
    told(&mut vm, RunState::Running);
    tell_drops(&mut c, &mut vm, lost);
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
    EARLIEST_KEPT.with(|e| e.set(ticks[1]));
    let (mut c, mut vm) = started(&s, true);
    let lost = run_silently_lossy(&mut c, &mut vm, s.end);
    assert!(lost > 0);
    told(&mut vm, RunState::Running);
    tell_drops(&mut c, &mut vm, lost);
    // The way back is read through a display that keeps everything, so that what fills the series
    // is the drop that was told before and not the drops of the way back (which would make a gap
    // of their own); the first bar is older than what the series kept, and the series do not take
    // it again from the way back.
    EARLIEST_KEPT.with(|e| e.set(0));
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
    let lost = run_silently_lossy(&mut c, &mut vm, s.end / 2);
    told(&mut vm, RunState::Running);
    tell_drops(&mut c, &mut vm, lost);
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
            [Message::Query(Query::TraceWindow { from: 0, .. }), ..]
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
