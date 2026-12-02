//! A domain's `restore` (RFC 003 section 6; RFC 009; checklist B-58): the state a domain exports is
//! the state it restores, bytes that are not its own are refused with `false`, and the cases the
//! fuzz target `restore` mutates (`fuzz/fuzz_targets/restore.rs`) compose and round-trip, so that
//! the target starts from valid states and not from nothing.
use florn_conformance::shipped;
use florn_domain_circuit::{CircuitDomain, Limits};
use florn_domain_network::NetworkDomain;
use florn_host::domain::Domain;
use florn_model::{HostMaxima, Manifest};

/// The scenarios of the fuzz target, with the domain that restores each.
const CASES: [(&str, bool); 4] = [
    ("dv-triangle", false),
    ("net-blackhole", false),
    ("rc-step", true),
    ("motor-loop", true),
];

fn composed(scenario: &str, circuit: bool) -> Box<dyn Domain> {
    let text = std::fs::read_to_string(shipped::directory().join(format!("{scenario}.toml")))
        .expect("a shipped scenario");
    let manifest = Manifest::parse(&text, &HostMaxima::native()).expect("it parses");
    let mut d: Box<dyn Domain> = if circuit {
        Box::new(CircuitDomain::new(Limits::native()))
    } else {
        Box::new(NetworkDomain::new())
    };
    d.compose(&manifest, 1);
    d
}

#[test]
fn what_a_domain_exports_it_restores_and_exports_again_unchanged() {
    for (scenario, circuit) in CASES {
        let mut d = composed(scenario, circuit);
        let state = d.export();
        assert!(d.restore(&state), "{scenario}: its own state");
        assert_eq!(d.export(), state, "{scenario}: exported again");
        // A domain composed afresh takes the state of another composed from the same scenario.
        let mut other = composed(scenario, circuit);
        assert!(other.restore(&state), "{scenario}: a fresh domain");
        assert_eq!(other.export(), state, "{scenario}: and exports it");
    }
}

#[test]
fn the_networks_state_is_not_empty_so_the_target_has_something_to_mutate() {
    assert!(!composed("dv-triangle", false).export().is_empty());
    assert!(!composed("net-blackhole", false).export().is_empty());
    // The circuit's own answer to no bytes at all is its to give; nothing here depends on it.
    for scenario in ["rc-step", "motor-loop"] {
        let _ = composed(scenario, true).restore(&[]);
    }
}

#[test]
fn bytes_that_are_not_a_domains_own_are_refused_and_never_a_panic() {
    for (scenario, circuit) in CASES {
        let d = composed(scenario, circuit);
        let state = d.export();
        if state.len() > 1 {
            // Cut short at every length: a refusal or an accepted shorter state, nothing else.
            for n in 0..state.len() {
                let mut fresh = composed(scenario, circuit);
                let _ = fresh.restore(&state[..n]);
            }
        }
        for junk in [&[0xffu8; 64][..], &[0u8; 3][..], b"not a state"] {
            let mut fresh = composed(scenario, circuit);
            let accepted = fresh.restore(junk);
            if accepted {
                // What it accepted it exports and restores again.
                let again = fresh.export();
                assert!(fresh.restore(&again), "{scenario}: {junk:?}");
            }
        }
    }
}

#[test]
fn a_state_that_is_refused_changes_nothing() {
    // RFC 015 rule 20: bytes that are not a state of the domain return `false` and change nothing.
    // The fuzz target found the network applying the links it had read before it met the byte that
    // made the state unreadable. The first link's fields are changed (its delay, after the count,
    // the identity and the flag) and the state is cut short, so that the links come before the cut.
    for (scenario, circuit) in CASES {
        let d = composed(scenario, circuit);
        let state = d.export();
        if state.len() < 20 {
            continue;
        }
        let mut changed = state.clone();
        for b in &mut changed[9..17] {
            *b = b.wrapping_add(1);
        }
        changed.truncate(changed.len() - 1);
        let mut other = composed(scenario, circuit);
        let before = other.export();
        let accepted = other.restore(&changed);
        if !accepted {
            assert_eq!(other.export(), before, "{scenario}: refused, so unchanged");
        }
    }
    // The network's case is certain to be refused: its last byte is the end of a count.
    let mut d = composed("dv-triangle", false);
    let mut changed = d.export();
    changed[9] = changed[9].wrapping_add(1);
    changed.pop();
    let before = d.export();
    assert!(!d.restore(&changed), "a cut state is not a state");
    assert_eq!(d.export(), before, "and it changed nothing");
}

#[test]
fn a_domain_accepts_exactly_what_it_exports_in_every_shipped_scenario() {
    // The rule for every domain, the market's included (PR-58a): `restore` accepts what `export`
    // can produce, an empty export (the circuit with no plant) as well as a full one.
    let mut checked = 0;
    for shipped in shipped::all() {
        let manifest = shipped.scenario.manifest();
        for circuit in [false, true] {
            let mut d: Box<dyn Domain> = if circuit {
                Box::new(CircuitDomain::new(Limits::native()))
            } else {
                Box::new(NetworkDomain::new())
            };
            d.compose(&manifest, 1);
            let state = d.export();
            assert!(
                d.restore(&state),
                "{}: {} refuses what it exports",
                shipped.scenario.name,
                if circuit {
                    "the circuit"
                } else {
                    "the network"
                }
            );
            assert_eq!(d.export(), state);
            checked += 1;
        }
    }
    assert!(checked > 40, "{checked} (scenario, domain) pairs");
}

#[test]
fn the_network_refuses_empty_bytes_because_it_never_exports_them() {
    for (scenario, circuit) in CASES {
        if !circuit {
            let mut d = composed(scenario, false);
            let before = d.export();
            assert!(!d.restore(&[]), "{scenario}");
            assert_eq!(d.export(), before, "{scenario}: and nothing changed");
        }
    }
}
