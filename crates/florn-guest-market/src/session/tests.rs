//! The session's cases (RFC 015 rule 13; checklist B-69), hand-worked before the code. The
//! session below has the instrument 7, prices 1 to 1,000, orders of at most 10 lots, a position
//! of at most 20 lots either way, at most 3 orders resting and at most 4 messages in flight.

use super::*;
use crate::{
    Cancellation, Cancelled, Filled, Level, Liquidity, MarketData, Rejected, Request, Rested,
    Status, Throttled,
};

const INSTRUMENT: u32 = 7;

fn info() -> InstrumentInfo {
    InstrumentInfo {
        instrument: INSTRUMENT,
        min_price: 1,
        max_price: 1_000,
        max_order: 10,
        max_position: 20,
        max_resting: 3,
        max_in_flight: 4,
        status: Status::Open,
    }
}

/// A session the venue has told its limits.
fn told() -> Session {
    let mut s = Session::new(0);
    s.observe(&VenueMessage::Instrument(info()));
    s
}

fn order(id: u64, side: Side, kind: OrderKind, quantity: u64) -> Outgoing {
    Outgoing::Order(Order {
        instrument: INSTRUMENT,
        client_id: id,
        side,
        kind,
        quantity,
    })
}

fn cancel(id: u64) -> Outgoing {
    Outgoing::Cancel(Cancel {
        instrument: INSTRUMENT,
        client_id: id,
    })
}

fn rested(client_id: u64, quantity: u64) -> VenueMessage {
    VenueMessage::Rested(Rested {
        instrument: INSTRUMENT,
        client_id,
        quantity,
    })
}

fn filled(
    client_id: u64,
    price: i64,
    quantity: u64,
    remaining: u64,
    liquidity: Liquidity,
) -> VenueMessage {
    VenueMessage::Filled(Filled {
        instrument: INSTRUMENT,
        client_id,
        price,
        quantity,
        remaining,
        liquidity,
    })
}

fn cancelled(client_id: u64, quantity: u64, reason: Cancellation) -> VenueMessage {
    VenueMessage::Cancelled(Cancelled {
        instrument: INSTRUMENT,
        client_id,
        quantity,
        reason,
    })
}

fn rejected(client_id: u64, request: Request, reason: Rejection) -> VenueMessage {
    VenueMessage::Rejected(Rejected {
        instrument: INSTRUMENT,
        client_id,
        request,
        reason,
    })
}

fn throttled(dropped: u64, first: u64, last: u64, total: u64) -> VenueMessage {
    VenueMessage::Throttled(Throttled {
        instrument: INSTRUMENT,
        dropped,
        first,
        last,
        total,
    })
}

fn data(halted: bool) -> VenueMessage {
    VenueMessage::MarketData(MarketData {
        instrument: INSTRUMENT,
        bid: Some(Level {
            price: 99,
            quantity: 5,
        }),
        ask: Some(Level {
            price: 101,
            quantity: 5,
        }),
        last: None,
        halted,
    })
}

/// A session in which the limit orders `ids` (from 1) have been sent, one lot each at 100, and
/// the venue has said they rest.
fn resting(sides: &[Side]) -> Session {
    let mut s = told();
    for (i, side) in sides.iter().enumerate() {
        let id = s.send_book(*side, OrderKind::Limit(100), 1);
        assert_eq!(id, i as u64 + 1);
        s.observe(&rested(id, 1));
    }
    s
}

impl Session {
    /// A test's order: booked without the check, as a limit or market order.
    fn send_book(&mut self, side: Side, kind: OrderKind, quantity: u64) -> u64 {
        self.order_unchecked(side, kind, quantity).client_id
    }
}

#[test]
fn before_the_instrument_nothing_can_be_checked() {
    let s = Session::new(3);
    assert_eq!(s.port(), 3);
    assert!(s.info().is_none() && s.data().is_none() && !s.halted());
    let o = order(1, Side::Buy, OrderKind::Market, 1);
    assert_eq!(s.would_send(&o), Err(WouldRefuse::NotTold));
    assert_eq!(WouldRefuse::NotTold.name(), "not-told");
    assert_eq!(s.would_send(&cancel(1)), Err(WouldRefuse::NotTold));
    assert_eq!((s.next_client_id(), s.in_flight(), s.position()), (1, 0, 0));
    assert_eq!(s.worst_position(), (0, 0));
}

