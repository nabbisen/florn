//! The venue around the book (RFC 016 rules 1, 2, 4, 9, 12, 14; RFC 015 rules 8, 9 and 16):
//! the cases of RFC 016 section 10 that need latency, publication, the trading state, the tie
//! policy and bars, and the order of the classes at one instant. Written before the venue.

mod market_kit;

use florn_conformance::host;
use florn_control::display::Record as Display;
use florn_domain_market::wire::{Cancellation, Liquidity};
use florn_host::Advance;
use market_kit::*;

#[test]
fn a_buy_into_an_empty_book_rests_and_is_published_once() {
    let run = market(vec![agent("a", 5, "10:B,10000,5"), agent("o", 3, "")]).run();
    let bid = data(Some((10_000, 5)), None, None, false);
    // The instrument first; the answer after two latencies; the publication a tick later.
    assert_eq!(
        told(&run, 2),
        [(5, welcome()), (20, rested(1, 5)), (21, bid)]
    );
    assert_eq!(told(&run, 3), [(3, welcome()), (19, bid)]);
}

/// Three agents: two asks, then a buy across both levels that rests what is left.
fn two_levels() -> Market {
    market(vec![
        agent("b", 5, "10:S,10010,3"),
        agent("c", 5, "10:S,10020,4"),
        agent("a", 5, "30:B,10020,10"),
    ])
}

#[test]
fn a_buy_across_two_levels_is_told_to_each_side_in_order_and_published_once() {
    let run = two_levels().run();
    let ask = data(None, Some((10_010, 3)), None, false);
    let after = data(Some((10_020, 3)), None, Some((10_020, 4)), false);
    assert_eq!(
        told(&run, 4),
        [
            (5, welcome()),
            (21, ask),
            (40, filled(1, 10_010, 3, 7, Liquidity::Incoming)),
            (40, filled(1, 10_020, 4, 3, Liquidity::Incoming)),
            (40, rested(1, 3)),
            (41, after),
        ]
    );
    for (actor, quantity, price) in [(2, 3, 10_010), (3, 4, 10_020)] {
        assert_eq!(
            told(&run, actor),
            [
                (5, welcome()),
                (20, rested(1, quantity)),
                (21, ask),
                (40, filled(1, price, quantity, 0, Liquidity::Resting)),
                (41, after),
            ]
        );
    }
    // One report per execution, in the venue's tick, its fields as RFC 015 rule 8 fixes them.
    assert_eq!(
        trades(&run),
        [(35, [10_010, 3, 4, 2, 1]), (35, [10_020, 4, 4, 3, 1])]
    );
}

/// Ten orders of one activation, each a new best bid, and a halt in their tick: ten answers and
/// one `market-data`, with the state after the tenth and the halt.
#[test]
fn one_tick_of_changes_is_published_once() {
    let ten: Vec<String> = (1..=10).map(|i| format!("10:B,{},1", 10_000 + i)).collect();
    let script = format!("{};11:B,10020,1", ten.join(";"));
    let mut run = market(vec![agent("a", 5, &script), agent("o", 5, "")]).start();
    run.advance(Advance::ToTick(16));
    run.intervene_map(None, WORLD, &content("trading", "state", "halted"))
        .expect("a halt");
    run.run_to_end();
    // Applied at once at tick 15, after that instant's arrivals.
    let applied: Vec<u64> = run
        .log()
        .entries()
        .iter()
        .filter(|e| e.notification.code == "intervention.applied")
        .flat_map(|e| e.notification.params.iter())
        .filter_map(|(_, v)| match v {
            florn_control::Value::Instant(at) => Some(at.tick),
            _ => None,
        })
        .collect();
    assert_eq!(applied, [15]);
    let published = data(Some((10_010, 1)), None, None, true);
    let mut want = vec![(5, welcome())];
    want.extend((1..=10).map(|id| (20, rested(id, 1))));
    // The order that arrives a tick after the halt, behind that tick's publication.
    want.push((21, published));
    want.push((21, halted_order(11)));
    assert_eq!(told(&run, 2), want);
    assert_eq!(told(&run, 3), [(5, welcome()), (21, published)]);
}

