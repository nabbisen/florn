//! The trend follower (RFC 015 rule 14): buys at market after `n` rising last prices in a row, as
//! it has seen them, and sells after `n` falling, `size` lots each time. A price equal to the one
//! before is no move. Market data reaches it a latency late, so what it follows is the past.
// The example guests are WebAssembly modules; on another target the file is empty.
#![cfg(target_arch = "wasm32")]
#![cfg_attr(target_arch = "wasm32", no_std)]

use florn_guest_market::{ActorId, Agent, MarketData, OrderKind, Session, Side};

florn_guest_market::agent! {
    agent: Follower,
    kind: "trend-follower",
    description: "Buys after n rising last prices in a row and sells after n falling, at market",
    params: [
        (n, "n", u64, false, default = 3),
        (size, "size", u64, false, default = 1),
    ],
    telemetry: [
        (1, "signal", Signal, [(direction, "direction", s64), (position, "position", s64)]),
    ],
    resources: [("memory", "1MiB")]
}

struct Follower {
    n: u64,
    size: u64,
    last: Option<i64>,
    rising: u64,
    falling: u64,
}

impl Agent for Follower {
    fn init(_: ActorId, config: &[u8]) -> Self {
        let c = Config::decode(config);
        Self {
            n: c.n,
            size: c.size,
            last: None,
            rising: 0,
            falling: 0,
        }
    }

    fn on_market_data(&mut self, session: &mut Session, m: &MarketData) {
        let Some(last) = m.last else { return };
        match self.last {
            Some(before) if last.price > before => {
                self.rising += 1;
                self.falling = 0;
            }
            Some(before) if last.price < before => {
                self.falling += 1;
                self.rising = 0;
            }
            _ => {}
        }
        self.last = Some(last.price);
        let side = if self.rising >= self.n {
            self.rising = 0;
            Side::Buy
        } else if self.falling >= self.n {
            self.falling = 0;
            Side::Sell
        } else {
            return;
        };
        if session
            .send_order(side, OrderKind::Market, self.size)
            .is_ok()
        {
            Signal {
                direction: if side == Side::Buy { 1 } else { -1 },
                position: session.position(),
            }
            .report();
        }
    }
}
