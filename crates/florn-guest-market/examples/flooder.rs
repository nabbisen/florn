//! The flooder (RFC 015 rule 14): in each activation, on its timer and on every message, it sends
//! `max-in-flight` + 100 market orders without the library's check. The venue takes what the
//! throttle allows and the rest is not sent (RFC 016 rule 3): the agent stays alive and the run
//! reaches its end. The count of an activation stays under the core's 1,000 effects.
// The example guests are WebAssembly modules; on another target the file is empty.
#![cfg(target_arch = "wasm32")]
#![cfg_attr(target_arch = "wasm32", no_std)]

use florn_guest_market::{
    ActorId, Agent, Cancelled, Filled, InstrumentInfo, MarketData, OrderKind, Rejected, Rested,
    Session, Side, Throttled, TimerId,
};

florn_guest_market::agent! {
    agent: Flooder,
    kind: "flooder",
    description: "Sends max-in-flight + 100 orders at every activation, past the throttle",
    params: [
        (period, "period", ticks, false, default = "1ms"),
        (size, "size", u64, false, default = 1),
    ],
    telemetry: [
        (1, "throttled", Told, [(dropped, "dropped", u64), (total, "total", u64)]),
    ],
    resources: [("memory", "1MiB"), ("pending-timers", 1)]
}

struct Flooder {
    period: u64,
    size: u64,
}

impl Flooder {
    fn flood(&self, session: &mut Session) {
        // Under the 1,000 effects of an activation, with the timer's.
        let count = session.info().map_or(16, |i| i.max_in_flight).min(890) + 100;
        for i in 0..count {
            let side = if i % 2 == 0 { Side::Buy } else { Side::Sell };
            session.send_order_unchecked(side, OrderKind::Market, self.size);
        }
    }
}

impl Agent for Flooder {
    fn init(_: ActorId, config: &[u8]) -> Self {
        let c = Config::decode(config);
        florn_guest::host::set_timer(0, c.period);
        Self {
            period: c.period,
            size: c.size,
        }
    }

    fn on_instrument(&mut self, session: &mut Session, _: &InstrumentInfo) {
        self.flood(session);
    }
    fn on_market_data(&mut self, session: &mut Session, _: &MarketData) {
        self.flood(session);
    }
    fn on_filled(&mut self, session: &mut Session, _: &Filled) {
        self.flood(session);
    }
    fn on_rested(&mut self, session: &mut Session, _: &Rested) {
        self.flood(session);
    }
    fn on_cancelled(&mut self, session: &mut Session, _: &Cancelled) {
        self.flood(session);
    }
    fn on_rejected(&mut self, session: &mut Session, _: &Rejected) {
        self.flood(session);
    }
    fn on_throttled(&mut self, session: &mut Session, m: &Throttled) {
        Told {
            dropped: m.dropped,
            total: m.total,
        }
        .report();
        self.flood(session);
    }
    fn on_timer(&mut self, session: &mut Session, _: TimerId) {
        self.flood(session);
        florn_guest::host::set_timer(0, self.period);
    }
}
