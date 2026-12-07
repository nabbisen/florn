//! The flow's draws and its follow of its own orders (RFC 016 rule 10).

use super::*;

fn params(max_walk: u32, mean_gap: u64) -> FlowParams {
    FlowParams {
        mean_gap,
        max_offset: 4,
        max_size: 6,
        market_orders_per_thousand: 250,
        max_walk,
    }
}

fn flow(max_walk: u32) -> Flow {
    Flow::new(1, 4, 2, params(max_walk, 5))
}

fn held(client_id: u64, side: Side, quantity: u64) -> Held {
    Held {
        client_id,
        side,
        price: Some(10_000),
        quantity,
        cancelling: false,
    }
}

/// One draw for the first gap and six at each timer, whatever the order did and wherever the
/// model price stands: the stream's count is the same on every Host.
#[test]
fn a_timer_draws_five_values_and_a_gap_whatever_the_price() {
    for start in [1, 5_000, 100_000] {
        let mut f = flow(3);
        let mut model = start;
        assert_eq!(f.start(100_000), f.next);
        assert_eq!(f.drawn(), 1);
        for n in 1..=40 {
            f.draw(&mut model, (1, 100_000), 100_000);
            assert_eq!(f.drawn(), 1 + 6 * n, "timer {n} from {start}");
        }
    }
}

/// A step that would leave the bounds is not taken: the price stays.
#[test]
fn the_model_price_stays_within_the_bounds() {
    let mut f = flow(9);
    let mut model = 3;
    f.start(100_000);
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..300 {
        f.draw(&mut model, (1, 6), 100_000);
        assert!((1..=6).contains(&model), "{model}");
        seen.insert(model);
    }
    assert_eq!(seen.len(), 6, "every price of the range was reached");
}

/// A gap that lands at or after the end sets no timer, and the draw is made all the same.
#[test]
fn no_timer_is_set_at_or_after_the_end() {
    let mut f = flow(0);
    assert_eq!(f.start(1), None);
    assert_eq!(f.drawn(), 1);
    let mut g = Flow::new(1, 4, 2, params(0, 5));
    let first = g.start(1_000).expect("a gap");
    let mut model = 100;
    let draw = g.draw(&mut model, (1, 1_000), first + 1);
    assert_eq!(draw.delay, None);
    assert_eq!(g.next, None);
    assert_eq!(g.drawn(), 7);
    // At the end exactly: the timer would be at the end, where no event is handled.
    let mut h = Flow::new(1, 4, 2, params(0, 5));
    let at = h.start(1_000).expect("a gap");
    let mut twin = h.clone();
    let (mut m, mut n) = (100, 100);
    let drawn = h.draw(&mut m, (1, 1_000), 10_000);
    let gap = drawn.delay.expect("a timer");
    assert_eq!(h.next, Some(at + gap));
    assert_eq!(twin.draw(&mut n, (1, 1_000), at + gap).delay, None);
    let mut before = Flow::new(1, 4, 2, params(0, 5));
    before.start(1_000);
    let mut o = 100;
    assert!(
        before
            .draw(&mut o, (1, 1_000), at + gap + 1)
            .delay
            .is_some()
    );
}

/// What the stream is: the domain's, owned by the flow's identity, with the purpose `flow`, at
/// the position a checkpoint gives it.
#[test]
fn the_stream_is_the_flows_and_goes_on_from_its_count() {
    let mut f = flow(2);
    let mut model = 50;
    f.start(100_000);
    for _ in 0..5 {
        f.draw(&mut model, (1, 100), 100_000);
    }
    let mut twin = flow(2);
    twin.set_drawn(f.drawn());
    assert_eq!(twin.drawn(), f.drawn());
    let (mut a, mut b) = (model, model);
    f.next = Some(10);
    twin.next = Some(10);
    let (x, y) = (
        f.draw(&mut a, (1, 100), 1_000),
        twin.draw(&mut b, (1, 100), 1_000),
    );
    assert_eq!(
        (a, x.quantity, x.offset, x.delay),
        (b, y.quantity, y.offset, y.delay)
    );
    // Another identity draws from another stream.
    let mut other = Flow::new(1, 5, 2, params(2, 5));
    other.start(100_000);
    assert_ne!(other.next, {
        let mut same = flow(2);
        same.start(100_000)
    });
}

