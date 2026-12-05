//! An agent that does what its scenario tells it, for the kit's cases of the venue: it sends
//! orders at set ticks, may answer each `market-data`, may trap, and reports every message it is
//! told as hexadecimal text on its channel 1. It is no example of how to trade.
//!
//! `script` is a list of steps, `tick:step`, separated by `;`, in the order of their ticks.
//! `react` is a list of steps without ticks, done on every `market-data`. A step is one of:
//!
//! - `B,price,quantity` or `S,price,quantity`: a limit order; the price `m` for a market order.
//! - `C,id`: cancel the order with that `client-id`.
//! - `F,count,price,quantity`: `count` buy orders at once.
//! - `X`: a malformed order, one whose layout is not 1.
//! - `T`: trap.
//!
//! The orders take the `client-id`s 1, 2, 3 and so on. `trap-init` traps in `init`.
// The example guests are WebAssembly modules; on another target the file is empty.
#![cfg(target_arch = "wasm32")]
#![cfg_attr(target_arch = "wasm32", no_std)]

extern crate alloc;

use alloc::string::String;
use alloc::vec::Vec;

use florn_guest::{ActorId, Port, PortId, TimerId, host};
use florn_guest_market::{Cancel, Order, OrderKind, Side};

/// The one instrument of the kit's scenarios.
const INSTRUMENT: u32 = 7;

florn_guest::declare! {
    world: "florn:market/agent@0.1.0",
    kind: "market-script",
    description: "Sends what its scenario lists and reports what it is told",
    ports: [("venue", "market/session", 1, 1)],
    params: [
        (script, "script", text, false, default = ""),
        (react, "react", text, false, default = ""),
        (trap_init, "trap-init", bool, false, default = false),
    ],
    telemetry: [(1, "told", Told, [(hex, "hex", text)])],
    resources: [("memory", "1MiB"), ("pending-timers", 1)],
    tables: [("market", [("kind", "agent")])],
}

struct Script {
    session: PortId,
    /// The steps not yet done, with their ticks.
    steps: Vec<(u64, String)>,
    done: usize,
    react: String,
    last_id: u64,
}

fn number(text: Option<&str>) -> u64 {
    match text.and_then(|t| t.parse().ok()) {
        Some(n) => n,
        None => florn_guest::actor::trap(),
    }
}

impl Script {
    fn order(&mut self, side: Side, price: Option<&str>, quantity: u64) {
        self.last_id += 1;
        let kind = match price {
            Some("m") => OrderKind::Market,
            other => OrderKind::Limit(number(other) as i64),
        };
        let order = Order {
            instrument: INSTRUMENT,
            client_id: self.last_id,
            side,
            kind,
            quantity,
        };
        order.send(self.session);
    }

    fn step(&mut self, step: &str) {
        let mut words = step.split(',');
        match words.next() {
            Some("B") => {
                let (price, quantity) = (words.next(), number(words.next()));
                self.order(Side::Buy, price, quantity);
            }
            Some("S") => {
                let (price, quantity) = (words.next(), number(words.next()));
                self.order(Side::Sell, price, quantity);
            }
            Some("F") => {
                let count = number(words.next());
                let (price, quantity) = (words.next(), number(words.next()));
                for _ in 0..count {
                    self.order(Side::Buy, price, quantity);
                }
            }
            Some("C") => Cancel {
                instrument: INSTRUMENT,
                client_id: number(words.next()),
            }
            .send(self.session),
            Some("X") => {
                self.last_id += 1;
                let order = Order {
                    instrument: INSTRUMENT,
                    client_id: self.last_id,
                    side: Side::Buy,
                    kind: OrderKind::Market,
                    quantity: 1,
                };
                let mut bytes = order.encode();
                bytes[0] = 2;
                host::send(self.session, &bytes);
            }
            _ => florn_guest::actor::trap(),
        }
    }

    /// Set the timer for the next step's tick.
    fn wait(&self) {
        if let Some((tick, _)) = self.steps.get(self.done) {
            host::set_timer(0, tick.saturating_sub(florn_guest::now()));
        }
    }
}

impl florn_guest::Actor for Script {
    fn init(_: ActorId, ports: &[Port], config: &[u8]) -> Self {
        let config = Config::decode(config);
        if config.trap_init {
            florn_guest::actor::trap();
        }
        let steps = config
            .script
            .split(';')
            .filter(|s| !s.is_empty())
            .map(|s| match s.split_once(':') {
                Some((tick, step)) => (number(Some(tick)), String::from(step)),
                None => florn_guest::actor::trap(),
            })
            .collect();
        let session = match ports.first() {
            Some(p) => p.id,
            None => florn_guest::actor::trap(),
        };
        let script = Self {
            session,
            steps,
            done: 0,
            react: config.react,
            last_id: 0,
        };
        script.wait();
        script
    }

    fn on_message(&mut self, _: PortId, payload: &[u8]) {
        let mut hex = String::new();
        for b in payload {
            for digit in [b >> 4, b & 15] {
                hex.extend(core::char::from_digit(u32::from(digit), 16));
            }
        }
        Told { hex }.report();
        // Kind 21 is `market-data`.
        if payload.get(1) == Some(&21) {
            let react = self.react.clone();
            for step in react.split(';').filter(|s| !s.is_empty()) {
                self.step(step);
            }
        }
    }

    fn on_timer(&mut self, _: TimerId) {
        let now = florn_guest::now();
        // Every step of this tick, in the order written.
        while let Some((tick, step)) = self.steps.get(self.done) {
            if *tick != now {
                break;
            }
            let step = step.clone();
            self.done += 1;
            self.step(&step);
        }
        self.wait();
    }
}

florn_guest::actor!(Script);