/// Each limit of the instrument gives the reason the venue gives, by the enumeration's name.
#[test]
fn each_limit_gives_the_reason_the_venue_would_give() {
    let s = told();
    let buy = |id, kind, q| order(id, Side::Buy, kind, q);
    let reason = |r| Err(WouldRefuse::Rejection(r));
    // Within every limit.
    assert_eq!(s.would_send(&buy(1, OrderKind::Limit(100), 10)), Ok(()));
    assert_eq!(s.would_send(&buy(1, OrderKind::Limit(1), 1)), Ok(()));
    assert_eq!(s.would_send(&buy(1, OrderKind::Limit(1_000), 1)), Ok(()));
    assert_eq!(s.would_send(&buy(1, OrderKind::Market, 10)), Ok(()));
    // A client-id may skip, never go back.
    assert_eq!(s.would_send(&buy(5, OrderKind::Market, 1)), Ok(()));
    assert_eq!(
        s.would_send(&buy(0, OrderKind::Market, 1)),
        reason(Rejection::IdNotIncreasing)
    );
    // The quantity, then the price.
    assert_eq!(
        s.would_send(&buy(1, OrderKind::Limit(100), 0)),
        reason(Rejection::QuantityZero)
    );
    assert_eq!(
        s.would_send(&buy(1, OrderKind::Limit(100), 11)),
        reason(Rejection::SizeLimit)
    );
    assert_eq!(
        s.would_send(&buy(1, OrderKind::Limit(0), 1)),
        reason(Rejection::PriceRange)
    );
    assert_eq!(
        s.would_send(&buy(1, OrderKind::Limit(1_001), 1)),
        reason(Rejection::PriceRange)
    );
    assert_eq!(
        s.would_send(&buy(1, OrderKind::Limit(0), 0)),
        reason(Rejection::QuantityZero),
        "the quantity is checked before the price"
    );
    // Another instrument.
    let mut other = Order {
        instrument: 8,
        client_id: 1,
        side: Side::Buy,
        kind: OrderKind::Market,
        quantity: 1,
    };
    assert_eq!(
        s.would_send(&Outgoing::Order(other)),
        reason(Rejection::InstrumentUnknown)
    );
    other.instrument = INSTRUMENT;
    assert_eq!(s.would_send(&Outgoing::Order(other)), Ok(()));
    // Names are the enumeration's.
    assert_eq!(
        reason(Rejection::SizeLimit).unwrap_err().name(),
        "size-limit"
    );
}

#[test]
fn a_halt_refuses_orders_and_not_cancels() {
    let mut s = resting(&[Side::Buy]);
    s.observe(&data(true));
    assert!(s.halted());
    assert_eq!(
        s.would_send(&order(2, Side::Buy, OrderKind::Market, 1)),
        Err(WouldRefuse::Rejection(Rejection::Halted))
    );
    // The venue handles a cancel while trading is halted (RFC 016 rule 4).
    assert_eq!(s.would_send(&cancel(1)), Ok(()));
    // The flag follows the last data.
    s.observe(&data(false));
    assert!(!s.halted());
    assert_eq!(
        s.would_send(&order(2, Side::Buy, OrderKind::Market, 1)),
        Ok(())
    );
    // An instrument that says halted starts halted.
    let mut halted = Session::new(0);
    halted.observe(&VenueMessage::Instrument(InstrumentInfo {
        status: Status::Halted,
        ..info()
    }));
    assert!(halted.halted());
}

/// The order of the venue's checks (RFC 016 rule 4): the throttle first, since a message not sent
/// is not seen; then the instrument, trading, the quantity, the price, the resting count and the
/// position.
#[test]
fn the_checks_come_in_the_venues_order() {
    let mut s = told();
    s.observe(&data(true));
    let bad = order(1, Side::Buy, OrderKind::Limit(0), 0);
    assert_eq!(
        s.would_send(&bad),
        Err(WouldRefuse::Rejection(Rejection::Halted))
    );
    // Four messages on their way: nothing else is looked at.
    for _ in 0..4 {
        s.send_book(Side::Buy, OrderKind::Market, 1);
    }
    assert_eq!(s.in_flight(), 4);
    assert_eq!(s.would_send(&bad), Err(WouldRefuse::InFlight));
    assert_eq!(s.would_send(&cancel(1)), Err(WouldRefuse::InFlight));
    assert_eq!(WouldRefuse::InFlight.name(), "in-flight");
}