#[test]
fn equal_prices_fill_in_the_order_the_tie_policy_handles_the_arrivals() {
    let case = |tie, seed: u64| {
        let mut m = market(vec![
            agent("b", 5, "10:S,10000,2"),
            agent("c", 5, "10:S,10000,2"),
            agent("a", 5, "30:B,10000,4"),
        ]);
        m.tie = tie;
        m.seed = seed;
        let run = m.run();
        // The order in which the venue handled the two asks, and the order of the sellers.
        let handled: Vec<u64> = host::sends(&run, VENUE)
            .into_iter()
            .filter(|(at, _, bytes)| at.tick == 15 && bytes[1] == 18)
            .map(|(_, port, _)| 2 + u64::from(port))
            .collect();
        let filled: Vec<u64> = trades(&run).iter().map(|(_, t)| t[3]).collect();
        assert_eq!(filled, handled, "{tie}, seed {seed}");
        filled
    };
    assert_eq!(case("by-identity", 1), [2, 3]);
    let seeded: Vec<Vec<u64>> = (1..=12).map(|seed| case("by-seed", seed)).collect();
    assert!(
        seeded.contains(&vec![2, 3]) && seeded.contains(&vec![3, 2]),
        "{seeded:?}"
    );
}

/// A resting ask, then an order and a cancel that arrive at tick 50.
fn at_fifty() -> Market {
    market(vec![
        agent("b", 5, "10:S,10000,2;45:C,1"),
        agent("a", 5, "45:B,10000,1;46:B,10000,1"),
    ])
}

/// A scheduled halt is class 0: the arrivals of its tick meet a halted venue. So does a halt
/// requested for a later tick. Trading resumes the same way.
#[test]
fn a_scheduled_halt_comes_before_the_arrivals_of_its_tick() {
    let ask = data(None, Some((10_000, 2)), None, false);
    let shut = data(None, None, None, true);
    let open = data(None, None, None, false);
    let check = |run: &host::Host| {
        assert_eq!(
            told(run, 3),
            [
                (5, welcome()),
                (21, ask),
                (55, halted_order(1)),
                (56, shut),
                (56, halted_order(2)),
                (76, open),
            ]
        );
        assert_eq!(
            told(run, 2),
            [
                (5, welcome()),
                (20, rested(1, 2)),
                (21, ask),
                (55, cancelled(1, 2, Cancellation::Requested)),
                (56, shut),
                (76, open),
            ]
        );
    };
    let mut scheduled = at_fifty();
    scheduled.changes = change(50, "trading", "state", "halted");
    scheduled
        .changes
        .push_str(&change(70, "trading", "state", "open"));
    check(&scheduled.run());
    let mut requested = at_fifty().start();
    for (at, state) in [(50, "halted"), (70, "open")] {
        requested
            .intervene_map(Some(at), WORLD, &content("trading", "state", state))
            .expect(state);
    }
    requested.run_to_end();
    check(&requested);
}

/// A halt applied at once at tick 50 lands after that tick's arrivals.
#[test]
fn a_halt_applied_at_once_comes_after_the_arrivals_of_its_instant() {
    let mut run = at_fifty().start();
    run.advance(Advance::ToTick(51));
    run.intervene_map(None, WORLD, &content("trading", "state", "halted"))
        .expect("a halt");
    run.run_to_end();
    let ask = data(None, Some((10_000, 2)), None, false);
    // Tick 50: the cancel empties the book; the order that arrives with it is handled too, and
    // which is handled first is the tie's: by identity, b's cancel, then a's buy, which rests.
    let after = data(Some((10_000, 1)), None, None, true);
    assert_eq!(
        told(&run, 3),
        [
            (5, welcome()),
            (21, ask),
            (55, rested(1, 1)),
            (56, after),
            (56, halted_order(2)),
        ]
    );
}

/// A trade at a span's end is in the later span; a span without a trade has no bar; the span
/// that holds the end is not reported.
#[test]
fn the_bars_are_what_a_hand_computation_gives() {
    let mut m = market(vec![
        agent("m", 5, "10:S,10000,10;10:S,10010,10;10:B,9990,10"),
        agent("t", 5, "45:B,m,2;65:B,m,9;95:B,m,1;345:S,m,1;415:B,m,1"),
    ]);
    m.end = 450;
    m.bar_span = 100;
    let run = m.run();
    let ticks: Vec<u64> = trades(&run).iter().map(|(at, _)| *at).collect();
    assert_eq!(ticks, [50, 70, 70, 100, 350, 420]);
    // start, open, high, low, close, volume, trades.
    assert_eq!(
        bars(&run),
        [
            (100, [0, 10_000, 10_010, 10_000, 10_010, 11, 3]),
            (200, [100, 10_010, 10_010, 10_010, 10_010, 1, 1]),
            (400, [300, 9_990, 9_990, 9_990, 9_990, 1, 1]),
        ]
    );
}

