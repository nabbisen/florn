//! The hand-worked cases of RFC 016 section 10 for rules 4 to 8 and 11, each with its exact
//! messages in order. They were written before the matching.

use super::*;
use crate::wire::{Cancellation, FromVenue, Liquidity, Rejection, Request, Side, ToVenue};

const INSTRUMENT: u32 = 7;
const MIN: i64 = 9_000;
const MAX: i64 = 11_000;
/// The sessions, by their connections' identities; the owner of session `n` is actor `10 · n`.
const A: u32 = 10;
const B: u32 = 20;
const C: u32 = 30;

fn limits() -> SessionLimits {
    SessionLimits {
        latency: 1,
        max_order: 100,
        max_position: 150,
        max_resting: 3,
        max_in_flight: 16,
    }
}

fn venue() -> Venue {
    let sessions = [A, B, C].map(|s| (s, 10 * s, limits()));
    Venue::new(INSTRUMENT, MIN, MAX, sessions)
}

fn arrive(v: &mut Venue, session: u32, payload: &[u8]) -> Vec<Out> {
    v.arrival(session, payload).expect("no checked step fails")
}

/// An order; `None` for a market order's price.
fn order(
    v: &mut Venue,
    session: u32,
    client_id: u64,
    side: Side,
    price: Option<i64>,
    quantity: u64,
) -> Vec<Out> {
    let message = ToVenue::Order {
        instrument: INSTRUMENT,
        client_id,
        side,
        price,
        quantity,
    };
    arrive(v, session, &message.encode())
}

fn buy(v: &mut Venue, session: u32, client_id: u64, price: i64, quantity: u64) -> Vec<Out> {
    order(v, session, client_id, Side::Buy, Some(price), quantity)
}

fn sell(v: &mut Venue, session: u32, client_id: u64, price: i64, quantity: u64) -> Vec<Out> {
    order(v, session, client_id, Side::Sell, Some(price), quantity)
}

fn cancel(v: &mut Venue, session: u32, client_id: u64) -> Vec<Out> {
    let message = ToVenue::Cancel {
        instrument: INSTRUMENT,
        client_id,
    };
    arrive(v, session, &message.encode())
}

fn send(session: u32, message: FromVenue) -> Out {
    Out::Send { session, message }
}

fn rested(session: u32, client_id: u64, quantity: u64) -> Out {
    send(
        session,
        FromVenue::Rested {
            instrument: INSTRUMENT,
            client_id,
            quantity,
        },
    )
}

fn filled(
    session: u32,
    client_id: u64,
    price: i64,
    quantity: u64,
    remaining: u64,
    liquidity: Liquidity,
) -> Out {
    send(
        session,
        FromVenue::Filled {
            instrument: INSTRUMENT,
            client_id,
            price,
            quantity,
            remaining,
            liquidity,
        },
    )
}

fn cancelled(session: u32, client_id: u64, quantity: u64, reason: Cancellation) -> Out {
    send(
        session,
        FromVenue::Cancelled {
            instrument: INSTRUMENT,
            client_id,
            quantity,
            reason,
        },
    )
}

fn rejected(session: u32, client_id: u64, request: Request, reason: Rejection) -> Out {
    send(
        session,
        FromVenue::Rejected {
            instrument: INSTRUMENT,
            client_id,
            request,
            reason,
        },
    )
}

/// An order's rejection, alone.
fn no(session: u32, client_id: u64, reason: Rejection) -> Vec<Out> {
    vec![rejected(session, client_id, Request::Order, reason)]
}

/// One execution as it is told: the resting order's message, the incoming order's, the report.
/// `resting` and `incoming` are a session, a `client-id` and what remains of the order.
fn execution(
    price: i64,
    quantity: u64,
    resting: (u32, u64, u64),
    incoming: (u32, u64, u64),
    aggressor: Side,
) -> [Out; 3] {
    let (buyer, seller) = match aggressor {
        Side::Buy => (incoming.0, resting.0),
        Side::Sell => (resting.0, incoming.0),
    };
    [
        filled(
            resting.0,
            resting.1,
            price,
            quantity,
            resting.2,
            Liquidity::Resting,
        ),
        filled(
            incoming.0,
            incoming.1,
            price,
            quantity,
            incoming.2,
            Liquidity::Incoming,
        ),
        Out::Trade(Trade {
            price,
            quantity,
            buyer: 10 * buyer,
            seller: 10 * seller,
            aggressor,
        }),
    ]
}

