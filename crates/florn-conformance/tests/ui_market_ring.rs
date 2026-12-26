//! A span older than the samples the chart holds is not a span with no trade (RFC 017 rule 3;
//! PR-72a), over the real Host: a market run of more bars than the series' ring holds
//! (RFC 014 rule 4), seen by the view model through a display that drops nothing.
use florn_admission::Admission;
use florn_conformance::host;
use florn_conformance::scenario::Scenario;
use florn_control::display::Record;
use florn_control::{Envelope, Unit};
use florn_host::Controller;
use florn_platform::FixedPlatform;
use florn_ui_model::ViewModel;
use florn_ui_model::series::RING;

mod market_kit;
use market_kit::*;

type C = Controller<florn_engine_wasmtime::WasmtimeEngine>;

/// Bars of 1 µs, the market of a taker that trades each 100 ns for more bars than the ring.
const SPAN: u64 = 1_000;
const BARS: u64 = RING as u64 + 1_500;

fn scenario() -> Scenario {
    let mut m = market(vec![shipped(
        "taker",
        "t0",
        100,
        "period = \"100ns\"\nsize = 1\n",
    )]);
    m.flow = true;
    m.flow_config = "mean-gap = \"200ns\"\n".to_string();
    m.bar_span = SPAN;
    m.end = BARS * SPAN;
    m.scenario()
}

fn pump(c: &mut C, vm: &mut ViewModel) {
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
            if !batch.is_empty() {
                vm.display(&batch);
            }
        }
    }
    panic!("the model's messages do not end");
}

fn started(s: &Scenario) -> (C, ViewModel) {
    let mut c: C = Controller::new(
        host::engine(),
        Admission::default(),
        Box::new(FixedPlatform::default()),
        host::domains(),
        host::options(),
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

fn run_to(c: &mut C, vm: &mut ViewModel, tick: u64) {
    vm.step(Unit::ToTick(tick));
    pump(c, vm);
    pump(c, vm);
}

#[test]
fn a_span_before_the_oldest_bar_the_ring_holds_is_not_held_and_not_a_span_with_no_trade() {
    let s = scenario();
    let (mut c, mut vm) = started(&s);
    run_to(&mut c, &mut vm, s.end);
    let m = vm.market().expect("a market");
    let closed: Vec<_> = m.bars.iter().filter(|b| !b.in_progress).collect();
    assert_eq!(
        closed.len(),
        RING,
        "the chart holds the ring's worth of bars"
    );
    let held = m.held_from.expect("the ring has let bars go");
    assert!(
        held < closed[0].end,
        "the newest let go is before the oldest held"
    );
    let first = m.reading(10).expect("a reading");
    assert!(
        first.bar.is_none() && first.not_held,
        "the first span: {first:?}"
    );
    assert!(
        !m.reading(held).expect("a reading").not_held,
        "the oldest held bar is a bar"
    );
}

#[test]
fn after_a_go_back_past_the_ring_the_series_are_rebuilt_by_the_replays_display() {
    // The ring held only the last bars; the person goes back to bar 500, long before them. The
    // Host replays to the instant and its display writes the samples again, so the chart holds
    // the bars before the instant (RFC 009 rule 7; the model cuts the series at the instant and
    // the replay fills them). This is not the scroll-back of RFC 014 rule 4, which is not built.
    let s = scenario();
    let (mut c, mut vm) = started(&s);
    run_to(&mut c, &mut vm, s.end);
    let target = 500 * SPAN;
    assert!(vm.goto(target));
    pump(&mut c, &mut vm);
    pump(&mut c, &mut vm);
    let m = vm.market().expect("a market");
    let closed = m.bars.iter().filter(|b| !b.in_progress).count();
    assert!(
        closed >= 499,
        "the bars before the instant are there: {closed}"
    );
    let early = m.reading(10).expect("a reading");
    assert!(early.bar.is_some(), "the first span is a bar: {early:?}");
    // What the ring had let go is rewritten from the checkpoint the replay started at: nothing
    // is missing when that is the start, and what lies before it is when it is not.
    let from = vm
        .checkpoints
        .iter()
        .map(|c| c.instant.tick)
        .filter(|t| *t <= target)
        .max();
    assert_eq!(m.held_from, from.and_then(|c| c.checked_sub(1)), "{from:?}");
}
