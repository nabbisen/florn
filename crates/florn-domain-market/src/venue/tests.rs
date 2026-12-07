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

impl Venue {
    /// A session's account, for a test to set up what only a long run could reach.
    fn account_mut(&mut self, session: u32) -> &mut Account {
        self.accounts.get_mut(&session).expect("a session")
    }
}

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
fn a_limit_buy_into_an_empty_book_rests() {
    let mut v = venue();
    assert_eq!(buy(&mut v, A, 1, 10_000, 5), [rested(A, 1, 5)]);
    assert_eq!(book(&v, Side::Buy), [(10_000, A, 1, 5)]);
    assert_eq!(book(&v, Side::Sell), []);
    assert_eq!(v.last(), None);
}

#[test]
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
fn resting_orders_count_against_the_position_limit_on_their_side() {
    let mut v = venue();
    assert_eq!(buy(&mut v, A, 1, 9_000, 100), [rested(A, 1, 100)]);
    assert_eq!(
        buy(&mut v, A, 2, 9_000, 51),
        no(A, 2, Rejection::PositionLimit)
    );
    assert_eq!(buy(&mut v, A, 3, 9_000, 50), [rested(A, 3, 50)]);
    // The sells are counted on their own side: the resting buys give no room and take none.
    // One order leaves first, for rule 4 counts the resting orders before the position.
    cancel(&mut v, A, 3);
    assert_eq!(sell(&mut v, A, 4, 11_000, 100), [rested(A, 4, 100)]);
    assert_eq!(
        sell(&mut v, A, 5, 11_000, 51),
        no(A, 5, Rejection::PositionLimit)
    );
}

#[test]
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

/// Rule 4: what arrives from a session already marked faulted is decoded and goes no further.
/// An order is cancelled with no check, so one that would be refused is cancelled too; a cancel
/// and a malformed message draw nothing. Position, cash and the book stay.
#[test]
fn what_arrives_from_a_faulted_session_goes_no_further() {
    let mut v = venue();
    sell(&mut v, C, 1, 10_000, 5);
    sell(&mut v, A, 1, 10_020, 1);
    buy(&mut v, A, 2, 10_000, 2);
    v.set_faulted(A);
    v.set_halted(true);
    let before = (book(&v, Side::Buy), book(&v, Side::Sell), account(&v, A));
    // It would meet C's ask; and one whose id is used, and one of no quantity.
    assert_eq!(
        buy(&mut v, A, 3, 10_000, 1),
        [cancelled(A, 3, 1, Cancellation::Faulted)]
    );
    assert_eq!(
        buy(&mut v, A, 1, 20_000, 0),
        [cancelled(A, 1, 0, Cancellation::Faulted)]
    );
    assert!(cancel(&mut v, A, 1).is_empty());
    assert!(arrive(&mut v, A, &[9; 40]).is_empty());
    assert_eq!(
        (book(&v, Side::Buy), book(&v, Side::Sell), account(&v, A)),
        before
    );
    // The notice then cancels what it still has resting, and nobody else's.
    assert_eq!(
        v.cancel_faulted(A),
        [cancelled(A, 1, 1, Cancellation::Faulted)]
    );
    assert!(v.cancel_faulted(A).is_empty());
    assert!(v.cancel_faulted(C).is_empty());
    assert_eq!(book(&v, Side::Sell), [(10_000, C, 1, 3)]);
}

/// Rule 4's six values and flags, and the levels an inspection shows.
#[test]
fn the_market_data_is_the_best_of_each_side_with_all_that_rests_there() {
    let mut v = venue();
    assert_eq!(v.data(), Data::default());
    sell(&mut v, B, 1, 10_010, 2);
    sell(&mut v, C, 1, 10_010, 3);
    sell(&mut v, B, 2, 10_020, 4);
    buy(&mut v, A, 1, 9_990, 1);
    buy(&mut v, A, 2, 10_010, 1);
    v.set_halted(true);
    let level = |price, quantity| Some(Level { price, quantity });
    let data = Data {
        bid: level(9_990, 1),
        ask: level(10_010, 4),
        last: level(10_010, 1),
        halted: true,
    };
    assert_eq!(v.data(), data);
    let depth = |price, quantity, orders| Depth {
        price,
        quantity,
        orders,
    };
    assert_eq!(
        v.depth(Side::Sell),
        [depth(10_010, 4, 2), depth(10_020, 4, 1)]
    );
    assert_eq!(v.depth(Side::Buy), [depth(9_990, 1, 1)]);
}