/// The book's orders of one side in the order they would be met.
fn book(v: &Venue, side: Side) -> Vec<(i64, u32, u64, u64)> {
    v.orders(side)
        .into_iter()
        .map(|(price, o)| (price, o.session, o.client_id, o.remaining))
        .collect()
}

/// A session's position and cash.
fn account(v: &Venue, session: u32) -> (i64, i64) {
    let a = v.account(session).expect("a session");
    (a.position, a.cash)
}

#[test]
#[ignore = "the matching is the next commit"]
fn a_limit_buy_into_an_empty_book_rests() {
    let mut v = venue();
    assert_eq!(buy(&mut v, A, 1, 10_000, 5), [rested(A, 1, 5)]);
    assert_eq!(book(&v, Side::Buy), [(10_000, A, 1, 5)]);
    assert_eq!(book(&v, Side::Sell), []);
    assert_eq!(v.last(), None);
}

#[test]
#[ignore = "the matching is the next commit"]
fn a_buy_across_two_levels_fills_in_price_order_and_rests_the_remainder() {
    let mut v = venue();
    // The dearer ask arrives first: price comes before time.
    sell(&mut v, C, 1, 10_020, 4);
    sell(&mut v, B, 1, 10_010, 3);
    let told = buy(&mut v, A, 1, 10_020, 10);
    let mut want = Vec::new();
    want.extend(execution(10_010, 3, (B, 1, 0), (A, 1, 7), Side::Buy));
    want.extend(execution(10_020, 4, (C, 1, 0), (A, 1, 3), Side::Buy));
    want.push(rested(A, 1, 3));
    assert_eq!(told, want);
    assert_eq!(book(&v, Side::Buy), [(10_020, A, 1, 3)]);
    assert_eq!(book(&v, Side::Sell), []);
    // 3 · 10,010 + 4 · 10,020 = 70,110.
    assert_eq!(account(&v, A), (7, -70_110));
    assert_eq!(account(&v, B), (-3, 30_030));
    assert_eq!(account(&v, C), (-4, 40_080));
    assert_eq!(v.last().map(|l| (l.price, l.quantity)), Some((10_020, 4)));
}

#[test]
#[ignore = "the matching is the next commit"]
fn at_one_price_the_earlier_arrival_fills_first() {
    for (first, second) in [(B, C), (C, B)] {
        let mut v = venue();
        sell(&mut v, first, 1, 10_000, 2);
        sell(&mut v, second, 1, 10_000, 2);
        let mut want = Vec::new();
        want.extend(execution(10_000, 2, (first, 1, 0), (A, 1, 1), Side::Buy));
        want.extend(execution(10_000, 1, (second, 1, 1), (A, 1, 0), Side::Buy));
        // Filled completely: the last `filled` says `remaining` 0 and nothing follows.
        assert_eq!(buy(&mut v, A, 1, 10_000, 3), want);
        assert_eq!(book(&v, Side::Sell), [(10_000, second, 1, 1)]);
        assert_eq!(book(&v, Side::Buy), []);
    }
}

#[test]
#[ignore = "the matching is the next commit"]
fn a_sell_mirrors_a_buy() {
    let mut v = venue();
    buy(&mut v, B, 1, 9_990, 5);
    buy(&mut v, C, 1, 10_000, 2);
    buy(&mut v, B, 2, 10_000, 2);
    let told = sell(&mut v, A, 1, 9_995, 6);
    let mut want = Vec::new();
    want.extend(execution(10_000, 2, (C, 1, 0), (A, 1, 4), Side::Sell));
    want.extend(execution(10_000, 2, (B, 2, 0), (A, 1, 2), Side::Sell));
    // The bid at 9,990 is below the limit: what is left rests as an ask.
    want.push(rested(A, 1, 2));
    assert_eq!(told, want);
    assert_eq!(book(&v, Side::Buy), [(9_990, B, 1, 5)]);
    assert_eq!(book(&v, Side::Sell), [(9_995, A, 1, 2)]);
    assert_eq!(account(&v, A), (-4, 40_000));
}

