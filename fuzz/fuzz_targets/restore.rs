//! A domain's `restore` (RFC 003 section 6; RFC 009): any bytes given to the network's, the
//! circuit's and the market's state, over a domain composed from a scenario. A refusal is `false`
//! and changes nothing (RFC 015 rule 20), never a panic, an allocation the bytes did not pay for or
//! a hang; and a state that is accepted exports again to a state that is accepted.
//!
//! The first byte chooses the scenario (its two low bits, or the market's when bit 3 is set) and
//! whether the rest is the state itself (bit 2 clear) or a patch over the domain's own exported
//! state (bit 2 set): pairs of an offset and a byte, so that a state with a valid shape is mutated
//! field by field. The market's domain is first driven through a book of resting orders, a trade, a lost
//! message and a flow's draws, so that there is a state to mutate.
#![no_main]
use florn_domain_market::wire::{Side, ToVenue};
use florn_host::Domain;
use florn_host::domain::BuiltinEvent;
use florn_kernel::{Instant, Quotas, Sink};
use florn_model::{HostMaxima, Manifest};
use libfuzzer_sys::fuzz_target;
use std::sync::OnceLock;

/// Whose state is restored.
#[derive(Clone, Copy)]
enum Domains {
    Network,
    Circuit,
    Market,
}

/// A market of a venue, two agents' sessions and a flow's, with a bound of two in flight on the
/// first so that a loss is easy to make.
const MARKET: &str = r#"florn = 1
name = "venue"
domains = ["core", "market"]

[time]
tick = "1ns"
end = "1000ns"

[order]
tie = "by-identity"

[seed]
root = 1

[market]
bar-span = "100ns"

[[market.instruments]]
id = 7
name = "ACME"
currency = "CR"
price-step = "0.01CR"
min-price = "0.01CR"
max-price = "1000.00CR"
model-price = "100.00CR"

[modules.a]
sha256 = "0000000000000000000000000000000000000000000000000000000000000000"
contract = "florn:market/agent@0.1.0"

[[actors]]
id = 1
name = "venue"
kind = "builtin"
builtin = "market/venue"
ports = [{ id = 0, name = "s0", type = "market/session" }, { id = 1, name = "s1", type = "market/session" }, { id = 2, name = "s2", type = "market/session" }]

[[actors]]
id = 2
name = "b"
kind = "module"
module = "a"
ports = [{ id = 0, name = "venue", type = "market/session" }]

[[actors]]
id = 3
name = "s"
kind = "module"
module = "a"
ports = [{ id = 0, name = "venue", type = "market/session" }]

[[actors]]
id = 4
name = "flow"
kind = "builtin"
builtin = "market/flow"
ports = [{ id = 0, name = "venue", type = "market/session" }]
[actors.config]
mean-gap = "10ns"
max-walk = 3

[[connections]]
id = 100
name = "b"
type = "market/session"
ports = ["venue.s0", "b.venue"]
[connections.attrs]
latency = "5ns"
max-in-flight = 2

[[connections]]
id = 101
name = "s"
type = "market/session"
ports = ["venue.s1", "s.venue"]
[connections.attrs]
latency = "5ns"

[[connections]]
id = 102
name = "flow"
type = "market/session"
ports = ["venue.s2", "flow.venue"]
[connections.attrs]
latency = "5ns"
"#;

/// The scenario, its text, and whose state it restores.
const CASES: [(&str, &str, Domains); 5] = [
    (
        "dv-triangle",
        include_str!("../../scenarios/dv-triangle.toml"),
        Domains::Network,
    ),
    (
        "net-blackhole",
        include_str!("../../scenarios/net-blackhole.toml"),
        Domains::Network,
    ),
    (
        "rc-step",
        include_str!("../../scenarios/rc-step.toml"),
        Domains::Circuit,
    ),
    (
        "motor-loop",
        include_str!("../../scenarios/motor-loop.toml"),
        Domains::Circuit,
    ),
    ("market", MARKET, Domains::Market),
];

