//! The agent of malformed messages (RFC 015 rule 14): every `period` ticks it sends the next form
//! of rule 12 that is not a message of the contract, and counts the venue's refusals. The forms,
//! in order: a layout of 2; a header byte that is not zero; an unknown kind; an order of 39 bytes
//! and one of 41; a side of 3; a type of 3; a market order with a price; a padding byte that is not
//! zero; a cancel of 17 bytes; one byte; an order of three bytes. Each is refused `malformed`.
// The example guests are WebAssembly modules; on another target the file is empty.
#![cfg(target_arch = "wasm32")]
#![cfg_attr(target_arch = "wasm32", no_std)]

extern crate alloc;

use alloc::vec::Vec;
use florn_guest_market::{ActorId, Agent, OrderKind, Rejected, Session, Side, TimerId};

florn_guest_market::agent! {
    agent: BadLayout,
    kind: "bad-layout",
    description: "Sends each malformed form of the message layout, one every period",
    params: [(period, "period", ticks, false, default = "1ms")],
    telemetry: [
        (1, "refused", Refused, [(count, "count", u64), (reason, "reason", u64)]),
    ],
    resources: [("memory", "1MiB"), ("pending-timers", 1)]
}

/// How many forms there are.
const FORMS: u64 = 12;

struct BadLayout {
    period: u64,
    /// The form sent next, from 1.
    next: u64,
    refused: u64,
}

impl BadLayout {
    fn form(&self, session: &mut Session) -> Vec<u8> {
        let order = |session: &mut Session, kind| {
            session
                .order_unchecked(Side::Buy, kind, 1)
                .encode()
                .to_vec()
        };
        let limit = OrderKind::Limit(10_000);
        match self.next {
            1 => {
                let mut b = order(session, limit);
                b[0] = 2;
                b
            }
            2 => {
                let mut b = order(session, limit);
                b[2] = 1;
                b
            }
            3 => {
                let mut b = order(session, limit);
                b[1] = 99;
                b
            }
            4 => {
                let mut b = order(session, limit);
                b.truncate(39);
                b
            }
            5 => {
                let mut b = order(session, limit);
                b.push(0);
                b
            }
            6 => {
                let mut b = order(session, limit);
                b[16] = 3;
                b
            }
            7 => {
                let mut b = order(session, limit);
                b[17] = 3;
                b
            }
            8 => {
                let mut b = order(session, OrderKind::Market);
                b[24] = 5;
                b
            }
            9 => {
                let mut b = order(session, limit);
                b[20] = 1;
                b
            }
            10 => {
                let mut b = session.cancel_unchecked(1).encode().to_vec();
                b.push(0);
                b
            }
            11 => alloc::vec![7],
            _ => alloc::vec![1, 1, 0],
        }
    }
}

impl Agent for BadLayout {
    fn init(_: ActorId, config: &[u8]) -> Self {
        let c = Config::decode(config);
        florn_guest::host::set_timer(0, c.period);
        Self {
            period: c.period,
            next: 1,
            refused: 0,
        }
    }

    fn on_timer(&mut self, session: &mut Session, _: TimerId) {
        if self.next > FORMS {
            return;
        }
        let bytes = self.form(session);
        florn_guest::host::send(session.port(), &bytes);
        self.next += 1;
        if self.next <= FORMS {
            florn_guest::host::set_timer(0, self.period);
        }
    }

    fn on_rejected(&mut self, _: &mut Session, m: &Rejected) {
        self.refused += 1;
        Refused {
            count: self.refused,
            reason: m.reason as u64,
        }
        .report();
    }
}