/// At one instant: the shock (class 0), the bar's timer (class 1), the arrivals (class 9), then
/// the reports (class 10). A scheduled change activates nobody and leaves no record of its own:
/// that it came first is shown by the arrival of its instant being refused.
#[test]
fn one_instant_is_handled_in_the_order_of_the_classes() {
    let mut m = market(vec![
        agent("b", 5, "10:S,10000,5"),
        // Arrives at 75 and trades; its answer reaches it at 100 over a latency of 25. The
        // second arrives at 100.
        agent("a", 25, "50:B,10000,1;75:B,10000,1"),
        agent("c", 5, "95:B,10000,1"),
    ]);
    m.end = 200;
    m.bar_span = 100;
    m.changes = change(100, "trading", "state", "halted");
    let run = m.run();
    let classes = |microstep| -> Vec<u8> {
        run.records()
            .expect("records")
            .iter()
            .filter_map(|r| match r {
                florn_kernel::trace::Record::Handled { key, .. }
                    if key.tick == 100 && key.microstep == microstep =>
                {
                    Some(key.class)
                }
                _ => None,
            })
            .collect()
    };
    assert_eq!(classes(0), [1, 9, 9, 10]);
    // The notice of the change of the trading state, at the next microstep.
    assert_eq!(classes(1), [11]);
    // The bar of the first span is reported at 100, before the arrival there is refused.
    assert_eq!(
        bars(&run),
        [(100, [0, 10_000, 10_000, 10_000, 10_000, 1, 1])]
    );
    assert!(told(&run, 4).contains(&(105, halted_order(1))));
}

/// Rule 2: every delivery with a delay is a flight; a `throttled` notice, which goes back to its
/// sender, is none, and nor is a message that was not sent.
#[test]
fn every_message_that_travels_is_a_flight_and_the_notice_is_none() {
    let mut options = host::options();
    options.display = true;
    let mut run = market(vec![agent("f", 5, "10:F,20,1,1")]).start_with(options);
    run.run_to_end();
    let flights: Vec<(u32, u32, u64)> = run
        .take_display()
        .into_iter()
        .filter_map(|r| match r {
            Display::Flight {
                connection,
                delay,
                sent,
                ..
            } => Some((u32::from(connection), delay as u32, sent)),
            _ => None,
        })
        .collect();
    let at = |tick| flights.iter().filter(|(_, _, sent)| *sent == tick).count();
    // A flight names its connection by its place among the scenario's: the one session.
    assert!(flights.iter().all(|(c, d, _)| *c == 0 && *d == 5));
    // The instrument; the sixteen orders sent; their answers; the publication.
    assert_eq!((at(0), at(10), at(15), at(16)), (1, 16, 16, 1));
    assert_eq!(flights.len(), 34);
}

/// Rule 4: flows receive no `market-data`; rule 9: they do receive `instrument`.
#[test]
fn a_flows_session_is_told_the_instrument_and_no_market_data() {
    let mut m = market(vec![agent("a", 5, "10:B,10000,5")]);
    m.flow = true;
    // Its first timer is past the end of the run, so that it sends nothing (`market_flow`).
    m.flow_config = "mean-gap = \"5000ns\"\n".to_string();
    let run = m.run();
    assert_eq!(venue_sent(&run, 1), [(0, welcome())]);
    assert!(told(&run, 2).contains(&(21, data(Some((10_000, 5)), None, None, false))));
}

/// Rule 4: the publication is sent only if the data differs from the last: an order that rests
/// and is cancelled in one tick leaves nothing to publish.
#[test]
fn a_change_undone_within_its_tick_is_not_published() {
    let run = market(vec![agent("a", 5, "10:B,10000,5;10:C,1")]).run();
    assert_eq!(
        told(&run, 2),
        [
            (5, welcome()),
            (20, rested(1, 5)),
            (20, cancelled(1, 5, Cancellation::Requested)),
        ]
    );
}
