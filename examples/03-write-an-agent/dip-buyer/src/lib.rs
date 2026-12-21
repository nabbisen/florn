//! The dip buyer: a small market agent. It watches the last trade price, which it
//! hears a latency late, and buys `size` lots at market when the price is at or below
//! `buy-below`, and sells `size` lots when it is at or above `sell-above`, never able to hold
//! more than `limit` lots either way: it counts the orders it has sent that are not yet filled
//! (`worst_position`), not only the fills it has had (`position`). Prices are counts of price
//! steps (9990 is 99.90 at a step of 0.01). Every trade it sends it reports, with the price it
//! saw and its position as its fills have made it (`filled-position`).
//
// The module is WebAssembly; on another target this file is empty, so that `cargo build` and
// `cargo test` of the crate on your own computer do nothing.
#![cfg(target_arch = "wasm32")]
#![cfg_attr(target_arch = "wasm32", no_std)]

use florn_guest_market::{ActorId, Agent, MarketData, OrderKind, Session, Side};

florn_guest_market::agent! {
    agent: DipBuyer,
    kind: "dip-buyer",
    description: "Buys at market when the last price is at or below buy-below, sells when at or above sell-above",
    params: [
        (buy_below, "buy-below", u64, false, default = 9990),
        (sell_above, "sell-above", u64, false, default = 10010),
        (size, "size", u64, false, default = 1),
        (limit, "limit", u64, false, default = 20),
    ],
    telemetry: [
        (1, "trade", Traded, [(buy, "buy", bool), (price, "price", s64), (filled_position, "filled-position", s64)]),
    ],
    resources: [("memory", "1MiB")]
}

struct DipBuyer {
    buy_below: i64,
    sell_above: i64,
    size: u64,
    limit: i64,
}

impl Agent for DipBuyer {
    fn init(_: ActorId, config: &[u8]) -> Self {
        let c = Config::decode(config);
        Self {
            buy_below: c.buy_below as i64,
            sell_above: c.sell_above as i64,
            size: c.size,
            limit: c.limit as i64,
        }
    }

    fn on_market_data(&mut self, session: &mut Session, m: &MarketData) {
        let Some(last) = m.last else { return };
        // Where the agent could end if everything it has sent, and what rests on the book, filled
        // whole: `position()` has only the fills, and an order on its way is not in it yet.
        let (lowest, highest) = session.worst_position();
        let size = self.size as i64;
        let side = if last.price <= self.buy_below && highest + size <= self.limit {
            Side::Buy
        } else if last.price >= self.sell_above && lowest - size >= -self.limit {
            Side::Sell
        } else {
            return;
        };
        // The session checks the order against the venue's limits before it is sent.
        if session.send_order(side, OrderKind::Market, self.size).is_ok() {
            Traded {
                buy: side == Side::Buy,
                price: last.price,
                filled_position: session.position(),
            }
            .report();
        }
    }
}
