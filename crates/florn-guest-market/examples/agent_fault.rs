//! The faulting agent (RFC 015 rule 15, `agent-fault`): at `start` it rests a bid and an ask, far
//! from the market, and `after` ticks later it traps. The venue marks its session faulted at
//! once, cancels what it left with the reason `faulted`, and, under the policy `drop`, the run
//! goes on; under `stop-run` it ends with `actor-fault` (RFC 001 rule 26).
// The example guests are WebAssembly modules; on another target the file is empty.
#![cfg(target_arch = "wasm32")]
#![cfg_attr(target_arch = "wasm32", no_std)]

use florn_guest_market::{ActorId, Agent, OrderKind, Session, Side, TimerId};

florn_guest_market::agent! {
    agent: Faulter,
    kind: "agent-fault",
    description: "Rests a bid and an ask, then traps",
    params: [
        (start, "start", ticks, false, default = "10ms"),
        (after, "after", ticks, false, default = "10ms"),
        (bid, "bid", u64, false, default = 9000),
        (ask, "ask", u64, false, default = 11000),
        (size, "size", u64, false, default = 3),
    ],
    telemetry: [],
    resources: [("memory", "1MiB"), ("pending-timers", 2)]
}

struct Faulter {
    after: u64,
    bid: i64,
    ask: i64,
    size: u64,
}

impl Agent for Faulter {
    fn init(_: ActorId, config: &[u8]) -> Self {
        let c = Config::decode(config);
        florn_guest::host::set_timer(0, c.start);
        Self {
            after: c.after,
            bid: c.bid as i64,
            ask: c.ask as i64,
            size: c.size,
        }
    }

    fn on_timer(&mut self, session: &mut Session, timer: TimerId) {
        if timer == 0 {
            let _ = session.send_order(Side::Buy, OrderKind::Limit(self.bid), self.size);
            let _ = session.send_order(Side::Sell, OrderKind::Limit(self.ask), self.size);
            florn_guest::host::set_timer(1, self.after);
        } else {
            florn_guest::actor::trap();
        }
    }
}