/// Three limit orders rest: a fourth limit order is refused, a market order is not (it never
/// rests). Orders on their way count as resting.
#[test]
fn orders_on_the_way_count_against_the_resting_limit() {
    let sell = |id, kind| order(id, Side::Sell, kind, 1);
    let s = resting(&[Side::Buy, Side::Buy, Side::Buy]);
    assert_eq!(s.resting().len(), 3);
    assert_eq!(
        s.would_send(&sell(4, OrderKind::Limit(100))),
        Err(WouldRefuse::Rejection(Rejection::RestingLimit))
    );
    assert_eq!(s.would_send(&sell(4, OrderKind::Market)), Ok(()));
    // Two rest, one on its way.
    let mut t = resting(&[Side::Buy, Side::Buy]);
    assert_eq!(t.would_send(&sell(3, OrderKind::Limit(100))), Ok(()));
    t.send_book(Side::Buy, OrderKind::Limit(100), 1);
    assert_eq!(
        t.would_send(&sell(4, OrderKind::Limit(100))),
        Err(WouldRefuse::Rejection(Rejection::RestingLimit))
    );
    // A market order in flight is not resting.
    let mut u = resting(&[Side::Buy, Side::Buy]);
    u.send_book(Side::Buy, OrderKind::Market, 1);
    assert_eq!(u.would_send(&sell(4, OrderKind::Limit(100))), Ok(()));
}

/// The position limit counts what rests and what is on its way as if it filled (RFC 016 rule 7).
#[test]
fn the_position_limit_counts_what_could_fill() {
    let mut s = told();
    let buy = |id, q| order(id, Side::Buy, OrderKind::Market, q);
    let sell = |id, q| order(id, Side::Sell, OrderKind::Market, q);
    let refused = Err(WouldRefuse::Rejection(Rejection::PositionLimit));
    // A buy of 10 rests (a limit order), another of 10 is on its way.
    let a = s.send_book(Side::Buy, OrderKind::Limit(100), 10);
    s.observe(&rested(a, 10));
    s.send_book(Side::Buy, OrderKind::Limit(99), 10);
    assert_eq!(s.worst_position(), (0, 20));
    assert_eq!(s.would_send(&buy(3, 1)), refused);
    assert_eq!(s.would_send(&sell(3, 1)), Ok(()));
    // The sell side is the mirror: 20 sold would be the limit.
    let mut t = told();
    t.send_book(Side::Sell, OrderKind::Limit(100), 10);
    t.send_book(Side::Sell, OrderKind::Limit(101), 10);
    assert_eq!(t.worst_position(), (-20, 0));
    assert_eq!(t.would_send(&sell(3, 1)), refused);
    assert_eq!(t.would_send(&buy(3, 1)), Ok(()));
    // A position of 15 leaves room for 5 more lots on that side and 35 on the other, and the
    // order size is another limit (10).
    let mut p = told();
    let id = p.send_book(Side::Buy, OrderKind::Market, 10);
    p.observe(&filled(id, 100, 10, 0, Liquidity::Incoming));
    let id = p.send_book(Side::Buy, OrderKind::Market, 5);
    p.observe(&filled(id, 100, 5, 0, Liquidity::Incoming));
    assert_eq!(p.position(), 15);
    assert_eq!(p.would_send(&buy(3, 5)), Ok(()));
    assert_eq!(p.would_send(&buy(3, 6)), refused);
    assert_eq!(p.would_send(&sell(3, 10)), Ok(()));
}

#[test]
fn a_cancel_is_for_an_order_that_rests() {
    let mut s = resting(&[Side::Buy]);
    let unknown = Err(WouldRefuse::Rejection(Rejection::OrderUnknown));
    assert_eq!(s.would_send(&cancel(1)), Ok(()));
    assert_eq!(s.would_send(&cancel(2)), unknown, "no such order");
    // An order on its way is not known to rest yet.
    let id = s.send_book(Side::Buy, OrderKind::Limit(100), 1);
    assert_eq!(id, 2);
    assert_eq!(s.would_send(&cancel(2)), unknown);
    // Once a cancel is sent, a second is refused.
    s.cancel(1).expect("the cancel is booked");
    assert_eq!(s.would_send(&cancel(1)), unknown);
    assert!(s.resting()[0].cancelling);
    // Another instrument.
    let c = Outgoing::Cancel(Cancel {
        instrument: 9,
        client_id: 1,
    });
    assert_eq!(
        s.would_send(&c),
        Err(WouldRefuse::Rejection(Rejection::InstrumentUnknown))
    );
}

