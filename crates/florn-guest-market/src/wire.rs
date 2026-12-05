//! The messages of a market session, byte for byte (RFC 015 rule 12; the contract of record is
//! `contracts/florn-market/messages.md`). Little-endian, each message a fixed size for its kind,
//! behind a header of eight bytes: the layout (1), the kind, two zero bytes and the instrument.
//! `decode` answers `None` for anything that is not exactly such a message.

use alloc::vec::Vec;

use florn_guest::PortId;

/// The layout's version, the first byte of every message.
pub const LAYOUT: u8 = 1;

const ORDER: u8 = 1;
const CANCEL: u8 = 2;
const INSTRUMENT: u8 = 16;
const REJECTED: u8 = 17;
const RESTED: u8 = 18;
const FILLED: u8 = 19;
const CANCELLED: u8 = 20;
const MARKET_DATA: u8 = 21;
const THROTTLED: u8 = 22;

const BID: u8 = 1;
const ASK: u8 = 2;
const LAST: u8 = 4;
const HALTED: u8 = 8;

/// The side of an order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Buy = 1,
    Sell = 2,
}

/// A limit order at a price in price steps, or a market order, which has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrderKind {
    Limit(i64),
    Market,
}

/// An order (kind 1, 40 bytes). `client_id` is greater than the session's last, so never 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Order {
    pub instrument: u32,
    pub client_id: u64,
    pub side: Side,
    pub kind: OrderKind,
    /// In lots.
    pub quantity: u64,
}

/// A cancel of a resting order (kind 2, 16 bytes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cancel {
    pub instrument: u32,
    pub client_id: u64,
}

/// Whether the venue trades.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Open = 1,
    Halted = 2,
}

/// The instrument and this session's limits (kind 16, 64 bytes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InstrumentInfo {
    pub instrument: u32,
    pub min_price: i64,
    pub max_price: i64,
    pub max_order: u64,
    pub max_position: u64,
    pub max_resting: u64,
    pub max_in_flight: u64,
    pub status: Status,
}

/// What a rejection answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// The venue could not tell.
    Unreadable = 0,
    Order = 1,
    Cancel = 2,
}

/// An enumeration of the contract: a `u16` from 1, each value with its name.
macro_rules! named {
    ($(#[$doc:meta])* $t:ident { $($v:ident = $n:literal $name:literal),* $(,)? }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $t {
            $($v = $n),*
        }

        impl $t {
            /// Every value, in the order of its number.
            pub const ALL: &'static [$t] = &[$($t::$v),*];

            /// The name of the value.
            pub fn name(self) -> &'static str {
                match self {
                    $($t::$v => $name),*
                }
            }

            fn of(n: u16) -> Option<Self> {
                match n {
                    $($n => Some($t::$v),)*
                    _ => None,
                }
            }
        }
    };
}

named! {
    /// Why the venue refused an order or a cancel (`market-rejection`, RFC 016 rule 5).
    Rejection {
        Malformed = 1 "malformed",
        InstrumentUnknown = 2 "instrument-unknown",
        Halted = 3 "halted",
        QuantityZero = 4 "quantity-zero",
        SizeLimit = 5 "size-limit",
        PriceRange = 6 "price-range",
        IdNotIncreasing = 7 "id-not-increasing",
        RestingLimit = 8 "resting-limit",
        PositionLimit = 9 "position-limit",
        CashRange = 10 "cash-range",
        OrderUnknown = 11 "order-unknown",
    }
}

named! {
    /// Why an order left the book (`market-cancellation`, RFC 016 rule 6).
    Cancellation {
        Requested = 1 "requested",
        NoLiquidity = 2 "no-liquidity",
        SelfTrade = 3 "self-trade",
        Faulted = 4 "faulted",
    }
}

/// An order or a cancel the venue refused (kind 17, 24 bytes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rejected {
    pub instrument: u32,
    /// Zero when the venue could not read it.
    pub client_id: u64,
    pub request: Request,
    pub reason: Rejection,
}

/// What rests on the book (kind 18, 24 bytes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rested {
    pub instrument: u32,
    pub client_id: u64,
    pub quantity: u64,
}

/// Which side of a trade an order was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Liquidity {
    /// The order was resting on the book.
    Resting = 1,
    /// The order was the incoming one.
    Incoming = 2,
}

/// An execution (kind 19, 48 bytes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Filled {
    pub instrument: u32,
    pub client_id: u64,
    pub price: i64,
    pub quantity: u64,
    pub remaining: u64,
    pub liquidity: Liquidity,
}

/// What was cancelled (kind 20, 32 bytes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cancelled {
    pub instrument: u32,
    pub client_id: u64,
    pub quantity: u64,
    pub reason: Cancellation,
}

/// A price and a quantity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Level {
    pub price: i64,
    pub quantity: u64,
}

/// The best bid and ask and the last trade (kind 21, 64 bytes); `None` where there is none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MarketData {
    pub instrument: u32,
    pub bid: Option<Level>,
    pub ask: Option<Level>,
    pub last: Option<Level>,
    pub halted: bool,
}

