//! The Host's reading of the messages of a market session (RFC 015 rule 12), the bytes a guest or
//! a scenario file chose (SEC-005). A message is exactly its layout or it is **malformed**:
//! nothing is guessed, padded or cut. The guest library has its own reading of the same layouts
//! (`florn-guest-market`), and the kit holds the two against each other.

mod inspect;

pub use inspect::fields;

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

/// An enumeration of the contract: a number from 1, each value with its name.
macro_rules! named {
    ($(#[$doc:meta])* $t:ident: $n:ty { $($v:ident = $k:literal $name:literal),* $(,)? }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $t {
            $($v = $k),*
        }

        impl $t {
            pub fn of(n: $n) -> Option<Self> {
                match n {
                    $($k => Some($t::$v),)*
                    _ => None,
                }
            }

            pub fn name(self) -> &'static str {
                match self {
                    $($t::$v => $name),*
                }
            }
        }
    };
}

named!(Side: u8 { Buy = 1 "buy", Sell = 2 "sell" });
named!(Status: u8 { Open = 1 "open", Halted = 2 "halted" });
named!(
    /// What a rejection answers.
    Request: u8 { Unreadable = 0 "unreadable", Order = 1 "order", Cancel = 2 "cancel" }
);
named!(Liquidity: u8 { Resting = 1 "resting", Incoming = 2 "incoming" });
named!(
    /// `market-rejection` (RFC 016 rule 5).
    Rejection: u16 {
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
);
named!(
    /// `market-cancellation` (RFC 016 rule 6).
    Cancellation: u16 {
        Requested = 1 "requested",
        NoLiquidity = 2 "no-liquidity",
        SelfTrade = 3 "self-trade",
        Faulted = 4 "faulted",
    }
);

/// A message to the venue: an order or a cancel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToVenue {
    Order {
        instrument: u32,
        client_id: u64,
        side: Side,
        /// The limit price in price steps; `None` for a market order.
        price: Option<i64>,
        quantity: u64,
    },
    Cancel {
        instrument: u32,
        client_id: u64,
    },
}

/// What can be said of bytes that are no order and no cancel: the request their kind gives and
/// the `client-id` that could be read, or zero. The venue's rejection carries both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Malformed {
    pub request: Request,
    pub client_id: u64,
}

/// A price and a quantity of the market data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Level {
    pub price: i64,
    pub quantity: u64,
}

/// A message of the venue to an owner of a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FromVenue {
    Instrument {
        instrument: u32,
        min_price: i64,
        max_price: i64,
        max_order: u64,
        max_position: u64,
        max_resting: u64,
        max_in_flight: u64,
        status: Status,
    },
    Rejected {
        instrument: u32,
        client_id: u64,
        request: Request,
        reason: Rejection,
    },
    Rested {
        instrument: u32,
        client_id: u64,
        quantity: u64,
    },
    Filled {
        instrument: u32,
        client_id: u64,
        price: i64,
        quantity: u64,
        remaining: u64,
        liquidity: Liquidity,
    },
    Cancelled {
        instrument: u32,
        client_id: u64,
        quantity: u64,
        reason: Cancellation,
    },
    MarketData {
        instrument: u32,
        bid: Option<Level>,
        ask: Option<Level>,
        last: Option<Level>,
        halted: bool,
    },
    Throttled {
        instrument: u32,
        dropped: u64,
        first: u64,
        last: u64,
        total: u64,
    },
}

/// Reading past a header already checked: every offset is within the size the kind was held to.
struct Fields<'a>(&'a [u8]);

impl Fields<'_> {
    fn byte(&self, at: usize) -> u8 {
        self.0[at]
    }
    fn short(&self, at: usize) -> u16 {
        u16::from_le_bytes([self.0[at], self.0[at + 1]])
    }
    fn long(&self, at: usize) -> u64 {
        let mut word = [0; 8];
        word.copy_from_slice(&self.0[at..at + 8]);
        u64::from_le_bytes(word)
    }
    fn price(&self, at: usize) -> i64 {
        self.long(at) as i64
    }
    fn zero(&self, from: usize, to: usize) -> bool {
        self.0[from..to].iter().all(|b| *b == 0)
    }
}

/// The kind and instrument of bytes whose header is the contract's.
fn header(payload: &[u8]) -> Option<(u8, u32)> {
    let h = payload.get(..8)?;
    (h[0] == LAYOUT && h[2] == 0 && h[3] == 0)
        .then(|| (h[1], u32::from_le_bytes([h[4], h[5], h[6], h[7]])))
}

