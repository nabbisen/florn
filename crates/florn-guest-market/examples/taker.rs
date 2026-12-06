//! The taker (RFC 015 rule 14): every `period` ticks it sends a market order of `size` lots, on
//! the side its random stream says. The stream is the guest's own, drawn from the run's seed
//! (RFC 001 rule 31), so a run repeats and another seed trades differently.
// The example guests are WebAssembly modules; on another target the file is empty.
#![cfg(target_arch = "wasm32")]
#![cfg_attr(target_arch = "wasm32", no_std)]

use florn_guest_market::{ActorId, Agent, OrderKind, Session, Side, TimerId};

florn_guest_market::agent! {
    agent: Taker,
    kind: "taker",
    description: "Sends a market order every period, on the side its random stream says",
    params: [
        (period, "period", ticks, false, default = "10ms"),
        (size, "size", u64, false, default = 1),
    ],
    telemetry: [
        (1, "order", Taken, [(client_id, "client-id", u64), (buy, "buy", bool)]),
    ],
    resources: [("memory", "1MiB"), ("pending-timers", 1)]
}

struct Taker {
    period: u64,
    size: u64,
    random: florn_guest::Random,
}

impl Agent for Taker {
    fn init(_: ActorId, config: &[u8]) -> Self {
        let c = Config::decode(config);
        florn_guest::host::set_timer(0, c.period);
        Self {
            period: c.period,
            size: c.size,
            random: florn_guest::Random::host(),
        }
    }

    fn on_timer(&mut self, session: &mut Session, _: TimerId) {
        // The side is drawn at every timer, whether the order can be sent or not.
        let side = if self.random.below(2) == 0 {
            Side::Buy
        } else {
            Side::Sell
        };
        if let Ok(client_id) = session.send_order(side, OrderKind::Market, self.size) {
            Taken {
                client_id,
                buy: side == Side::Buy,
            }
            .report();
        }
        florn_guest::host::set_timer(0, self.period);
    }
}