/// A limit order for 10 at 100: sent, rested, filled in two parts. The reports are the venue's
/// (RFC 016 rule 4): `rested`, then `filled` to the resting order's owner.
#[test]
fn a_resting_order_is_followed_through_its_fills() {
    let mut s = told();
    let id = s.send_order_book(Side::Buy, 100, 10);
    assert_eq!((id, s.in_flight(), s.worst_position()), (1, 1, (0, 10)));
    s.observe(&rested(1, 10));
    assert_eq!(s.in_flight(), 0);
    assert_eq!(
        s.resting(),
        &[Resting {
            client_id: 1,
            side: Side::Buy,
            price: 100,
            quantity: 10,
            cancelling: false
        }]
    );
    // Four lots trade: the position moves and what rests shrinks; the worst case does not change.
    s.observe(&filled(1, 100, 4, 6, Liquidity::Resting));
    assert_eq!((s.position(), s.resting()[0].quantity), (4, 6));
    assert_eq!(s.worst_position(), (4, 10));
    // The rest trades: nothing rests, the position is 10.
    s.observe(&filled(1, 100, 6, 0, Liquidity::Resting));
    assert!(s.resting().is_empty());
    assert_eq!((s.position(), s.worst_position()), (10, (10, 10)));
}

impl Session {
    fn send_order_book(&mut self, side: Side, price: i64, quantity: u64) -> u64 {
        self.send_book(side, OrderKind::Limit(price), quantity)
    }
}

/// An incoming limit order for 5 at 100 meets 3 lots: `filled` as the incoming order (remaining
/// 2), then `rested` for what is left. A sell of 3 lots then trades 2 of them away.
#[test]
fn an_incoming_order_that_trades_and_rests() {
    let mut s = told();
    s.send_order_book(Side::Buy, 100, 5);
    s.observe(&filled(1, 100, 3, 2, Liquidity::Incoming));
    assert_eq!((s.position(), s.in_flight()), (3, 0));
    assert_eq!(s.resting()[0].quantity, 2);
    s.observe(&rested(1, 2));
    assert_eq!(s.resting().len(), 1);
    assert_eq!(s.resting()[0].quantity, 2);
    // A sell: the position goes down.
    let id = s.send_book(Side::Sell, OrderKind::Market, 4);
    s.observe(&filled(id, 100, 4, 0, Liquidity::Incoming));
    assert_eq!(s.position(), -1);
}

/// A market order never rests: on an empty book it is cancelled whole, with no fill before.
#[test]
fn a_market_order_with_no_liquidity_leaves_nothing() {
    let mut s = told();
    let id = s.send_book(Side::Sell, OrderKind::Market, 4);
    assert_eq!(s.in_flight(), 1);
    s.observe(&cancelled(id, 4, Cancellation::NoLiquidity));
    assert_eq!((s.in_flight(), s.position()), (0, 0));
    assert!(s.resting().is_empty());
    // With a partial fill first: 3 of 4 trade, the remaining lot is cancelled.
    let id = s.send_book(Side::Buy, OrderKind::Market, 4);
    s.observe(&filled(id, 100, 3, 1, Liquidity::Incoming));
    assert!(
        s.resting().is_empty(),
        "a market order's remainder does not rest"
    );
    s.observe(&cancelled(id, 1, Cancellation::NoLiquidity));
    assert_eq!(
        (s.in_flight(), s.position(), s.worst_position()),
        (0, 3, (3, 3))
    );
}

#[test]
fn a_cancel_is_answered_by_its_order_leaving_or_by_a_rejection() {
    let mut s = resting(&[Side::Buy, Side::Sell]);
    s.send_cancel_booked(1);
    assert_eq!(s.in_flight(), 1);
    s.observe(&cancelled(1, 1, Cancellation::Requested));
    assert_eq!(s.in_flight(), 0);
    assert_eq!(s.resting().len(), 1);
    assert_eq!(s.resting()[0].client_id, 2);
    // The cancel of order 2 crosses its fill: the order is gone, and the venue says so.
    s.send_cancel_booked(2);
    assert_eq!(s.in_flight(), 1);
    s.observe(&filled(2, 100, 1, 0, Liquidity::Resting));
    assert!(s.resting().is_empty());
    s.observe(&rejected(2, Request::Cancel, Rejection::OrderUnknown));
    assert_eq!((s.in_flight(), s.position()), (0, -1));
    // A cancel refused while the order stays: it can be cancelled again.
    let mut t = resting(&[Side::Buy]);
    t.send_cancel_booked(1);
    t.observe(&rejected(1, Request::Cancel, Rejection::Halted));
    assert!(!t.resting()[0].cancelling);
}