fn sized(payload: &[u8], size: usize) -> Option<Fields<'_>> {
    (payload.len() == size).then_some(Fields(payload))
}

/// An order or a cancel, if the bytes are exactly one.
fn to_venue(payload: &[u8]) -> Option<ToVenue> {
    let (kind, instrument) = header(payload)?;
    match kind {
        ORDER => {
            let f = sized(payload, 40)?;
            let side = Side::of(f.byte(16))?;
            let price = match (f.byte(17), f.price(24)) {
                (1, p) => Some(p),
                (2, 0) => None,
                _ => return None,
            };
            f.zero(18, 24).then_some(ToVenue::Order {
                instrument,
                client_id: f.long(8),
                side,
                price,
                quantity: f.long(32),
            })
        }
        CANCEL => {
            let f = sized(payload, 16)?;
            Some(ToVenue::Cancel {
                instrument,
                client_id: f.long(8),
            })
        }
        _ => None,
    }
}

/// Read what arrived at the venue.
pub fn decode_to_venue(payload: &[u8]) -> Result<ToVenue, Malformed> {
    to_venue(payload).ok_or_else(|| {
        // The kind's byte says what was asked even when the rest cannot be read; the
        // `client-id` is read where an order and a cancel have it, and of those two alone.
        let request = match payload.get(1) {
            Some(&ORDER) => Request::Order,
            Some(&CANCEL) => Request::Cancel,
            _ => Request::Unreadable,
        };
        let client_id = match (request, payload.get(8..16)) {
            (Request::Order | Request::Cancel, Some(_)) => Fields(payload).long(8),
            _ => 0,
        };
        Malformed { request, client_id }
    })
}

/// Read a message of the venue, if the bytes are exactly one.
pub fn decode_from_venue(payload: &[u8]) -> Option<FromVenue> {
    let (kind, instrument) = header(payload)?;
    Some(match kind {
        INSTRUMENT => {
            let f = sized(payload, 64)?;
            let status = Status::of(f.byte(56))?;
            if !f.zero(57, 64) {
                return None;
            }
            FromVenue::Instrument {
                instrument,
                min_price: f.price(8),
                max_price: f.price(16),
                max_order: f.long(24),
                max_position: f.long(32),
                max_resting: f.long(40),
                max_in_flight: f.long(48),
                status,
            }
        }
        REJECTED => {
            let f = sized(payload, 24)?;
            if f.byte(17) != 0 || !f.zero(20, 24) {
                return None;
            }
            FromVenue::Rejected {
                instrument,
                client_id: f.long(8),
                request: Request::of(f.byte(16))?,
                reason: Rejection::of(f.short(18))?,
            }
        }
        RESTED => {
            let f = sized(payload, 24)?;
            FromVenue::Rested {
                instrument,
                client_id: f.long(8),
                quantity: f.long(16),
            }
        }
        FILLED => {
            let f = sized(payload, 48)?;
            if !f.zero(41, 48) {
                return None;
            }
            FromVenue::Filled {
                instrument,
                client_id: f.long(8),
                price: f.price(16),
                quantity: f.long(24),
                remaining: f.long(32),
                liquidity: Liquidity::of(f.byte(40))?,
            }
        }
        CANCELLED => {
            let f = sized(payload, 32)?;
            if !f.zero(26, 32) {
                return None;
            }
            FromVenue::Cancelled {
                instrument,
                client_id: f.long(8),
                quantity: f.long(16),
                reason: Cancellation::of(f.short(24))?,
            }
        }
        MARKET_DATA => {
            let f = sized(payload, 64)?;
            let flags = f.byte(56);
            if flags > (BID | ASK | LAST | HALTED) || !f.zero(57, 64) {
                return None;
            }
            // An absent value's fields are zero.
            let level = |at: usize, flag: u8| -> Option<Option<Level>> {
                if flags & flag != 0 {
                    Some(Some(Level {
                        price: f.price(at),
                        quantity: f.long(at + 8),
                    }))
                } else {
                    f.zero(at, at + 16).then_some(None)
                }
            };
            FromVenue::MarketData {
                instrument,
                bid: level(8, BID)?,
                ask: level(24, ASK)?,
                last: level(40, LAST)?,
                halted: flags & HALTED != 0,
            }
        }
        THROTTLED => {
            let f = sized(payload, 40)?;
            FromVenue::Throttled {
                instrument,
                dropped: f.long(8),
                first: f.long(16),
                last: f.long(24),
                total: f.long(32),
            }
        }
        _ => return None,
    })
}

