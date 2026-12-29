//! A span older than the samples the chart holds is not a span with no trade (RFC 017 rule 3;
//! PR-72a), over the real Host: a market run of more bars than the series' ring holds
//! (RFC 014 rule 4), seen by the view model through a display that drops nothing.
use florn_admission::Admission;
use florn_conformance::host;
use florn_conformance::scenario::Scenario;
use florn_control::display::Record;
use florn_control::message::Query;
use florn_control::{Envelope, Message, Unit};
use florn_host::Controller;
use florn_platform::FixedPlatform;
use florn_ui_model::ViewModel;
use florn_ui_model::series::RING;
use florn_ui_model::topology::Point;
use florn_ui_scene::Item;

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

/// The same, with each batch of the display read before the notices that came with it, as a
/// browser's ring may be.
fn pump_display_first(c: &mut C, vm: &mut ViewModel) {
    for _ in 0..100_000 {
        let out = vm.take_outbox();
        if out.is_empty() {
            return;
        }
        for m in out {
            let replies = c.handle(Envelope::new(m));
            let batch: Vec<Record> = c.take_display();
            if !batch.is_empty() {
                vm.display(&batch);
            }
            for reply in replies {
                vm.apply(&reply);
            }
        }
    }
    panic!("the model's messages do not end");
}

/// The closed bars the chart holds, as the venue reports them: the span's start, open, high,
/// low, close, volume and trades.
fn closed_bars(vm: &ViewModel) -> Vec<[u64; 7]> {
    vm.market()
        .expect("a market")
        .bars
        .iter()
        .filter(|b| !b.in_progress)
        .map(|b| {
            let price = |p: i64| u64::try_from(p).expect("a price");
            [
                b.start,
                price(b.open),
                price(b.high),
                price(b.low),
                price(b.close),
                b.volume,
                b.trades.expect("its trades"),
            ]
        })
        .collect()
}

/// Whether the chart draws the wick of the span that starts at `start`.
fn drawn(vm: &ViewModel, items: &[Item], start: u64) -> bool {
    let vp = vm.plots.viewport;
    let middle = (vp.x_of(start) + vp.x_of(start + SPAN)) / 2.0;
    items.iter().any(|i| match i {
        Item::Clip { items, .. } => drawn(vm, items, start),
        Item::Lines { segments, .. } => segments
            .iter()
            .any(|s| s[0] == s[2] && (s[0] - middle).abs() < 0.5),
        _ => false,
    })
}

#[test]
fn after_a_go_back_past_the_ring_the_chart_holds_and_draws_the_trace_up_to_the_instant() {
    // The ring held only the last bars; the person goes back, long before them or among them.
    // The view model cuts the series at the instant and fills them again from the trace (RFC 017
    // rule 3): the chart holds the newest bars before the instant, the ring's worth at the most,
    // and draws them. This is not the scroll-back of RFC 014 rule 4, which is not built.
    let s = scenario();
    let reported = bars(&host::run(&s));
    assert!(reported.len() > RING + 500, "{}", reported.len());
    for pump_back in [pump, pump_display_first] {
        for target in [500 * SPAN, (RING as u64 + 500) * SPAN] {
            let (mut c, mut vm) = started(&s);
            vm.plots.viewport.size = Point {
                x: 1_200.0,
                y: 500.0,
            };
            run_to(&mut c, &mut vm, s.end);
            assert!(vm.goto(target));
            // The move answered, and the fill's window not yet: no span before the instant
            // that traded is said to have had no trade.
            for m in vm.take_outbox() {
                let replies = c.handle(Envelope::new(m));
                let batch: Vec<Record> = c.take_display();
                if !batch.is_empty() {
                    vm.display(&batch);
                }
                for reply in replies {
                    vm.apply(&reply);
                }
            }
            let m = vm.market().expect("a market");
            assert_eq!(m.incomplete_from, None, "nothing was dropped");
            for (tick, b) in reported.iter().filter(|(tick, _)| *tick < target) {
                let r = m.reading(b[0]).expect("a reading");
                assert!(
                    r.bar.is_some() || r.not_held,
                    "before the fill, the span reported at {tick}: {r:?}"
                );
            }
            pump_back(&mut c, &mut vm);
            pump_back(&mut c, &mut vm);
            let before: Vec<[u64; 7]> = reported
                .iter()
                .filter(|(tick, _)| *tick < target)
                .map(|(_, b)| *b)
                .collect();
            let want = &before[before.len().saturating_sub(RING)..];
            assert_eq!(closed_bars(&vm), want, "at {target}");
            assert_eq!(vm.incomplete_from(), None);
            let m = vm.market().expect("a market");
            let oldest = want[0][0];
            assert_eq!(
                m.held_from,
                (before.len() >= RING).then(|| oldest + SPAN - 1),
                "at {target}"
            );
            // The window follows: the latest bars up to the instant are on the canvas.
            let scene = florn_ui_scene::candles::market(&vm);
            let shown: Vec<&[u64; 7]> = want
                .iter()
                .filter(|b| b[0] >= vm.plots.viewport.from)
                .collect();
            assert!(shown.len() > 50, "at {target}: {}", shown.len());
            for b in shown {
                assert!(
                    drawn(&vm, &scene.items, b[0]),
                    "at {target}: the bar at {}",
                    b[0]
                );
            }
        }
    }
}