/// Fault injection (RFC 015 rule 19): each checked step, made to fail, is the Host's defect named.
#[test]
fn a_failed_checked_step_is_market_arithmetic_naming_the_operation() {
    for operation in ["execution-value", "position", "cash"] {
        let mut v = venue();
        sell(&mut v, B, 1, 10_000, 2);
        v.fail = Some(operation);
        let message = ToVenue::Order {
            instrument: INSTRUMENT,
            client_id: 1,
            side: Side::Buy,
            price: Some(10_000),
            quantity: 2,
        };
        let failed = v.arrival(A, &message.encode()).expect_err(operation);
        assert_eq!(failed.operation, operation);
        let n = failed.notification();
        assert_eq!(n.code, "market.arithmetic");
        n.check().expect("as catalogued");
        assert_eq!(
            n.params,
            [(
                "operation".to_string(),
                florn_control::Value::Text(operation.into())
            )]
        );
        // Nothing of the failed execution was taken.
        assert_eq!(account(&v, A), (0, 0));
        assert_eq!(book(&v, Side::Sell), [(10_000, B, 1, 2)]);
    }
}

/// A small deterministic generator (SplitMix64), so that a failure names its seed.
struct Draws(u64);

impl Draws {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    /// A value of `1..=most`, as often at an end of the range as inside it.
    fn lots(&mut self, most: u64) -> u64 {
        match self.below(4) {
            0 => most,
            1 => 1,
            _ => 1 + self.below(most),
        }
    }
}

/// What holds after every arrival, whatever came before it.
fn holds(v: &Venue, sessions: &[u32], max_price: i64, cash_at_start: i128) {
    const EDGE: i128 = 1 << 62;
    let (bids, asks) = (v.orders(Side::Buy), v.orders(Side::Sell));
    if let (Some(bid), Some(ask)) = (bids.first(), asks.first()) {
        // The book is crossed only by orders that rule 8 would not let trade: a session's own
        // never rest across each other, and a faulted owner's are gone when met.
        assert!(bid.0 < ask.0, "crossed: {} and {}", bid.0, ask.0);
    }
    let (mut lots, mut money) = (0i128, 0i128);
    for session in sessions {
        let a = v.account(*session).expect("a session");
        let on = |orders: &[(i64, Resting)]| {
            orders
                .iter()
                .filter(|(_, o)| o.session == *session)
                .map(|(_, o)| o.remaining)
                .sum::<u64>()
        };
        let (buying, selling) = (a.resting(Side::Buy), a.resting(Side::Sell));
        assert_eq!((buying, selling), (on(&bids), on(&asks)), "the resting");
        let (position, cash) = (i128::from(a.position), i128::from(a.cash));
        let most = i128::from(a.limits.max_position);
        // Rule 7: no fill breaks the limit.
        assert!(position + i128::from(buying) <= most);
        assert!(position - i128::from(selling) >= -most);
        // Rule 11: the two worst cases stay inside the range, so the cash does.
        let max = i128::from(max_price);
        assert!(cash - max * i128::from(buying) >= -EDGE);
        assert!(cash + max * i128::from(selling) <= EDGE);
        lots += position;
        money += cash;
    }
    assert_eq!(lots, 0, "every lot bought was sold");
    assert_eq!(money, cash_at_start, "money only moves");
}