/// A message being written: its header, and every other byte zero until set.
struct Writer(Vec<u8>);

impl Writer {
    fn new(kind: u8, instrument: u32, size: usize) -> Self {
        let mut b = vec![0; size];
        b[0] = LAYOUT;
        b[1] = kind;
        b[4..8].copy_from_slice(&instrument.to_le_bytes());
        Self(b)
    }
    fn byte(&mut self, at: usize, v: u8) {
        self.0[at] = v;
    }
    fn short(&mut self, at: usize, v: u16) {
        self.0[at..at + 2].copy_from_slice(&v.to_le_bytes());
    }
    fn long(&mut self, at: usize, v: u64) {
        self.0[at..at + 8].copy_from_slice(&v.to_le_bytes());
    }
    fn price(&mut self, at: usize, v: i64) {
        self.long(at, v as u64);
    }
}

impl ToVenue {
    pub fn encode(&self) -> Vec<u8> {
        match *self {
            Self::Order {
                instrument,
                client_id,
                side,
                price,
                quantity,
            } => {
                let mut w = Writer::new(ORDER, instrument, 40);
                w.long(8, client_id);
                w.byte(16, side as u8);
                w.byte(17, if price.is_some() { 1 } else { 2 });
                w.price(24, price.unwrap_or(0));
                w.long(32, quantity);
                w.0
            }
            Self::Cancel {
                instrument,
                client_id,
            } => {
                let mut w = Writer::new(CANCEL, instrument, 16);
                w.long(8, client_id);
                w.0
            }
        }
    }
}

impl FromVenue {
    pub fn encode(&self) -> Vec<u8> {
        match *self {
            Self::Instrument {
                instrument,
                min_price,
                max_price,
                max_order,
                max_position,
                max_resting,
                max_in_flight,
                status,
            } => {
                let mut w = Writer::new(INSTRUMENT, instrument, 64);
                w.price(8, min_price);
                w.price(16, max_price);
                w.long(24, max_order);
                w.long(32, max_position);
                w.long(40, max_resting);
                w.long(48, max_in_flight);
                w.byte(56, status as u8);
                w.0
            }
            Self::Rejected {
                instrument,
                client_id,
                request,
                reason,
            } => {
                let mut w = Writer::new(REJECTED, instrument, 24);
                w.long(8, client_id);
                w.byte(16, request as u8);
                w.short(18, reason as u16);
                w.0
            }
            Self::Rested {
                instrument,
                client_id,
                quantity,
            } => {
                let mut w = Writer::new(RESTED, instrument, 24);
                w.long(8, client_id);
                w.long(16, quantity);
                w.0
            }
            Self::Filled {
                instrument,
                client_id,
                price,
                quantity,
                remaining,
                liquidity,
            } => {
                let mut w = Writer::new(FILLED, instrument, 48);
                w.long(8, client_id);
                w.price(16, price);
                w.long(24, quantity);
                w.long(32, remaining);
                w.byte(40, liquidity as u8);
                w.0
            }
            Self::Cancelled {
                instrument,
                client_id,
                quantity,
                reason,
            } => {
                let mut w = Writer::new(CANCELLED, instrument, 32);
                w.long(8, client_id);
                w.long(16, quantity);
                w.short(24, reason as u16);
                w.0
            }
            Self::MarketData {
                instrument,
                bid,
                ask,
                last,
                halted,
            } => {
                let mut w = Writer::new(MARKET_DATA, instrument, 64);
                let mut flags = if halted { HALTED } else { 0 };
                for (level, at, flag) in [(bid, 8, BID), (ask, 24, ASK), (last, 40, LAST)] {
                    if let Some(l) = level {
                        w.price(at, l.price);
                        w.long(at + 8, l.quantity);
                        flags |= flag;
                    }
                }
                w.byte(56, flags);
                w.0
            }
            Self::Throttled {
                instrument,
                dropped,
                first,
                last,
                total,
            } => {
                let mut w = Writer::new(THROTTLED, instrument, 40);
                w.long(8, dropped);
                w.long(16, first);
                w.long(24, last);
                w.long(32, total);
                w.0
            }
        }
    }
}