impl Session {
    fn send_cancel_booked(&mut self, id: u64) {
        self.cancel(id).expect("the cancel is allowed");
    }
}

#[test]
fn a_rejected_order_leaves_nothing_behind() {
    let mut s = told();
    let id = s.send_book(Side::Buy, OrderKind::Limit(100), 10);
    assert_eq!(s.worst_position(), (0, 10));
    s.observe(&rejected(id, Request::Order, Rejection::Halted));
    assert_eq!((s.in_flight(), s.worst_position()), (0, (0, 0)));
    // A message the venue could not read answers nothing the session sent.
    let id = s.send_book(Side::Buy, OrderKind::Limit(100), 1);
    s.observe(&rejected(0, Request::Unreadable, Rejection::Malformed));
    assert_eq!(s.in_flight(), 1);
    s.observe(&rested(id, 1));
    assert_eq!(s.in_flight(), 0);
}

#[test]
fn a_refused_order_takes_no_client_id() {
    let mut s = told();
    assert_eq!(s.next_client_id(), 1);
    let first = s.order(Side::Buy, OrderKind::Market, 1).expect("allowed");
    assert_eq!(first.client_id, 1);
    assert_eq!(
        s.order(Side::Buy, OrderKind::Market, 0),
        Err(WouldRefuse::Rejection(Rejection::QuantityZero))
    );
    assert_eq!(s.next_client_id(), 2);
    let second = s
        .order(Side::Sell, OrderKind::Limit(10), 2)
        .expect("allowed");
    assert_eq!((second.client_id, second.instrument), (2, INSTRUMENT));
    assert_eq!(
        (second.side, second.kind, second.quantity),
        (Side::Sell, OrderKind::Limit(10), 2)
    );
    // A cancel takes none: it names an order's.
    s.observe(&rested(2, 2));
    let c = s.cancel(2).expect("allowed");
    assert_eq!(
        (c.client_id, c.instrument, s.next_client_id()),
        (2, INSTRUMENT, 3)
    );
    // Without the check an order takes one all the same.
    let o = s.order_unchecked(Side::Buy, OrderKind::Limit(5_000), 99);
    assert_eq!((o.client_id, s.next_client_id()), (3, 4));
}

/// The throttle: the venue takes the first four of six sends and loses the last two, and says so
/// with `throttled`, naming the first and last in the order sent.
#[test]
fn a_lost_run_leaves_the_flight() {
    let mut s = told();
    for _ in 0..6 {
        s.send_book(Side::Buy, OrderKind::Limit(100), 1);
    }
    assert_eq!(s.in_flight(), 6);
    assert_eq!(s.worst_position(), (0, 6));
    s.observe(&throttled(2, 5, 6, 2));
    assert_eq!(
        (s.in_flight(), s.not_sent(), s.worst_position()),
        (4, 2, (0, 4))
    );
    // The four the venue took are answered one by one.
    for id in 1..=4 {
        s.observe(&rested(id, 1));
    }
    assert_eq!(s.in_flight(), 0);
    assert_eq!(s.resting().len(), 4);
}

/// A lost run may hold a cancel, named by its order's id: the sends are order 2, order 3 and the
/// cancel of order 1, and the last two were lost.
#[test]
fn a_lost_run_may_end_in_a_cancel() {
    let mut s = resting(&[Side::Buy]);
    s.send_book(Side::Buy, OrderKind::Limit(100), 1);
    s.send_book(Side::Buy, OrderKind::Limit(100), 1);
    s.cancel_unchecked(1);
    assert_eq!(s.in_flight(), 3);
    // The run is orders 3 and the cancel of 1: its first is 3 and its last is 1.
    s.observe(&throttled(2, 3, 1, 2));
    assert_eq!(s.in_flight(), 1);
    s.observe(&rested(2, 1));
    assert_eq!(s.in_flight(), 0);
    assert_eq!(s.resting().len(), 2);
    assert!(!s.resting()[0].cancelling, "the cancel was never sent");
    // Two notices in a row take away their own runs.
    let mut t = told();
    for _ in 0..5 {
        t.send_book(Side::Buy, OrderKind::Limit(100), 1);
    }
    t.observe(&throttled(1, 5, 5, 1));
    t.observe(&throttled(1, 4, 4, 2));
    assert_eq!((t.in_flight(), t.not_sent()), (3, 2));
}