#[test]
#[ignore = "the matching is the next commit"]
fn a_market_order_never_rests() {
    // On an empty book it is cancelled whole.
    let mut v = venue();
    assert_eq!(
        order(&mut v, A, 1, Side::Buy, None, 5),
        [cancelled(A, 1, 5, Cancellation::NoLiquidity)]
    );
    assert_eq!(book(&v, Side::Buy), []);
    // Larger than the book, it fills every level and the rest is cancelled.
    sell(&mut v, B, 1, 10_000, 2);
    sell(&mut v, C, 1, 10_010, 1);
    sell(&mut v, B, 2, 10_005, 2);
    let told = order(&mut v, A, 2, Side::Buy, None, 9);
    let mut want = Vec::new();
    want.extend(execution(10_000, 2, (B, 1, 0), (A, 2, 7), Side::Buy));
    want.extend(execution(10_005, 2, (B, 2, 0), (A, 2, 5), Side::Buy));
    want.extend(execution(10_010, 1, (C, 1, 0), (A, 2, 4), Side::Buy));
    want.push(cancelled(A, 2, 4, Cancellation::NoLiquidity));
    assert_eq!(told, want);
    assert_eq!(book(&v, Side::Buy), []);
    assert_eq!(book(&v, Side::Sell), []);
}

#[test]
#[ignore = "the matching is the next commit"]
fn an_order_stops_at_its_own_sessions_order() {
    let mut v = venue();
    sell(&mut v, A, 1, 10_010, 2);
    sell(&mut v, B, 1, 10_000, 3);
    // Behind A's own ask, another's at the same price: not reached.
    sell(&mut v, C, 1, 10_010, 4);
    let told = buy(&mut v, A, 2, 10_010, 8);
    let mut want = Vec::new();
    want.extend(execution(10_000, 3, (B, 1, 0), (A, 2, 5), Side::Buy));
    want.push(cancelled(A, 2, 5, Cancellation::SelfTrade));
    assert_eq!(told, want);
    assert_eq!(book(&v, Side::Sell), [(10_010, A, 1, 2), (10_010, C, 1, 4)]);
    assert_eq!(book(&v, Side::Buy), []);
    // A market order stops there too, and says the same.
    assert_eq!(
        order(&mut v, A, 3, Side::Buy, None, 1),
        [cancelled(A, 3, 1, Cancellation::SelfTrade)]
    );
}

#[test]
#[ignore = "the matching is the next commit"]
fn a_buy_that_could_pass_the_position_limit_is_rejected_before_any_fill() {
    let mut v = venue();
    sell(&mut v, B, 1, 10_000, 100);
    order(&mut v, A, 1, Side::Buy, None, 100);
    assert_eq!(account(&v, A).0, 100);
    sell(&mut v, C, 1, 10_000, 60);
    // 100 held and 51 more would be 151, over 150.
    assert_eq!(
        buy(&mut v, A, 2, 10_000, 51),
        no(A, 2, Rejection::PositionLimit)
    );
    assert_eq!(account(&v, A).0, 100);
    assert_eq!(book(&v, Side::Sell), [(10_000, C, 1, 60)]);
    // 150 is the limit itself.
    let want = execution(10_000, 50, (C, 1, 10), (A, 3, 0), Side::Buy);
    assert_eq!(buy(&mut v, A, 3, 10_000, 50), want);
    assert_eq!(account(&v, A).0, 150);
}

#[test]
#[ignore = "the matching is the next commit"]
fn resting_orders_count_against_the_position_limit_on_their_side() {
    let mut v = venue();
    assert_eq!(buy(&mut v, A, 1, 9_000, 100), [rested(A, 1, 100)]);
    assert_eq!(
        buy(&mut v, A, 2, 9_000, 51),
        no(A, 2, Rejection::PositionLimit)
    );
    assert_eq!(buy(&mut v, A, 3, 9_000, 50), [rested(A, 3, 50)]);
    // The sells are counted on their own side: the resting buys give no room and take none.
    assert_eq!(sell(&mut v, A, 4, 11_000, 100), [rested(A, 4, 100)]);
    assert_eq!(
        sell(&mut v, A, 5, 11_000, 51),
        no(A, 5, Rejection::PositionLimit)
    );
}

#[test]
#[ignore = "the matching is the next commit"]
fn a_cancel_removes_what_rests_and_no_more() {
    let mut v = venue();
    sell(&mut v, B, 1, 10_000, 5);
    order(&mut v, A, 1, Side::Buy, None, 2);
    // What rests after a fill is what is cancelled.
    assert_eq!(
        cancel(&mut v, B, 1),
        [cancelled(B, 1, 3, Cancellation::Requested)]
    );
    assert_eq!(book(&v, Side::Sell), []);
    let unknown = |s, id| rejected(s, id, Request::Cancel, Rejection::OrderUnknown);
    assert_eq!(cancel(&mut v, B, 1), [unknown(B, 1)]);
    // A filled order is not resting; nor is another session's order this session's.
    sell(&mut v, B, 2, 10_000, 2);
    order(&mut v, A, 2, Side::Buy, None, 2);
    assert_eq!(cancel(&mut v, B, 2), [unknown(B, 2)]);
    sell(&mut v, B, 3, 10_000, 2);
    assert_eq!(cancel(&mut v, C, 3), [unknown(C, 3)]);
    assert_eq!(book(&v, Side::Sell), [(10_000, B, 3, 2)]);
}

