//! The crosser (RFC 015 rule 14): rests a bid, and when the venue says it rests, sends a sell at
//! the same price, which would trade with it. The venue does not let an owner trade with itself
//! (RFC 016 rule 8): the sell's remainder is cancelled with the reason `self-trade` and the bid
//! stays. The agent reports the reason it was told.
// The example guests are WebAssembly modules; on another target the file is empty.
#![cfg(target_arch = "wasm32")]
#![cfg_attr(target_arch = "wasm32", no_std)]

use florn_guest_market::{ActorId, Agent, Cancelled, OrderKind, Rested, Session, Side, TimerId};

florn_guest_market::agent! {
    agent: Crosser,
    kind: "crosser",
    description: "Rests a bid, then sends a sell at its price: the venue cancels it for self-trade",
    params: [
        (price, "price", u64, false, default = 10000),
        (size, "size", u64, false, default = 1),
        (delay, "delay", ticks, false, default = "10ms"),
    ],
    telemetry: [
        (1, "crossed", Crossed, [(client_id, "client-id", u64), (reason, "reason", u64)]),
    ],
    resources: [("memory", "1MiB"), ("pending-timers", 1)]
}

struct Crosser {
    price: i64,
    size: u64,
    /// The bid, once sent.
    bid: Option<u64>,
}

impl Agent for Crosser {
    fn init(_: ActorId, config: &[u8]) -> Self {
        let c = Config::decode(config);
        florn_guest::host::set_timer(0, c.delay);
        Self {
            price: c.price as i64,
            size: c.size,
            bid: None,
        }
    }

    fn on_timer(&mut self, session: &mut Session, _: TimerId) {
        if self.bid.is_none() {
            self.bid = session
                .send_order(Side::Buy, OrderKind::Limit(self.price), self.size)
                .ok();
        }
    }

    fn on_rested(&mut self, session: &mut Session, m: &Rested) {
        if self.bid == Some(m.client_id) {
            // The sell is the point of the agent: the check has nothing to say about it.
            let _ = session.send_order(Side::Sell, OrderKind::Limit(self.price), self.size);
        }
    }

    fn on_cancelled(&mut self, _: &mut Session, m: &Cancelled) {
        Crossed {
            client_id: m.client_id,
            reason: m.reason as u64,
        }
        .report();
    }
}