/// An order is gone when it is filled to zero, cancelled or rejected; a fill that leaves
/// something leaves the order; a rejected cancel only frees the order of its mark.
#[test]
fn the_flow_follows_its_orders_through_the_reports() {
    let mut f = flow(0);
    f.held = vec![
        held(1, Side::Buy, 5),
        held(2, Side::Sell, 4),
        held(3, Side::Buy, 3),
        held(4, Side::Sell, 2),
    ];
    let filled = |client_id, quantity, remaining| FromVenue::Filled {
        instrument: 7,
        client_id,
        price: 10_000,
        quantity,
        remaining,
        liquidity: crate::wire::Liquidity::Resting,
    };
    f.report(&filled(1, 2, 3));
    assert_eq!(f.held[0].quantity, 3);
    f.report(&filled(1, 3, 0));
    assert_eq!(
        f.held.iter().map(|h| h.client_id).collect::<Vec<_>>(),
        [2, 3, 4]
    );
    f.report(&FromVenue::Cancelled {
        instrument: 7,
        client_id: 2,
        quantity: 4,
        reason: crate::wire::Cancellation::Requested,
    });
    f.report(&FromVenue::Rejected {
        instrument: 7,
        client_id: 3,
        request: Request::Order,
        reason: crate::wire::Rejection::Halted,
    });
    assert_eq!(f.held.iter().map(|h| h.client_id).collect::<Vec<_>>(), [4]);
    f.held[0].cancelling = true;
    f.report(&FromVenue::Rejected {
        instrument: 7,
        client_id: 4,
        request: Request::Cancel,
        reason: crate::wire::Rejection::OrderUnknown,
    });
    assert_eq!(f.held, [held(4, Side::Sell, 2)]);
    // What is not about an order is nothing to it.
    f.report(&FromVenue::Rested {
        instrument: 7,
        client_id: 4,
        quantity: 2,
    });
    assert_eq!(f.held.len(), 1);
}

/// PR-70a, case F7. A flow's execution with itself is told to it twice, once for each of its
/// orders, the resting order's message first (RFC 016 rule 10 as amended): the flow holds an ask
/// of 2 (client 1) and has sent a market buy of 1 (client 2); the venue says `filled` of 1 with 1
/// left to order 1, then `filled` of 1 with 0 left to order 2. The ask stays with 1 lot, the market
/// order is gone, and nothing is counted as not sent. A second self-execution of the rest of the
/// ask by a limit buy (client 3, 1 lot) leaves nothing held.
#[test]
fn one_execution_with_itself_is_two_reports_one_for_each_of_its_orders() {
    let mut f = flow(0);
    f.held = vec![held(1, Side::Sell, 2), held(2, Side::Buy, 1)];
    let filled = |client_id, remaining, liquidity| FromVenue::Filled {
        instrument: 7,
        client_id,
        price: 10_000,
        quantity: 1,
        remaining,
        liquidity,
    };
    f.report(&filled(1, 1, crate::wire::Liquidity::Resting));
    f.report(&filled(2, 0, crate::wire::Liquidity::Incoming));
    assert_eq!(f.held, [held(1, Side::Sell, 1)]);
    assert_eq!(f.not_sent, 0);
    f.held.push(held(3, Side::Buy, 1));
    f.report(&filled(1, 0, crate::wire::Liquidity::Resting));
    f.report(&filled(3, 0, crate::wire::Liquidity::Incoming));
    assert!(f.held.is_empty());
}

/// What has not arrived at the venue is what its last `client-id` has not reached.
#[test]
fn what_is_in_flight_is_what_the_venue_has_not_seen() {
    let mut f = flow(0);
    f.held = vec![
        held(1, Side::Buy, 5),
        held(2, Side::Sell, 4),
        held(3, Side::Buy, 3),
        held(4, Side::Buy, 2),
    ];
    assert_eq!(f.pending(0), (10, 4));
    assert_eq!(f.pending(1), (5, 4));
    assert_eq!(f.pending(2), (5, 0));
    assert_eq!(f.pending(4), (0, 0));
}

#[test]
fn every_reason_has_a_name_and_a_code_that_reads_back() {
    let all = [
        Reason::Halted,
        Reason::PriceBound,
        Reason::PositionLimit,
        Reason::CashRange,
        Reason::InFlight,
    ];
    for r in all {
        assert_eq!(Reason::of(r.code()), Some(r));
    }
    let names: std::collections::BTreeSet<_> = all.iter().map(|r| r.name()).collect();
    assert_eq!(names.len(), all.len());
    assert_eq!(Reason::of(0), None);
    assert_eq!(Reason::of(6), None);
}
