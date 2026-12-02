//! A domain's `restore` (RFC 003 section 6; RFC 009): any bytes given to the network's and the
//! circuit's state, over a domain composed from a shipped scenario. A refusal is `false` and changes
//! nothing (RFC 015 rule 20), never a panic, an allocation the bytes did not pay for or a hang; and a
//! state that is accepted exports again to a state that is accepted. The market's case joins in PR-68 (RFC 015 rule 20).
//!
//! The first byte chooses the scenario (its two low bits) and whether the rest is the state itself
//! (bit 2 clear) or a patch over the domain's own exported state (bit 2 set): pairs of an offset
//! and a byte, so that a state with a valid shape is mutated field by field.
#![no_main]
use florn_host::Domain;
use florn_model::{HostMaxima, Manifest};
use libfuzzer_sys::fuzz_target;
use std::sync::OnceLock;

/// The scenario, its text, and whether the circuit domain (and not the network's) restores it.
const CASES: [(&str, &str, bool); 4] = [
    (
        "dv-triangle",
        include_str!("../../scenarios/dv-triangle.toml"),
        false,
    ),
    (
        "net-blackhole",
        include_str!("../../scenarios/net-blackhole.toml"),
        false,
    ),
    (
        "rc-step",
        include_str!("../../scenarios/rc-step.toml"),
        true,
    ),
    (
        "motor-loop",
        include_str!("../../scenarios/motor-loop.toml"),
        true,
    ),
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

fn composed(case: usize) -> Box<dyn Domain> {
    let mut d: Box<dyn Domain> = if CASES[case].2 {
        Box::new(florn_domain_circuit::CircuitDomain::new(
            florn_domain_circuit::Limits::native(),
        ))
    } else {
        Box::new(florn_domain_network::NetworkDomain::new())
    };
    d.compose(&manifests()[case], 1);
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
    let case = usize::from(mode & 3);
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