#[test]
#[ignore = "the matching is the next commit"]
fn a_client_id_is_never_used_twice() {
    let mut v = venue();
    assert_eq!(
        buy(&mut v, A, 0, 9_000, 1),
        no(A, 0, Rejection::IdNotIncreasing)
    );
    assert_eq!(buy(&mut v, A, 5, 9_000, 1), [rested(A, 5, 1)]);
    for id in [5, 4, 0] {
        assert_eq!(
            buy(&mut v, A, id, 9_000, 1),
            no(A, id, Rejection::IdNotIncreasing)
        );
    }
    // Each session has its own.
    assert_eq!(buy(&mut v, B, 5, 9_000, 1), [rested(B, 5, 1)]);
    // An order rejected for something later used its id.
    v.set_halted(true);
    assert_eq!(buy(&mut v, A, 7, 9_000, 1), no(A, 7, Rejection::Halted));
    v.set_halted(false);
    assert_eq!(
        buy(&mut v, A, 7, 9_000, 1),
        no(A, 7, Rejection::IdNotIncreasing)
    );
    assert_eq!(buy(&mut v, A, 8, 9_000, 1), [rested(A, 8, 1)]);
}

#[test]
#[ignore = "the matching is the next commit"]
fn while_halted_orders_are_rejected_and_cancels_handled() {
    let mut v = venue();
    sell(&mut v, B, 1, 10_000, 5);
    v.set_halted(true);
    assert_eq!(buy(&mut v, A, 1, 10_000, 1), no(A, 1, Rejection::Halted));
    assert_eq!(
        order(&mut v, A, 2, Side::Buy, None, 1),
        no(A, 2, Rejection::Halted)
    );
    assert_eq!(book(&v, Side::Sell), [(10_000, B, 1, 5)]);
    assert_eq!(
        cancel(&mut v, B, 1),
        [cancelled(B, 1, 5, Cancellation::Requested)]
    );
}

/// Rule 4's order: the first check that fails gives the reason.
#[test]
#[ignore = "the matching is the next commit"]
fn the_first_check_that_fails_rejects() {
    let mut v = venue();
    for id in 1..=3 {
        assert_eq!(buy(&mut v, A, id, 9_000, 1), [rested(A, id, 1)]);
    }
    let with = |v: &mut Venue, client_id, instrument, quantity, price| {
        let message = ToVenue::Order {
            instrument,
            client_id,
            side: Side::Buy,
            price: Some(price),
            quantity,
        };
        arrive(v, A, &message.encode())
    };
    let other = INSTRUMENT + 1;
    v.set_halted(true);
    // Everything wrong at once, one thing mended at a time.
    assert_eq!(
        with(&mut v, 3, other, 0, 1),
        no(A, 3, Rejection::IdNotIncreasing)
    );
    assert_eq!(
        with(&mut v, 4, other, 0, 1),
        no(A, 4, Rejection::InstrumentUnknown)
    );
    assert_eq!(
        with(&mut v, 5, INSTRUMENT, 0, 1),
        no(A, 5, Rejection::Halted)
    );
    v.set_halted(false);
    assert_eq!(
        with(&mut v, 6, INSTRUMENT, 0, 1),
        no(A, 6, Rejection::QuantityZero)
    );
    assert_eq!(
        with(&mut v, 7, INSTRUMENT, 101, 1),
        no(A, 7, Rejection::SizeLimit)
    );
    for (id, price) in [(8, MIN - 1), (9, MAX + 1)] {
        assert_eq!(
            with(&mut v, id, INSTRUMENT, 100, price),
            no(A, id, Rejection::PriceRange)
        );
    }
    // Three orders rest already, the session's most.
    assert_eq!(
        with(&mut v, 10, INSTRUMENT, 100, MIN),
        no(A, 10, Rejection::RestingLimit)
    );
    // A market order never rests, so the resting limit is not its concern; with both bounds of
    // the range, a limit order with room would pass.
    assert_eq!(
        order(&mut v, A, 11, Side::Sell, None, 1),
        [cancelled(A, 11, 1, Cancellation::SelfTrade)]
    );
    cancel(&mut v, A, 1);
    assert_eq!(with(&mut v, 12, INSTRUMENT, 100, MIN), [rested(A, 12, 100)]);
    // And a cancel checks the instrument first.
    let message = ToVenue::Cancel {
        instrument: other,
        client_id: 12,
    };
    assert_eq!(
        arrive(&mut v, A, &message.encode()),
        [rejected(
            A,
            12,
            Request::Cancel,
            Rejection::InstrumentUnknown
        )]
    );
}