/// The data is kept as it came, beside the instrument's limits.
#[test]
fn market_data_is_kept_as_it_came() {
    let mut s = told();
    assert!(s.data().is_none());
    s.observe(&data(false));
    let d = s.data().expect("the data");
    assert_eq!(
        d.bid,
        Some(Level {
            price: 99,
            quantity: 5
        })
    );
    assert_eq!(
        d.ask,
        Some(Level {
            price: 101,
            quantity: 5
        })
    );
    assert_eq!(s.info().map(|i| i.max_position), Some(20));
}

/// An agent that floods without the check is remembered up to a bound and no further: its ids go
/// on, and what it holds in memory does not grow with its sends.
#[test]
fn a_flood_without_the_check_is_remembered_only_up_to_a_bound() {
    let mut s = told();
    for _ in 0..10_000 {
        s.order_unchecked(Side::Buy, OrderKind::Market, 1);
    }
    assert_eq!(s.next_client_id(), 10_001);
    assert_eq!(s.in_flight(), 4_096);
    // The run the notice names is found while it is remembered: 4,000 to 4,096 sent as one run.
    s.observe(&throttled(97, 4_000, 4_096, 97));
    assert_eq!(s.in_flight(), 4_096 - 97);
}

/// A session with wide limits, so that the cash range (RFC 016 rule 11.2) can be reached: prices
/// to 2^20 steps, orders and positions to 2^50 lots, four messages in flight.
fn wide() -> Session {
    let mut s = Session::new(0);
    s.observe(&VenueMessage::Instrument(InstrumentInfo {
        max_price: 1 << 20,
        max_order: 1 << 50,
        max_position: 1 << 50,
        max_resting: 10,
        ..info()
    }));
    s
}

fn refuses(s: &Session, id: u64, side: Side, quantity: u64) -> Option<&'static str> {
    s.would_send(&order(id, side, OrderKind::Limit(1_000), quantity))
        .err()
        .map(WouldRefuse::name)
}

/// The cash range, hand-worked at its bound. With nothing resting and cash 0, a buy of 2^42 lots
/// takes the first worst case to `0 - 2^20 * 2^42 = -2^62`, which is allowed; one lot more is
/// `cash-range`. The same for a sell and the second worst case, `0 + 2^62`.
#[test]
fn the_cash_range_is_refused_at_its_bound() {
    let s = wide();
    assert_eq!(refuses(&s, 1, Side::Buy, 1 << 42), None);
    assert_eq!(refuses(&s, 1, Side::Buy, (1 << 42) + 1), Some("cash-range"));
    assert_eq!(refuses(&s, 1, Side::Sell, 1 << 42), None);
    assert_eq!(
        refuses(&s, 1, Side::Sell, (1 << 42) + 1),
        Some("cash-range")
    );
}

/// The cash follows the fills: a buy of 1 lot at 1,000 (id 1, filled whole as the incoming order)
/// leaves cash -1,000 and a position of 1. The first worst case for a buy of 2^42 lots is then
/// `-1,000 - 2^62`, refused; for 2^42 - 1 it is `-1,000 - 2^62 + 2^20`, allowed. A sell of 2^42
/// lots makes the second `-1,000 + 2^62`, allowed; one lot more makes it `-1,000 + 2^62 + 2^20`,
/// over. A sell of 3 lots at 500 then brings the cash to `-1,000 + 1,500 = 500`.
#[test]
fn the_cash_follows_the_fills() {
    let mut s = wide();
    s.order_unchecked(Side::Buy, OrderKind::Limit(1_000), 1);
    s.observe(&filled(1, 1_000, 1, 0, Liquidity::Incoming));
    assert_eq!((s.cash(), s.position()), (-1_000, 1));
    assert_eq!(refuses(&s, 2, Side::Buy, 1 << 42), Some("cash-range"));
    assert_eq!(refuses(&s, 2, Side::Buy, (1 << 42) - 1), None);
    assert_eq!(refuses(&s, 2, Side::Sell, 1 << 42), None);
    assert_eq!(
        refuses(&s, 2, Side::Sell, (1 << 42) + 1),
        Some("cash-range")
    );
    s.order_unchecked(Side::Sell, OrderKind::Limit(500), 3);
    s.observe(&filled(2, 500, 3, 0, Liquidity::Incoming));
    assert_eq!((s.cash(), s.position()), (500, -2));
}

