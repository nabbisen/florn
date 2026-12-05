//! The smallest agent: it sends nothing and reports what the venue tells it. The kit uses it to
//! see that an agent's module is admitted and that the venue's messages reach the agent.
// The example guests are WebAssembly modules; on another target the file is empty.
#![cfg(target_arch = "wasm32")]
#![cfg_attr(target_arch = "wasm32", no_std)]

use florn_guest_market::{ActorId, Agent, InstrumentInfo, MarketData, Session};

florn_guest_market::agent! {
    agent: Listener,
    kind: "market-listener",
    description: "Sends nothing; reports the instrument and the market data it is told",
    params: [(floor, "floor", integer, false, default = "0CR", unit = "0.01CR")],
    telemetry: [
        (1, "instrument", Told, [(min, "min-price", s64), (max, "max-price", s64)]),
        (2, "data", Seen, [(bid, "bid", s64), (halted, "halted", bool)]),
    ],
    resources: [("memory", "1MiB")]
}

struct Listener;

impl Agent for Listener {
    fn init(_: ActorId, config: &[u8]) -> Self {
        let _ = Config::decode(config).floor;
        Self
    }

    fn on_instrument(&mut self, _: &mut Session, m: &InstrumentInfo) {
        Told {
            min: m.min_price,
            max: m.max_price,
        }
        .report();
    }

    fn on_market_data(&mut self, _: &mut Session, m: &MarketData) {
        Seen {
            bid: m.bid.map_or(0, |l| l.price),
            halted: m.halted,
        }
        .report();
    }
}