#[test]
#[ignore = "the matching is the next commit"]
fn a_malformed_message_is_rejected_and_a_readable_order_id_is_used_up() {
    let mut v = venue();
    let broken = |message: ToVenue| {
        let mut bytes = message.encode();
        bytes[0] = 2;
        bytes
    };
    let bad_order = broken(ToVenue::Order {
        instrument: INSTRUMENT,
        client_id: 9,
        side: Side::Buy,
        price: Some(9_000),
        quantity: 1,
    });
    assert_eq!(
        arrive(&mut v, A, &bad_order),
        [rejected(A, 9, Request::Order, Rejection::Malformed)]
    );
    assert_eq!(
        buy(&mut v, A, 9, 9_000, 1),
        no(A, 9, Rejection::IdNotIncreasing)
    );
    // A cancel's id is the order it names, not a new one.
    let bad_cancel = broken(ToVenue::Cancel {
        instrument: INSTRUMENT,
        client_id: 20,
    });
    assert_eq!(
        arrive(&mut v, A, &bad_cancel),
        [rejected(A, 20, Request::Cancel, Rejection::Malformed)]
    );
    assert_eq!(buy(&mut v, A, 10, 9_000, 1), [rested(A, 10, 1)]);
    assert_eq!(
        arrive(&mut v, A, &[1, 99, 0, 0]),
        [rejected(A, 0, Request::Unreadable, Rejection::Malformed)]
    );
    // A lower readable id does not move the last one back.
    let mut low = bad_order.clone();
    low[8] = 3;
    arrive(&mut v, A, &low);
    assert_eq!(
        buy(&mut v, A, 10, 9_000, 1),
        no(A, 10, Rejection::IdNotIncreasing)
    );
}

/// Rule 11: with the resting quantities after the order is counted, neither worst case may pass
/// 2⁶². The cash is set by hand: only a long run of losses could bring a session there.
#[test]
#[ignore = "the matching is the next commit"]
fn an_order_whose_worst_case_passes_the_cash_range_is_rejected() {
    const EDGE: i64 = 1 << 62;
    let mut v = venue();
    // Five bought at the highest price would bring the cash to exactly −2⁶².
    v.account_mut(A).cash = -EDGE + 5 * MAX;
    assert_eq!(buy(&mut v, A, 1, 9_000, 5), [rested(A, 1, 5)]);
    // The resting five are counted: one lot more passes.
    assert_eq!(buy(&mut v, A, 2, 9_000, 1), no(A, 2, Rejection::CashRange));
    assert_eq!(
        order(&mut v, A, 3, Side::Buy, None, 1),
        no(A, 3, Rejection::CashRange)
    );
    // The same cash leaves the other side its room.
    assert_eq!(sell(&mut v, A, 4, 10_000, 1), [rested(A, 4, 1)]);
    // Three sold at the highest price would bring the cash to exactly 2⁶².
    v.account_mut(B).cash = EDGE - 3 * MAX;
    assert_eq!(sell(&mut v, B, 1, 10_500, 3), [rested(B, 1, 3)]);
    assert_eq!(
        sell(&mut v, B, 2, 10_500, 1),
        no(B, 2, Rejection::CashRange)
    );
}

#[test]
#[ignore = "the matching is the next commit"]
fn a_faulted_owners_orders_are_cancelled_when_met_and_never_filled() {
    let mut v = venue();
    sell(&mut v, B, 1, 10_000, 2);
    sell(&mut v, C, 1, 10_000, 2);
    sell(&mut v, B, 2, 10_010, 1);
    v.set_faulted(B);
    let told = buy(&mut v, A, 1, 10_000, 2);
    let mut want = vec![cancelled(B, 1, 2, Cancellation::Faulted)];
    want.extend(execution(10_000, 2, (C, 1, 0), (A, 1, 0), Side::Buy));
    assert_eq!(told, want);
    // What it did not meet stays until the venue's notice cancels it.
    assert_eq!(book(&v, Side::Sell), [(10_010, B, 2, 1)]);
    assert_eq!(account(&v, B), (0, 0));
}