/// Messages that were not sent (kind 22, 40 bytes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Throttled {
    pub instrument: u32,
    /// How many of the messages of one instant were not sent.
    pub dropped: u64,
    /// The first and the last of them in the order they were sent, named by `client_id` (for a
    /// cancel, the order's).
    pub first: u64,
    pub last: u64,
    /// How many the session has not sent so far in the run.
    pub total: u64,
}

/// A message of the venue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VenueMessage {
    Instrument(InstrumentInfo),
    Rejected(Rejected),
    Rested(Rested),
    Filled(Filled),
    Cancelled(Cancelled),
    MarketData(MarketData),
    Throttled(Throttled),
}

/// A message of a given size with its header written; every other byte zero.
fn blank<const N: usize>(kind: u8, instrument: u32) -> [u8; N] {
    let mut b = [0; N];
    b[0] = LAYOUT;
    b[1] = kind;
    b[4..8].copy_from_slice(&instrument.to_le_bytes());
    b
}

fn put(b: &mut [u8], at: usize, value: u64) {
    b[at..at + 8].copy_from_slice(&value.to_le_bytes());
}

fn get(b: &[u8], at: usize) -> u64 {
    let mut word = [0; 8];
    word.copy_from_slice(&b[at..at + 8]);
    u64::from_le_bytes(word)
}

fn price(b: &[u8], at: usize) -> i64 {
    get(b, at) as i64
}

fn zero(b: &[u8]) -> bool {
    b.iter().all(|x| *x == 0)
}

/// The kind and the instrument, from a header this library reads.
fn open(payload: &[u8]) -> Option<(u8, u32)> {
    let header = payload.get(..8)?;
    if header[0] != LAYOUT || !zero(&header[2..4]) {
        return None;
    }
    let instrument = u32::from_le_bytes([header[4], header[5], header[6], header[7]]);
    Some((header[1], instrument))
}

fn sized<const N: usize>(payload: &[u8]) -> Option<&[u8; N]> {
    payload.try_into().ok()
}

impl Order {
    pub fn encode(&self) -> [u8; 40] {
        let mut b = blank(ORDER, self.instrument);
        put(&mut b, 8, self.client_id);
        b[16] = self.side as u8;
        match self.kind {
            OrderKind::Limit(price) => {
                b[17] = 1;
                put(&mut b, 24, price as u64);
            }
            OrderKind::Market => b[17] = 2,
        }
        put(&mut b, 32, self.quantity);
        b
    }

    pub fn decode(payload: &[u8]) -> Option<Self> {
        let (ORDER, instrument) = open(payload)? else {
            return None;
        };
        let b: &[u8; 40] = sized(payload)?;
        let side = match b[16] {
            1 => Side::Buy,
            2 => Side::Sell,
            _ => return None,
        };
        let kind = match (b[17], price(b, 24)) {
            (1, p) => OrderKind::Limit(p),
            (2, 0) => OrderKind::Market,
            _ => return None,
        };
        zero(&b[18..24]).then_some(Self {
            instrument,
            client_id: get(b, 8),
            side,
            kind,
            quantity: get(b, 32),
        })
    }

    /// Send the order through the agent's session.
    pub fn send(&self, session: PortId) {
        florn_guest::host::send(session, &self.encode());
    }
}

impl Cancel {
    pub fn encode(&self) -> [u8; 16] {
        let mut b = blank(CANCEL, self.instrument);
        put(&mut b, 8, self.client_id);
        b
    }

    pub fn decode(payload: &[u8]) -> Option<Self> {
        let (CANCEL, instrument) = open(payload)? else {
            return None;
        };
        let b: &[u8; 16] = sized(payload)?;
        Some(Self {
            instrument,
            client_id: get(b, 8),
        })
    }

    /// Send the cancel through the agent's session.
    pub fn send(&self, session: PortId) {
        florn_guest::host::send(session, &self.encode());
    }
}