/// RFC 016 section 10, money bounds: random orders within the declared bounds never fail a
/// checked operation. The bounds are the largest validation allows, and half the runs start
/// with the sessions' cash a few fills from ±2⁶², where `cash-range` has to answer.
#[test]
fn random_orders_within_the_declared_bounds_never_fail_a_checked_step() {
    const MAX_PRICE: i64 = (1 << 24) - 1;
    const SESSIONS: [u32; 4] = [1, 2, 3, 4];
    let (mut fills, mut out_of_range, mut over_limit, mut itself) = (0u32, 0u32, 0u32, 0u32);
    for seed in 0..400u64 {
        let mut draws = Draws(seed);
        // Small bounds on some runs, so that the limits are met often.
        let max_order = if seed % 4 < 2 { u32::MAX } else { 1_000 };
        let max_position = if seed % 8 < 4 { u32::MAX } else { 2_500 };
        let limits = SessionLimits {
            latency: 1,
            max_order,
            max_position,
            max_resting: 8,
            max_in_flight: 16,
        };
        let mut v = Venue::new(
            INSTRUMENT,
            1,
            MAX_PRICE,
            SESSIONS.map(|s| (s, 100 + s, limits)),
        );
        // A third of the runs have two flows: the book is never crossed, and the lots and the
        // money still sum to what they were, with a flow trading with itself (rule 8).
        if seed % 3 == 0 {
            v.set_flow(1);
            v.set_flow(2);
        }
        let mut cash_at_start = 0i128;
        if seed % 2 == 1 {
            for (i, s) in SESSIONS.iter().enumerate() {
                // Within a few of the run's largest fills of the edge.
                let off = draws.below(3 * (u64::from(max_order) << 24)) as i64;
                let cash = if i % 2 == 0 {
                    -(1 << 62) + off
                } else {
                    (1 << 62) - off
                };
                v.account_mut(*s).cash = cash;
                cash_at_start += i128::from(cash);
            }
        }
        let mut ids = [0u64; 4];
        for step in 0..300 {
            let who = draws.below(4) as usize;
            let session = SESSIONS[who];
            let message = if draws.below(5) == 0 {
                ToVenue::Cancel {
                    instrument: INSTRUMENT,
                    client_id: draws.below(ids[who] + 2),
                }
            } else {
                ids[who] += 1;
                let price = match draws.below(8) {
                    0 => None,
                    1 => Some(1),
                    2 => Some(MAX_PRICE),
                    // Near each other, so that orders cross.
                    _ => Some(MAX_PRICE - 20 + draws.below(21) as i64),
                };
                ToVenue::Order {
                    instrument: INSTRUMENT,
                    client_id: ids[who],
                    side: if draws.below(2) == 0 {
                        Side::Buy
                    } else {
                        Side::Sell
                    },
                    price,
                    quantity: draws.lots(u64::from(max_order)),
                }
            };
            if draws.below(97) == 0 {
                v.set_halted(!v.halted());
            }
            if step == 250 && seed % 5 == 0 {
                v.set_faulted(SESSIONS[draws.below(4) as usize]);
            }
            let told = v
                .arrival(session, &message.encode())
                .unwrap_or_else(|e| panic!("seed {seed}, step {step}: {e:?}"));
            for out in &told {
                match out {
                    Out::Trade(t) => {
                        fills += 1;
                        itself += u32::from(t.buyer == t.seller);
                    }
                    Out::Send {
                        message: FromVenue::Rejected { reason, .. },
                        ..
                    } => match reason {
                        Rejection::CashRange => out_of_range += 1,
                        Rejection::PositionLimit => over_limit += 1,
                        _ => {}
                    },
                    Out::Send { .. } => {}
                }
            }
            holds(&v, &SESSIONS, MAX_PRICE, cash_at_start);
        }
    }
    // The runs reach what they are for.
    assert!(
        fills > 10_000 && out_of_range > 1_000 && over_limit > 1_000 && itself > 100,
        "{fills} fills, {out_of_range} cash-range, {over_limit} position-limit, {itself} by a flow with itself"
    );
}

// PR-70a: a flow trades with itself (RFC 016 rule 8 as amended on the owner's decision of
// 2026-12-08). Decision D3 stays for an agent: its order that meets its own resting order is
// cancelled `self-trade`. A flow is the model of many owners: its orders trade with one another
// as with anyone's, at the resting price, and the execution is told to the flow twice, once for
// each of its orders, resting order first. It moves the flow's cash and position by zero. These
// cases were worked by hand before the venue's condition changed.