#[test]
fn a_go_back_after_lost_samples_is_filled_and_holds_what_a_run_without_them_would() {
    // A loss seen and not yet filled when the person goes back: the fill of the way back covers
    // it, the loss stays said until it is read, and nothing is left "not held" after.
    let s = scenario();
    let reported = bars(&host::run(&s));
    let target = (RING as u64 + 500) * SPAN;
    let (mut c, mut vm) = started(&s);
    // Read whole past the ring's worth, so that the chart has let bars go.
    for tick in [100 * SPAN, (RING as u64 + 100) * SPAN] {
        run_to(&mut c, &mut vm, tick);
    }
    // To the end, the step's own display lost: the next batch read shows it by its number,
    // before a window of what the step recorded is read.
    vm.step(Unit::ToTick(s.end));
    let mut step = vm.take_outbox();
    let after = step.split_off(1);
    for m in step {
        for reply in c.handle(Envelope::new(m)) {
            vm.apply(&reply);
        }
        let lost = c.take_display();
        assert!(lost.iter().any(|r| matches!(r, Record::Sample { .. })));
    }
    deliver(&mut c, &mut vm, after);
    let from = vm.incomplete_from().expect("the loss is seen");
    assert!(from < target, "{from}: before the instant gone back to");
    // A window is on its way when the person goes back.
    assert!(vm.goto(target));
    pump(&mut c, &mut vm);
    pump(&mut c, &mut vm);
    assert_eq!(vm.incomplete_from(), None, "filled");
    let before: Vec<[u64; 7]> = reported
        .iter()
        .filter(|(tick, _)| *tick < target)
        .map(|(_, b)| *b)
        .collect();
    let want = &before[before.len() - RING..];
    assert_eq!(closed_bars(&vm), want);
    assert_eq!(
        vm.market().expect("a market").held_from,
        Some(want[0][0] + SPAN - 1)
    );
}

/// Each of `messages` through the Host, its replies and display to the model.
fn deliver(c: &mut C, vm: &mut ViewModel, messages: Vec<Message>) {
    for m in messages {
        let replies = c.handle(Envelope::new(m));
        let batch: Vec<Record> = c.take_display();
        if !batch.is_empty() {
            vm.display(&batch);
        }
        for reply in replies {
            vm.apply(&reply);
        }
    }
}

#[test]
fn a_go_back_while_the_timeline_is_still_reading_takes_no_window_of_its_own_for_the_fills() {
    // The run has ended and the timeline reads its trace window by window. The person goes back
    // meanwhile: the window the timeline asked for after that is answered from the run gone
    // back, and is not the fill's.
    let s = scenario();
    let reported = bars(&host::run(&s));
    let target = 500 * SPAN;
    let (mut c, mut vm) = started(&s);
    vm.step(Unit::ToTick(s.end));
    let command = vm.take_outbox();
    deliver(&mut c, &mut vm, command);
    // Some windows are read and not all: what the timeline has read before the move, the fill
    // has to read again, and what it has not, the timeline still has to.
    let mut asked = vm.take_outbox();
    for _ in 0..4 {
        deliver(&mut c, &mut vm, asked);
        asked = vm.take_outbox();
    }
    assert!(
        asked
            .iter()
            .any(|m| matches!(m, Message::Query(Query::TraceWindow { from, .. }) if *from > 0)),
        "a later window of the timeline: {asked:?}"
    );
    assert!(vm.goto(target));
    let back = vm.take_outbox();
    // What was asked before the move is answered first, and the timeline asks for its next
    // window; the Host takes the move, and only then that question.
    deliver(&mut c, &mut vm, asked);
    let next = vm.take_outbox();
    assert!(
        next.iter()
            .any(|m| matches!(m, Message::Query(Query::TraceWindow { .. }))),
        "the timeline's next window: {next:?}"
    );
    deliver(&mut c, &mut vm, back);
    deliver(&mut c, &mut vm, next);
    pump(&mut c, &mut vm);
    pump(&mut c, &mut vm);
    let want: Vec<[u64; 7]> = reported
        .iter()
        .filter(|(tick, _)| *tick < target)
        .map(|(_, b)| *b)
        .collect();
    assert_eq!(closed_bars(&vm), want);
    // Nor is it the timeline's: its rows are those of a move made after the reading ended.
    let (mut whole_c, mut whole) = started(&s);
    run_to(&mut whole_c, &mut whole, s.end);
    assert!(whole.goto(target));
    pump(&mut whole_c, &mut whole);
    pump(&mut whole_c, &mut whole);
    let rows = |vm: &ViewModel| -> Vec<u64> {
        vm.timeline
            .entries
            .iter()
            .filter_map(|e| e.record)
            .collect()
    };
    assert_eq!(rows(&vm).len(), rows(&whole).len());
    assert!(
        rows(&vm) == rows(&whole),
        "the same records, in the same order"
    );
}