impl VenueMessage {
    /// The bytes of the message, for a test of an agent.
    pub fn encode(&self) -> Vec<u8> {
        match *self {
            Self::Instrument(m) => {
                let mut b: [u8; 64] = blank(INSTRUMENT, m.instrument);
                put(&mut b, 8, m.min_price as u64);
                put(&mut b, 16, m.max_price as u64);
                put(&mut b, 24, m.max_order);
                put(&mut b, 32, m.max_position);
                put(&mut b, 40, m.max_resting);
                put(&mut b, 48, m.max_in_flight);
                b[56] = m.status as u8;
                b.to_vec()
            }
            Self::Rejected(m) => {
                let mut b: [u8; 24] = blank(REJECTED, m.instrument);
                put(&mut b, 8, m.client_id);
                b[16] = m.request as u8;
                b[18..20].copy_from_slice(&(m.reason as u16).to_le_bytes());
                b.to_vec()
            }
            Self::Rested(m) => {
                let mut b: [u8; 24] = blank(RESTED, m.instrument);
                put(&mut b, 8, m.client_id);
                put(&mut b, 16, m.quantity);
                b.to_vec()
            }
            Self::Filled(m) => {
                let mut b: [u8; 48] = blank(FILLED, m.instrument);
                put(&mut b, 8, m.client_id);
                put(&mut b, 16, m.price as u64);
                put(&mut b, 24, m.quantity);
                put(&mut b, 32, m.remaining);
                b[40] = m.liquidity as u8;
                b.to_vec()
            }
            Self::Cancelled(m) => {
                let mut b: [u8; 32] = blank(CANCELLED, m.instrument);
                put(&mut b, 8, m.client_id);
                put(&mut b, 16, m.quantity);
                b[24..26].copy_from_slice(&(m.reason as u16).to_le_bytes());
                b.to_vec()
            }
            Self::MarketData(m) => {
                let mut b: [u8; 64] = blank(MARKET_DATA, m.instrument);
                for (level, at, flag) in [(m.bid, 8, BID), (m.ask, 24, ASK), (m.last, 40, LAST)] {
                    if let Some(l) = level {
                        put(&mut b, at, l.price as u64);
                        put(&mut b, at + 8, l.quantity);
                        b[56] |= flag;
                    }
                }
                if m.halted {
                    b[56] |= HALTED;
                }
                b.to_vec()
            }
            Self::Throttled(m) => {
                let mut b: [u8; 40] = blank(THROTTLED, m.instrument);
                put(&mut b, 8, m.dropped);
                put(&mut b, 16, m.first);
                put(&mut b, 24, m.last);
                put(&mut b, 32, m.total);
                b.to_vec()
            }
        }
    }

    pub fn decode(payload: &[u8]) -> Option<Self> {
        let (kind, instrument) = open(payload)?;
        Some(match kind {
            INSTRUMENT => {
                let b: &[u8; 64] = sized(payload)?;
                let status = match b[56] {
                    1 => Status::Open,
                    2 => Status::Halted,
                    _ => return None,
                };
                if !zero(&b[57..]) {
                    return None;
                }
                Self::Instrument(InstrumentInfo {
                    instrument,
                    min_price: price(b, 8),
                    max_price: price(b, 16),
                    max_order: get(b, 24),
                    max_position: get(b, 32),
                    max_resting: get(b, 40),
                    max_in_flight: get(b, 48),
                    status,
                })
            }
            REJECTED => {
                let b: &[u8; 24] = sized(payload)?;
                let request = match b[16] {
                    0 => Request::Unreadable,
                    1 => Request::Order,
                    2 => Request::Cancel,
                    _ => return None,
                };
                if b[17] != 0 || !zero(&b[20..]) {
                    return None;
                }
                Self::Rejected(Rejected {
                    instrument,
                    client_id: get(b, 8),
                    request,
                    reason: Rejection::of(u16::from_le_bytes([b[18], b[19]]))?,
                })
            }
            RESTED => {
                let b: &[u8; 24] = sized(payload)?;
                Self::Rested(Rested {
                    instrument,
                    client_id: get(b, 8),
                    quantity: get(b, 16),
                })
            }
            FILLED => {
                let b: &[u8; 48] = sized(payload)?;
                let liquidity = match b[40] {
                    1 => Liquidity::Resting,
                    2 => Liquidity::Incoming,
                    _ => return None,
                };
                if !zero(&b[41..]) {
                    return None;
                }
                Self::Filled(Filled {
                    instrument,
                    client_id: get(b, 8),
                    price: price(b, 16),
                    quantity: get(b, 24),
                    remaining: get(b, 32),
                    liquidity,
                })
            }
            CANCELLED => {
                let b: &[u8; 32] = sized(payload)?;
                if !zero(&b[26..]) {
                    return None;
                }
                Self::Cancelled(Cancelled {
                    instrument,
                    client_id: get(b, 8),
                    quantity: get(b, 16),
                    reason: Cancellation::of(u16::from_le_bytes([b[24], b[25]]))?,
                })
            }
            MARKET_DATA => {
                let b: &[u8; 64] = sized(payload)?;
                let flags = b[56];
                if flags & !(BID | ASK | LAST | HALTED) != 0 || !zero(&b[57..]) {
                    return None;
                }
                // An absent value's fields are zero.
                let level = |at: usize, flag: u8| -> Option<Option<Level>> {
                    if flags & flag != 0 {
                        Some(Some(Level {
                            price: price(b, at),
                            quantity: get(b, at + 8),
                        }))
                    } else {
                        zero(&b[at..at + 16]).then_some(None)
                    }
                };
                Self::MarketData(MarketData {
                    instrument,
                    bid: level(8, BID)?,
                    ask: level(24, ASK)?,
                    last: level(40, LAST)?,
                    halted: flags & HALTED != 0,
                })
            }
            THROTTLED => {
                let b: &[u8; 40] = sized(payload)?;
                Self::Throttled(Throttled {
                    instrument,
                    dropped: get(b, 8),
                    first: get(b, 16),
                    last: get(b, 24),
                    total: get(b, 32),
                })
            }
            _ => return None,
        })
    }
}