/// The check never forgets a send in flight. The venue lets 10,000 messages be in flight here,
/// more than the library remembers (4,096), so the check answers `in-flight` at 4,096: sure of
/// what it says, it never lets a send past what it keeps.
#[test]
fn the_check_stops_at_what_it_remembers() {
    let mut s = Session::new(0);
    s.observe(&VenueMessage::Instrument(InstrumentInfo {
        max_position: 1_000_000,
        max_in_flight: 10_000,
        ..info()
    }));
    for _ in 0..4_096 {
        assert!(s.order(Side::Buy, OrderKind::Market, 1).is_ok());
    }
    assert_eq!(s.in_flight(), 4_096);
    assert_eq!(
        s.order(Side::Buy, OrderKind::Market, 1),
        Err(WouldRefuse::InFlight)
    );
}

/// A flood past what the library remembers still agrees with the venue once it is told. 5,000
/// market buys go in one instant against 4 in flight; the venue takes ids 1 to 4 and loses 5 to
/// 5,000 (4,996 of them), saying so in one notice (first 5, last 5,000, total 4,996). The library
/// remembers 4,096 (ids 1 to 4,096), so the run's end is not among them: it still clears the
/// run it remembers (ids 5 to 4,096), leaves 1 to 4 in flight, and when those four are answered
/// (rejected for `halted`) nothing is in flight and the next order is allowed.
#[test]
fn a_flood_past_what_is_remembered_agrees_with_the_venue_once_told() {
    let mut s = told();
    for _ in 0..5_000 {
        s.order_unchecked(Side::Buy, OrderKind::Market, 1);
    }
    assert_eq!((s.in_flight(), s.next_client_id()), (4_096, 5_001));
    s.observe(&throttled(4_996, 5, 5_000, 4_996));
    assert_eq!((s.in_flight(), s.not_sent()), (4, 4_996));
    assert_eq!(
        s.would_send(&order(5_001, Side::Buy, OrderKind::Market, 1)),
        Err(WouldRefuse::InFlight)
    );
    for id in 1..=4 {
        s.observe(&rejected(id, Request::Order, Rejection::Halted));
    }
    assert_eq!(s.in_flight(), 0);
    assert_eq!(
        s.would_send(&order(5_001, Side::Buy, OrderKind::Market, 1)),
        Ok(())
    );
}

/// The same flood, with the four answers reaching the agent before the notice: 4,092 remain
/// remembered (ids 5 to 4,096) and the notice (first 5, last 5,000) clears them, nothing in
/// flight.
#[test]
fn a_notice_that_follows_the_answers_still_clears_what_is_remembered() {
    let mut s = told();
    for _ in 0..5_000 {
        s.order_unchecked(Side::Buy, OrderKind::Market, 1);
    }
    for id in 1..=4 {
        s.observe(&rejected(id, Request::Order, Rejection::Halted));
    }
    assert_eq!(s.in_flight(), 4_092);
    s.observe(&throttled(4_996, 5, 5_000, 4_996));
    assert_eq!(s.in_flight(), 0);
    assert_eq!(
        s.would_send(&order(5_001, Side::Buy, OrderKind::Market, 1)),
        Ok(())
    );
}

/// The count of what was not sent is the last notice's total, not a sum: two notices, of 2 lost
/// (total 2) and of 3 lost (total 5), leave 5.
#[test]
fn the_count_not_sent_is_the_last_notice_s_total() {
    let mut s = told();
    for _ in 0..6 {
        s.order_unchecked(Side::Buy, OrderKind::Market, 1);
    }
    s.observe(&throttled(2, 5, 6, 2));
    assert_eq!(s.not_sent(), 2);
    for _ in 0..3 {
        s.order_unchecked(Side::Buy, OrderKind::Market, 1);
    }
    s.observe(&throttled(3, 7, 9, 5));
    assert_eq!(s.not_sent(), 5);
}
