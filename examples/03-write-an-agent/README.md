# 3. Write an agent

You will write a market agent of your own as a small crate, build it as a WebAssembly module, admit it, put it in a scenario beside the market's venue, and see it trade. It is a model of a market, not a real one: the prices are in an invented currency, and what the agent does here says nothing about any real price.

Open a terminal in this folder (`examples/03-write-an-agent`). You need Rust and the target (`rustup target add wasm32-unknown-unknown`).

## The crate

`dip-buyer/` is a crate of its own (`dip-buyer/Cargo.toml`, `dip-buyer/src/lib.rs`): a `cdylib` that depends on the two guest libraries, `florn-guest` and `florn-guest-market`. The dependencies are written as crates.io names, first published with release 0.5.0:

```toml
florn-guest = "0.5.0"
florn-guest-market = "0.5.0"
```

In a checkout of the repository you can point them at the crates beside it instead (`florn-guest = { path = "../../../crates/florn-guest" }`, and the same for `florn-guest-market`); the repository's check of this example does that. The `[workspace]` table at the end of the file keeps the crate its own workspace.

The whole agent is `src/lib.rs`:

```rust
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
```

Read it from the top. **`agent!`** declares the module: its `kind`, the **parameters** a scenario may set (each with a name, a type, and a default), the **telemetry** it reports (one channel, `trade`, whose fields are whole numbers and a boolean: a market's numbers are exact), and what it needs of the Host. **`init`** receives the parameters, already read into `Config`. **`on_market_data`** is called when the venue sends the state of the market; the agent decides, and sends. **`session.send_order`** checks the order against the venue's limits first and sends it only if it passes. Prices are whole counts of the price step. **Which position does it test?** Not `session.position()`, which holds only what the agent's **fills** have brought it to: an order on its way (the venue has not answered yet, and the answer takes a latency to arrive) is not in it, so an agent that tested it could send again on the same position and end above its limit. It tests **`session.worst_position()`**, the lowest and the highest position it could reach if everything it has sent or has resting filled whole, and sends a buy only if the highest plus `size` is at most `limit` (a sell, if the lowest less `size` is at least `-limit`). The `trade` report says which number it gives: `filled-position` is the position its fills have made, before this order. In the run below the agent buys five orders of two and stops at 10, never above its limit: from the run's records, the highest position it reached is 10 and the lowest 0. The module has no loop, no clock, no random number of its own: everything it does is an answer to something that was sent to it, which is why a run repeats exactly.

## Build, admit, run

```sh
cargo build --release --target wasm32-unknown-unknown --manifest-path dip-buyer/Cargo.toml
florn admit dip-buyer/target/wasm32-unknown-unknown/release/dip_buyer.wasm
sed "s/PUT-THE-MODULES-HASH-HERE/$(florn admit dip-buyer/target/wasm32-unknown-unknown/release/dip_buyer.wasm | sed -n 's/^source = //p')/" market-dip.toml > my-market-dip.toml
florn run my-market-dip.toml --module dip-buyer/target/wasm32-unknown-unknown/release/dip_buyer.wasm --seed 1 | grep -E '^(handled|records|ended)'
sed 's/buy-below = 9995/buy-below = 0/; s/sell-above = 10005/sell-above = 999999/' my-market-dip.toml > my-market-quiet.toml
florn run my-market-quiet.toml --module dip-buyer/target/wasm32-unknown-unknown/release/dip_buyer.wasm --seed 1 | grep -E '^(handled|records|ended)'
```

1. **Build** the crate for WebAssembly. The module is `dip-buyer/target/wasm32-unknown-unknown/release/dip_buyer.wasm`.
2. **Admit** it: the runner checks the module the way the Host would, and prints what it learnt from the manifest: the contract (`florn:market/agent@0.1.0`), the kind, the port, the parameters with their defaults, the telemetry channel, and two hashes. **`source`** is the hash of your module's bytes: the scenario names the module by it. (Yours differs from anyone else's, and from mine: the same source can build to other bytes on another computer, or with another Rust, because a build records things about where and with what it was made. That is why this example compares what the run does and not its hashes.)
3. **Put the hash in a scenario.** `market-dip.toml` is the market's venue and its flow with one actor, `dip`, of your module, and a placeholder line `sha256 = "PUT-THE-MODULES-HASH-HERE"`. The `sed` command writes `my-market-dip.toml` with your hash in its place.
4. **Run it**, giving the runner the module with `--module`. The scenario sets `buy-below = 9995` and `sell-above = 10005` (99.95 and 100.05 at a price step of 0.01) and `limit = 10` lots.
5. **Run it again with an agent that never trades:** the same scenario with `buy-below = 0` and `sell-above = 999999`. Compare `handled`, the number of events the Host handled: **the run with the agent handled 25 more**: the agent's five orders and what each one sets going. The flow and the seed are the same, but the agent's trades change the book that the flow's orders then meet, so the prices differ from its first trade on: it is the same start of a market, not the same market.

## Try

- Make the agent trade more or less: edit `buy-below`, `sell-above`, `size` or `limit` in `my-market-dip.toml` and run again. You change the scenario, so the chain changes (example 2); `handled` tells you how much it did.
- Change the agent: edit `src/lib.rs`, build again, and run `florn admit` again. The `source` hash changes with the bytes, and the scenario must name the new one (the `sed` line does it again).
- Read [Writing an agent](https://github.com/nabbisen/florn/blob/main/docs/src/module-authors.md#writing-an-agent) for what a session knows, the order in which the venue answers, and the limits; and the market's chapter for the views of the application.

**Next:** [4. Go back and branch](../04-go-back-and-branch/README.md).