/// The venue of the three sessions, with the sessions in `flows` a flow's.
fn venue_with_flows(flows: &[u32]) -> Venue {
    let mut v = venue();
    for session in flows {
        v.set_flow(*session);
    }
    v
}

/// Case F1. A rests an ask of 2 at 10,010 and then buys one lot at the market: it meets its own
/// ask. One execution of 1 lot at the resting price; the resting order keeps 1; the market order
/// is filled to nothing, so nothing is cancelled. Cash and position of A stay 0, the last trade
/// is 1 lot at 10,010, and the book keeps one lot of A's ask.
#[test]
fn a_flows_market_order_meets_its_own_resting_order() {
    let mut v = venue_with_flows(&[A]);
    assert_eq!(sell(&mut v, A, 1, 10_010, 2), [rested(A, 1, 2)]);
    let told = order(&mut v, A, 2, Side::Buy, None, 1);
    // The resting order's message (1 left), the incoming's (0 left), then the report naming the
    // flow as the buyer and the seller.
    let want = execution(10_010, 1, (A, 1, 1), (A, 2, 0), Side::Buy);
    assert_eq!(told, want);
    assert_eq!(account(&v, A), (0, 0));
    assert_eq!(book(&v, Side::Sell), [(10_010, A, 1, 1)]);
    assert_eq!(
        v.last(),
        Some(Level {
            price: 10_010,
            quantity: 1
        })
    );
    // The agent's version of it, B on the same book with its ask at the better price, is
    // prevented as it was: B's market order stops at its own ask, before the flow's.
    sell(&mut v, B, 1, 10_005, 2);
    assert_eq!(
        order(&mut v, B, 2, Side::Buy, None, 5),
        [cancelled(B, 2, 5, Cancellation::SelfTrade)]
    );
}

/// Case F2. B (an agent) rests an ask of 2 at 10,000, A (a flow) one of 2 at 10,010; A buys 3 at
/// the market. First the better price, B's, for 2 lots; then A's own ask, for 1 lot. A's cash and
/// position are those of the first execution alone: +2 lots for 20,000; the self-execution adds
/// nothing.
#[test]
fn a_flows_market_order_behind_an_agents_better_order() {
    let mut v = venue_with_flows(&[A]);
    sell(&mut v, B, 1, 10_000, 2);
    sell(&mut v, A, 1, 10_010, 2);
    let told = order(&mut v, A, 2, Side::Buy, None, 3);
    let mut want = Vec::new();
    want.extend(execution(10_000, 2, (B, 1, 0), (A, 2, 1), Side::Buy));
    want.extend(execution(10_010, 1, (A, 1, 1), (A, 2, 0), Side::Buy));
    assert_eq!(told, want);
    assert_eq!(account(&v, A), (2, -20_000));
    assert_eq!(account(&v, B), (-2, 20_000));
    assert_eq!(book(&v, Side::Sell), [(10_010, A, 1, 1)]);
}

/// Case F3. A rests a bid of 3 at 10,000 and sends a limit sell of 2 at 9,990: the sell crosses
/// the bid and trades at the resting price, 10,000. Told twice, the bid keeping 1.
#[test]
fn a_flows_limit_order_crosses_its_own() {
    let mut v = venue_with_flows(&[A]);
    assert_eq!(buy(&mut v, A, 1, 10_000, 3), [rested(A, 1, 3)]);
    let told = sell(&mut v, A, 2, 9_990, 2);
    let want = execution(10_000, 2, (A, 1, 1), (A, 2, 0), Side::Sell);
    assert_eq!(told, want);
    assert_eq!(account(&v, A), (0, 0));
    assert_eq!(book(&v, Side::Buy), [(10_000, A, 1, 1)]);
    assert_eq!(book(&v, Side::Sell), []);
    // A remainder rests as it does for anyone: a sell of 3 at 9,990 takes the 1 left and rests 2.
    let told = sell(&mut v, A, 3, 9_990, 3);
    let mut want = Vec::new();
    want.extend(execution(10_000, 1, (A, 1, 0), (A, 3, 2), Side::Sell));
    want.push(rested(A, 3, 2));
    assert_eq!(told, want);
    assert_eq!(book(&v, Side::Sell), [(9_990, A, 3, 2)]);
}

