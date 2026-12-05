//! The flow (RFC 016 rule 10): a model of the rest of the market, Host code. At each of its
//! timers it draws five values in a fixed order from the domain's stream of its own, so that the
//! stream does not depend on what its orders did, then a gap; whether the order it drew is sent
//! is decided apart from the draws (`Live::flow_timer`).

use florn_kernel::{Identity, Stream, StreamKey};

use crate::FlowParams;
use crate::wire::{FromVenue, Request, Side};

#[cfg(test)]
mod tests;

/// The flow's one timer.
pub(crate) const TIMER: u32 = 1;

/// Why the last order was not sent (rule 10): what the flow foresaw the venue would refuse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reason {
    Halted,
    PriceBound,
    PositionLimit,
    CashRange,
    InFlight,
}

impl Reason {
    pub fn name(self) -> &'static str {
        match self {
            Self::Halted => "halted",
            Self::PriceBound => "price-bound",
            Self::PositionLimit => "position-limit",
            Self::CashRange => "cash-range",
            Self::InFlight => "in-flight",
        }
    }

    pub fn code(self) -> u8 {
        self as u8 + 1
    }

    pub fn of(code: u8) -> Option<Self> {
        [
            Self::Halted,
            Self::PriceBound,
            Self::PositionLimit,
            Self::CashRange,
            Self::InFlight,
        ]
        .into_iter()
        .find(|r| r.code() == code)
    }
}

/// An order of the flow that is in flight or resting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Held {
    pub client_id: u64,
    pub side: Side,
    /// `None` for a market order.
    pub price: Option<i64>,
    /// What is left of it, as the venue's reports say.
    pub quantity: u64,
    /// A cancel of it has been sent.
    pub cancelling: bool,
}

/// What a timer drew (rule 10, items 2 to 5), and the gap to the next.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Draw {
    pub market: bool,
    pub side: Side,
    pub quantity: u64,
    pub offset: i64,
    /// The next timer, in ticks from this one; none at or after the scenario's end.
    pub delay: Option<u64>,
}

#[derive(Clone, Debug)]
pub(crate) struct Flow {
    pub session: u32,
    pub params: FlowParams,
    key: StreamKey,
    stream: Stream,
    /// The tick of the next timer, if one is set.
    pub next: Option<u64>,
    /// The `client-id` of the next order, from 1.
    pub next_client_id: u64,
    /// Its orders in flight or resting, by `client-id`.
    pub held: Vec<Held>,
    /// How many orders it did not send, and the reason of the last.
    pub not_sent: u64,
    pub reason: Option<Reason>,
}

/// Uniform on `0..n` by the algorithm of the SDK's `below` (RFC 001 rule 30): a draw is spent
/// even for a range of one, so that a flow's count of draws is the same on every Host.
fn below(stream: &mut Stream, n: u64) -> u64 {
    let threshold = n.wrapping_neg() % n;
    loop {
        let x = stream.next_u64();
        let m = u128::from(x) * u128::from(n);
        if (m as u64) >= threshold {
            return (m >> 64) as u64;
        }
    }
}

impl Flow {
    /// A flow at its start, its stream owned by its identity (rule 29).
    pub fn new(root_seed: u64, actor: Identity, session: u32, params: FlowParams) -> Self {
        let key = StreamKey::derive(root_seed, actor, "flow");
        Self {
            session,
            params,
            key,
            stream: Stream::new(key),
            next: None,
            next_client_id: 1,
            held: Vec::new(),
            not_sent: 0,
            reason: None,
        }
    }

    /// Words drawn from the stream so far: what a checkpoint keeps.
    pub fn drawn(&self) -> u64 {
        self.stream.drawn()
    }

    /// The stream where a checkpoint had it.
    pub fn set_drawn(&mut self, drawn: u64) {
        self.stream = Stream::at(self.key, drawn);
    }

    /// The gap to the next timer: `1 + below(2 · mean-gap − 1)` ticks, a mean of `mean-gap`.
    fn gap(&mut self) -> u64 {
        1 + below(&mut self.stream, 2 * self.params.mean_gap - 1)
    }

    /// At the start: the first gap, and the timer if it is before the end. The delay is from tick
    /// zero.
    pub fn start(&mut self, end: u64) -> Option<u64> {
        let gap = self.gap();
        self.next = (gap < end).then_some(gap);
        self.next
    }

    /// At a timer: the model price moves, and the order is drawn, always the same five values in
    /// this order, then the gap.
    pub fn draw(&mut self, model: &mut i64, bounds: (i64, i64), end: u64) -> Draw {
        let now = self.next.take().unwrap_or(0);
        let p = self.params;
        let walk = below(&mut self.stream, 2 * u64::from(p.max_walk) + 1);
        let moved = i128::from(*model) + i128::from(walk) - i128::from(p.max_walk);
        if (i128::from(bounds.0)..=i128::from(bounds.1)).contains(&moved) {
            *model = moved as i64;
        }
        let kind = below(&mut self.stream, 1000);
        let side = below(&mut self.stream, 2);
        let quantity = 1 + below(&mut self.stream, u64::from(p.max_size));
        let offset = 1 + below(&mut self.stream, u64::from(p.max_offset));
        let gap = self.gap();
        let at = now.saturating_add(gap);
        self.next = (at < end).then_some(at);
        Draw {
            market: kind < u64::from(p.market_orders_per_thousand),
            side: if side == 0 { Side::Buy } else { Side::Sell },
            quantity,
            // At most a thousand steps.
            offset: offset as i64,
            delay: self.next.map(|_| gap),
        }
    }

    /// Lots of its orders that have not arrived at the venue yet, buying and selling, when the
    /// last `client-id` the venue has seen is `arrived`.
    pub fn pending(&self, arrived: u64) -> (u64, u64) {
        let mut lots = (0u64, 0u64);
        for h in self.held.iter().filter(|h| h.client_id > arrived) {
            let side = if h.side == Side::Buy {
                &mut lots.0
            } else {
                &mut lots.1
            };
            *side = side.saturating_add(h.quantity);
        }
        lots
    }

    /// What the venue says of an order: the flow follows its orders through the reports, and an
    /// order is gone when it is filled to zero, cancelled or rejected (rule 10).
    pub fn report(&mut self, message: &FromVenue) {
        match *message {
            FromVenue::Filled {
                client_id,
                remaining,
                ..
            } => {
                if remaining == 0 {
                    self.held.retain(|h| h.client_id != client_id);
                } else if let Some(h) = self.held.iter_mut().find(|h| h.client_id == client_id) {
                    h.quantity = remaining;
                }
            }
            FromVenue::Cancelled { client_id, .. } => {
                self.held.retain(|h| h.client_id != client_id);
            }
            FromVenue::Rejected {
                client_id, request, ..
            } => {
                if request == Request::Cancel {
                    // The cancel crossed the order's last fill, or its order was gone: the
                    // order's own report removes it.
                    if let Some(h) = self.held.iter_mut().find(|h| h.client_id == client_id) {
                        h.cancelling = false;
                    }
                } else {
                    self.held.retain(|h| h.client_id != client_id);
                }
            }
            _ => {}
        }
    }
}
