//! The venue's part of the checkpoint (RFC 016 rule 16; RFC 015 rule 20): a state is read back as
//! it was written, takes its resting orders from the book, and is refused when matching could
//! not have left it.

use super::*;
use crate::SessionLimits;
use crate::venue::{Account, Out, Resting};
use crate::wire::{Cancellation, FromVenue, Rejection, Request, Side, ToVenue};
use florn_model::canonical::{Decoder, Encoder};

const INSTRUMENT: u32 = 7;
const MIN: i64 = 9_000;
const MAX: i64 = 11_000;
const A: u32 = 10;
const B: u32 = 20;
const C: u32 = 30;

impl Venue {
    fn account_of(&mut self, session: u32) -> &mut Account {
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
    Venue::new(
        INSTRUMENT,
        MIN,
        MAX,
        [A, B, C].map(|s| (s, 10 * s, limits())),
    )
}

fn arrive(v: &mut Venue, session: u32, message: ToVenue) -> Vec<Out> {
    v.arrival(session, &message.encode())
        .expect("no checked step fails")
}

fn order(
    v: &mut Venue,
    session: u32,
    client_id: u64,
    side: Side,
    price: i64,
    quantity: u64,
) -> Vec<Out> {
    let message = ToVenue::Order {
        instrument: INSTRUMENT,
        client_id,
        side,
        price: Some(price),
        quantity,
    };
    arrive(v, session, message)
}

fn buy(v: &mut Venue, session: u32, client_id: u64, price: i64, quantity: u64) -> Vec<Out> {
    order(v, session, client_id, Side::Buy, price, quantity)
}

fn sell(v: &mut Venue, session: u32, client_id: u64, price: i64, quantity: u64) -> Vec<Out> {
    order(v, session, client_id, Side::Sell, price, quantity)
}

fn send(session: u32, message: FromVenue) -> Out {
    Out::Send { session, message }
}

fn cancel(v: &mut Venue, session: u32, client_id: u64) -> Vec<Out> {
    let message = ToVenue::Cancel {
        instrument: INSTRUMENT,
        client_id,
    };
    arrive(v, session, message)
}
/// A venue that has been traded on: two sessions with resting orders on both sides, a trade, a
/// cancel, and positions and cash that moved.
fn traded() -> Venue {
    let mut v = venue();
    buy(&mut v, A, 1, 10_000, 3);
    buy(&mut v, A, 2, 9_900, 2);
    sell(&mut v, B, 1, 10_100, 4);
    sell(&mut v, B, 2, 10_200, 1);
    sell(&mut v, C, 1, 10_000, 1);
    buy(&mut v, C, 2, 10_100, 2);
    cancel(&mut v, B, 2);
    v
}

fn written(v: &Venue) -> Vec<u8> {
    let mut e = Encoder::default();
    v.write(&mut e);
    e.finish()
}

/// What the bytes say, whole; `None` unless they are exactly one state.
fn read_whole(bytes: &[u8]) -> Option<VenueState> {
    let mut d = Decoder::new(bytes);
    let state = VenueState::read(&mut d)?;
    d.done().then_some(state)
}

/// Whether a fresh venue of the same sessions takes the state of `v`.
fn takes(v: &Venue) -> bool {
    read_whole(&written(v)).is_some_and(|s| venue().accepts(&s))
}

#[test]
fn a_state_is_taken_as_it_was_written() {
    let v = traded();
    assert!(v.account(A).expect("an account").position > 0 || v.account(C).unwrap().position != 0);
    let bytes = written(&v);
    let state = read_whole(&bytes).expect("a state");
    let mut fresh = venue();
    assert!(fresh.accepts(&state));
    fresh.apply(state);
    assert_eq!(written(&fresh), bytes);
    assert_eq!(fresh.data(), v.data());
    assert_eq!(fresh.orders(Side::Buy), v.orders(Side::Buy));
    assert_eq!(fresh.orders(Side::Sell), v.orders(Side::Sell));
    for s in [A, B, C] {
        let (a, b) = (fresh.account(s).unwrap(), v.account(s).unwrap());
        assert_eq!(
            (a.position, a.cash, a.resting_orders()),
            (b.position, b.cash, b.resting_orders())
        );
        assert_eq!(
            (a.resting(Side::Buy), a.resting(Side::Sell)),
            (b.resting(Side::Buy), b.resting(Side::Sell))
        );
    }
}

/// An account's orders are read from the book: a cancel of a restored order finds it, and the
/// next order's `client-id` goes on from the last.
#[test]
fn a_restored_book_is_the_one_cancels_and_orders_meet() {
    let mut fresh = venue();
    fresh.apply(read_whole(&written(&traded())).expect("a state"));
    assert_eq!(
        cancel(&mut fresh, A, 1),
        [Out::Send {
            session: A,
            message: FromVenue::Cancelled {
                instrument: INSTRUMENT,
                client_id: 1,
                quantity: 2,
                reason: Cancellation::Requested,
            },
        }]
    );
    let last = fresh.account(A).unwrap().last_client_id();
    assert_eq!(
        buy(&mut fresh, A, last, 9_000, 1),
        [send(
            A,
            FromVenue::Rejected {
                instrument: INSTRUMENT,
                client_id: last,
                request: Request::Order,
                reason: Rejection::IdNotIncreasing,
            }
        )]
    );
}

/// A state that matching could not have left is not taken, whatever else is right with it: each
/// of these changes one thing in a state that is taken.
#[test]
fn a_state_matching_could_not_have_left_is_refused() {
    assert!(takes(&traded()), "the state they change is taken");
    let rest = |session, client_id, remaining| Resting {
        session,
        client_id,
        remaining,
    };
    type Change = fn(&mut Venue, fn(u32, u64, u64) -> Resting);
    let changes: [(&str, Change); 14] = [
        ("a crossed book", |v, r| {
            v.account_of(A).last_client_id = 50;
            v.bids.entry(10_100).or_default().push_back(r(A, 50, 1));
        }),
        ("an owner the venue has not", |v, r| {
            v.bids.entry(9_000).or_default().push_back(r(99, 1, 1));
        }),
        ("an id the session never used", |v, r| {
            v.bids.entry(9_000).or_default().push_back(r(A, 77, 1));
        }),
        ("an id twice", |v, r| {
            v.bids.entry(9_000).or_default().push_back(r(A, 1, 1));
        }),
        ("an order with nothing left", |v, r| {
            v.account_of(A).last_client_id = 50;
            v.bids.entry(9_000).or_default().push_back(r(A, 50, 0));
        }),
        ("an order larger than the session takes", |v, r| {
            v.account_of(A).last_client_id = 50;
            v.bids.entry(9_000).or_default().push_back(r(A, 50, 101));
        }),
        ("a price outside the bounds", |v, r| {
            v.account_of(A).last_client_id = 50;
            v.bids.entry(MIN - 1).or_default().push_back(r(A, 50, 1));
        }),
        ("an empty level", |v, _| {
            v.bids.entry(9_000).or_default();
        }),
        ("more orders than the session may rest", |v, r| {
            v.account_of(A).last_client_id = 50;
            for id in 48..=50 {
                v.bids.entry(9_000).or_default().push_back(r(A, id, 1));
            }
        }),
        ("a position past the limit", |v, _| {
            v.account_of(C).position = 151;
        }),
        (
            "a position the resting orders could take past it",
            |v, _| {
                v.account_of(A).position = 148;
            },
        ),
        ("cash past the range", |v, _| {
            v.account_of(C).cash = (1 << 62) + 1;
        }),
        ("cash whose worst case is past the range", |v, _| {
            v.account_of(A).cash = -(1 << 62) + 1_000;
        }),
        ("a last trade outside the bounds", |v, _| {
            v.last = Some(Level {
                price: MAX + 1,
                quantity: 1,
            });
        }),
    ];
    for (what, change) in changes {
        let mut v = traded();
        change(&mut v, rest);
        assert!(!takes(&v), "{what}");
    }
}

/// The accounts of the state are the venue's: one more, one fewer, or another is refused.
#[test]
fn a_state_of_other_sessions_is_refused() {
    let bytes = written(&traded());
    let other = Venue::new(INSTRUMENT, MIN, MAX, [A, B].map(|s| (s, 10 * s, limits())));
    assert!(!other.accepts(&read_whole(&bytes).expect("a state")));
    let swapped = Venue::new(
        INSTRUMENT,
        MIN,
        MAX,
        [A, B, 40].map(|s| (s, 10 * s, limits())),
    );
    assert!(!swapped.accepts(&read_whole(&bytes).expect("a state")));
}

/// Every prefix of a state, and a state with a byte more, is not one.
#[test]
fn a_state_cut_or_lengthened_is_not_read() {
    let bytes = written(&traded());
    for end in 0..bytes.len() {
        assert!(read_whole(&bytes[..end]).is_none(), "{end} bytes");
    }
    let mut longer = bytes;
    longer.push(0);
    assert!(read_whole(&longer).is_none());
}