fn manifests() -> &'static Vec<Manifest> {
    static M: OnceLock<Vec<Manifest>> = OnceLock::new();
    M.get_or_init(|| {
        CASES
            .iter()
            .map(|(name, text, _)| {
                Manifest::parse(text, &HostMaxima::native())
                    .unwrap_or_else(|_| panic!("the shipped scenario {name} parses"))
            })
            .collect()
    })
}

/// The market's domain after a little of a run: orders resting on both sides, one that trades,
/// sixteen sends of the first session and one more in the same instant (a loss), and three of the
/// flow's timers.
fn driven(d: &mut dyn Domain) {
    let mut sink = Sink::new(Quotas::default(), vec![0, 1, 2], vec![1, 2]);
    let mut venue = |d: &mut dyn Domain, port: u32, id: u64, side: Side, price: i64, quantity| {
        let order = ToVenue::Order {
            instrument: 7,
            client_id: id,
            side,
            price: Some(price),
            quantity,
        }
        .encode();
        let message = BuiltinEvent::Message {
            port,
            payload: &order,
        };
        d.builtin(1, "market/venue", &message, &mut sink);
    };
    venue(d, 0, 1, Side::Buy, 9_990, 3);
    venue(d, 0, 2, Side::Buy, 9_980, 2);
    venue(d, 1, 1, Side::Sell, 10_010, 4);
    venue(d, 1, 2, Side::Sell, 10_020, 1);
    venue(d, 1, 3, Side::Sell, 9_990, 1);
    let now = Instant {
        tick: 3,
        microstep: 0,
    };
    for _ in 0..3 {
        d.builtin(
            4,
            "market/flow",
            &BuiltinEvent::Timer { timer: 1 },
            &mut sink,
        );
    }
    for seq in 0..17 {
        d.deliver(now, 2, seq, 0, &[0; 40], &Default::default());
    }
}

fn composed(case: usize) -> Box<dyn Domain> {
    let mut d: Box<dyn Domain> = match CASES[case].2 {
        Domains::Circuit => Box::new(florn_domain_circuit::CircuitDomain::new(
            florn_domain_circuit::Limits::native(),
        )),
        Domains::Network => Box::new(florn_domain_network::NetworkDomain::new()),
        Domains::Market => Box::new(florn_domain_market::MarketDomain::new(Vec::new())),
    };
    d.compose(&manifests()[case], 1);
    if matches!(CASES[case].2, Domains::Market) {
        driven(d.as_mut());
    }
    d
}

/// `base` with the patches of `rest` laid over it: an offset (two bytes) and a value, an offset
/// past the end appending.
fn patched(base: &[u8], rest: &[u8]) -> Vec<u8> {
    let mut v = base.to_vec();
    for p in rest.chunks_exact(3) {
        let at = usize::from(u16::from_le_bytes([p[0], p[1]]));
        if at < v.len() {
            v[at] = p[2];
        } else if v.len() < 1 << 16 {
            v.push(p[2]);
        }
    }
    v
}

fuzz_target!(|data: &[u8]| {
    let Some((&mode, rest)) = data.split_first() else {
        return;
    };
    let case = if mode & 8 != 0 {
        4
    } else {
        usize::from(mode & 3)
    };
    let mut d = composed(case);
    let bytes = if mode & 4 == 0 {
        rest.to_vec()
    } else {
        patched(&d.export(), rest)
    };
    let before = d.export();
    if d.restore(&bytes) {
        let again = d.export();
        assert!(
            d.restore(&again),
            "{}: a state it accepted exports a state it refuses",
            CASES[case].0
        );
    } else {
        // RFC 015 rule 20: bytes that are not a state of the domain return `false` and change
        // nothing.
        assert_eq!(
            d.export(),
            before,
            "{}: a refused state changed the domain",
            CASES[case].0
        );
    }
});