/// Case F4. Two flows, A and B, and an agent C, on one book. A's ask of 1 at 10,000 (first),
/// B's of 1 at 10,000 (second), B's of 2 at 10,010. B buys 4 at the market: A's ask first (price
/// and time), then its own two (the same price, then the next level); the self-executions leave
/// B's account as the one with A made it.
#[test]
fn two_flows_trade_with_each_other_and_each_with_itself() {
    let mut v = venue_with_flows(&[A, B]);
    sell(&mut v, A, 1, 10_000, 1);
    sell(&mut v, B, 1, 10_000, 1);
    sell(&mut v, B, 2, 10_010, 2);
    let told = order(&mut v, B, 3, Side::Buy, None, 4);
    let mut want = Vec::new();
    want.extend(execution(10_000, 1, (A, 1, 0), (B, 3, 3), Side::Buy));
    want.extend(execution(10_000, 1, (B, 1, 0), (B, 3, 2), Side::Buy));
    want.extend(execution(10_010, 2, (B, 2, 0), (B, 3, 0), Side::Buy));
    assert_eq!(told, want);
    assert_eq!(account(&v, A), (-1, 10_000));
    assert_eq!(account(&v, B), (1, -10_000));
    assert_eq!(book(&v, Side::Sell), []);
}

/// Case F5. An agent's self-trade beside a flow is prevented as before: C's ask of 2 at 10,010
/// is behind a flow A's ask of 1 at 10,000; C buys 3 at 10,010: it trades with A, then meets its
/// own ask and the remainder of 2 is cancelled `self-trade`, C's ask staying where it is. A flow
/// resting on the book changes nothing for an agent.
#[test]
fn an_agents_self_trade_beside_a_flow_is_still_prevented() {
    let mut v = venue_with_flows(&[A]);
    sell(&mut v, A, 1, 10_000, 1);
    sell(&mut v, C, 1, 10_010, 2);
    let told = buy(&mut v, C, 2, 10_010, 3);
    let mut want = Vec::new();
    want.extend(execution(10_000, 1, (A, 1, 0), (C, 2, 2), Side::Buy));
    want.push(cancelled(C, 2, 2, Cancellation::SelfTrade));
    assert_eq!(told, want);
    assert_eq!(account(&v, C), (1, -10_000));
    assert_eq!(book(&v, Side::Sell), [(10_010, C, 1, 2)]);
    // And C's market order into its own ask, with the flow's ask gone, says the same.
    assert_eq!(
        order(&mut v, C, 3, Side::Buy, None, 1),
        [cancelled(C, 3, 1, Cancellation::SelfTrade)]
    );
}

/// Case F6. No order is ever cancelled `self-trade` for a flow, whatever the book holds: every
/// order of a flow that meets its own is filled or rests behind price and time as anyone's.
#[test]
fn no_self_trade_is_ever_addressed_to_a_flow() {
    let mut v = venue_with_flows(&[A]);
    let mut told = Vec::new();
    told.extend(sell(&mut v, A, 1, 10_000, 3));
    told.extend(buy(&mut v, A, 2, 10_000, 3));
    told.extend(buy(&mut v, A, 3, 9_990, 1));
    told.extend(order(&mut v, A, 4, Side::Sell, None, 1));
    told.extend(order(&mut v, A, 5, Side::Buy, None, 2));
    assert!(
        told.iter().all(|o| !matches!(
            o,
            Out::Send {
                message: FromVenue::Cancelled {
                    reason: Cancellation::SelfTrade,
                    ..
                },
                ..
            }
        )),
        "{told:?}"
    );
    assert_eq!(account(&v, A), (0, 0));
}
