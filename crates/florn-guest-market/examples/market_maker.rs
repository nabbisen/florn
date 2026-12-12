//! The market maker (RFC 015 rule 14): keeps one bid and one ask around the last trade price,
//! `spread` price steps apart, and moves them only when the last price changes, so that it never
//! chases its own quotes (the mid of the best bid and ask would move with them). Before the first
//! trade it quotes nothing. It sends only what the library's check allows, so a position limit
//! or a halt leaves a quote unplaced rather than refused. A quote is moved by a cancel and, once
//! the venue says the order is gone, a new order: an order on its way cannot be cancelled yet, so
//! it waits until it rests. A leg is never placed at a price that would meet the other quote while
//! that quote is on its way, rests or is being cancelled: it waits until that quote is gone, so
//! the venue never has to cancel one of its orders `self-trade` (RFC 015 rule 14).
// The example guests are WebAssembly modules; on another target the file is empty.
#![cfg(target_arch = "wasm32")]
#![cfg_attr(target_arch = "wasm32", no_std)]

use florn_guest_market::{
    ActorId, Agent, Cancelled, Filled, MarketData, OrderKind, Rested, Session, Side,
};

florn_guest_market::agent! {
    agent: Maker,
    kind: "market-maker",
    description: "Keeps one bid and one ask around the last trade price, and moves them when it changes",
    params: [
        (spread, "spread", u64, false, default = 4),
        (size, "size", u64, false, default = 5),
    ],
    telemetry: [
        (1, "quote", Quote, [(bid, "bid", s64), (ask, "ask", s64), (position, "position", s64)]),
    ],
    resources: [("memory", "1MiB")]
}

/// One side's quote.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Leg {
    /// Nothing is quoted.
    Idle,
    /// The order is on its way, at this price.
    Placing(u64, i64),
    /// The order rests, at this price.
    Resting(u64, i64),
    /// A cancel is on its way, for the order at this price.
    Cancelling(u64, i64),
}

impl Leg {
    fn id(self) -> Option<u64> {
        match self {
            Leg::Idle => None,
            Leg::Placing(id, _) | Leg::Resting(id, _) | Leg::Cancelling(id, _) => Some(id),
        }
    }

    /// The price the leg quotes, as reported: none once a cancel is on its way.
    fn price(self) -> i64 {
        match self {
            Leg::Placing(_, p) | Leg::Resting(_, p) => p,
            _ => 0,
        }
    }

    /// Whether an order of this side at this price would meet the order the leg holds: it holds
    /// one from the moment it is sent until the venue says it is gone, a cancel on its way
    /// included (the cancel is sent after, and may be taken after, a new order).
    fn would_be_met_by(self, side: Side, price: i64) -> bool {
        match self {
            Leg::Idle => false,
            Leg::Placing(_, held) | Leg::Resting(_, held) | Leg::Cancelling(_, held) => {
                match side {
                    Side::Buy => price >= held,
                    Side::Sell => price <= held,
                }
            }
        }
    }
}

struct Maker {
    spread: i64,
    size: u64,
    /// The last trade price as last seen; none before the first trade.
    last: Option<i64>,
    bid: Leg,
    ask: Leg,
    /// The quote last reported.
    told: (i64, i64),
}

impl Maker {
    /// Bring each side to the quote the last price says, by what the leg allows.
    fn step(&mut self, session: &mut Session) {
        let Some(last) = self.last else { return };
        let bid = last - self.spread / 2;
        let size = self.size;
        for (side, target) in [(Side::Buy, bid), (Side::Sell, bid + self.spread)] {
            let (leg, other) = if side == Side::Buy {
                (&mut self.bid, self.ask)
            } else {
                (&mut self.ask, self.bid)
            };
            match *leg {
                // A leg that would meet the other quote waits until that quote is gone.
                Leg::Idle if other.would_be_met_by(side, target) => {}
                Leg::Idle => {
                    if let Ok(id) = session.send_order(side, OrderKind::Limit(target), size) {
                        *leg = Leg::Placing(id, target);
                    }
                }
                // The cancel is sent only when the quote is off target and the check allows it.
                Leg::Resting(id, price) if price != target && session.send_cancel(id).is_ok() => {
                    *leg = Leg::Cancelling(id, price);
                }
                _ => {}
            }
        }
        let quote = (self.bid.price(), self.ask.price());
        if quote != self.told {
            self.told = quote;
            Quote {
                bid: quote.0,
                ask: quote.1,
                position: session.position(),
            }
            .report();
        }
    }

    fn leg_of(&mut self, id: u64) -> Option<&mut Leg> {
        if self.bid.id() == Some(id) {
            Some(&mut self.bid)
        } else if self.ask.id() == Some(id) {
            Some(&mut self.ask)
        } else {
            None
        }
    }
}

impl Agent for Maker {
    fn init(_: ActorId, config: &[u8]) -> Self {
        let c = Config::decode(config);
        Self {
            spread: c.spread as i64,
            size: c.size,
            last: None,
            bid: Leg::Idle,
            ask: Leg::Idle,
            told: (0, 0),
        }
    }

    fn on_market_data(&mut self, session: &mut Session, m: &MarketData) {
        // Only the last trade moves the quotes. The best bid and ask are not read: they include
        // the maker's own quotes, so a quote moved would move the price it is moved to.
        if let Some(l) = m.last {
            self.last = Some(l.price);
        }
        self.step(session);
    }

    fn on_rested(&mut self, session: &mut Session, m: &Rested) {
        if let Some(leg) = self.leg_of(m.client_id)
            && let Leg::Placing(id, price) = *leg
        {
            *leg = Leg::Resting(id, price);
        }
        self.step(session);
    }

    fn on_filled(&mut self, session: &mut Session, m: &Filled) {
        if m.remaining == 0
            && let Some(leg) = self.leg_of(m.client_id)
        {
            *leg = Leg::Idle;
        }
        self.step(session);
    }

    fn on_cancelled(&mut self, session: &mut Session, m: &Cancelled) {
        if let Some(leg) = self.leg_of(m.client_id) {
            *leg = Leg::Idle;
        }
        self.step(session);
    }

    fn on_rejected(&mut self, _: &mut Session, m: &florn_guest_market::Rejected) {
        // A refusal after the check can only be an overtaking (a halt in flight); the quote is
        // tried again with the next data.
        if m.request == florn_guest_market::Request::Order
            && let Some(leg) = self.leg_of(m.client_id)
        {
            *leg = Leg::Idle;
        }
    }
}
