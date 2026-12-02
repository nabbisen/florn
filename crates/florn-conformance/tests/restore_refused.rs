//! A refused restore leaves the run as it was (RFC 009 rule 7 and the refusal of a corrupt or
//! mismatched checkpoint; RFC 003 rule 22; RFC 015 rule 20; external design section 5; checklist
//! B-58a). An in-place restore of a checkpoint whose identity matches but whose domain state, or one
//! actor's state, is damaged returns the error **and** leaves the run's chain, instant and handled
//! count as they were, and the run then continues to the digest of one that was never touched.
use florn_conformance::circuit_scenarios::cps_loop;
use florn_conformance::host::{self, Host, options};
use florn_conformance::scenario::Scenario;
use florn_conformance::shipped;
use florn_host::{Advance, Checkpoint, HostError, Options};

fn quiet() -> Options {
    Options {
        checkpoint_interval: 0,
        checkpoint_memory: u64::MAX,
        ..options()
    }
}

/// Two runs of one scenario, advanced alike: the checkpoint is taken at `taken` handled events by
/// the first, and both go on to `later`, so that a restore would go back.
fn pair(s: &Scenario, taken: u64, later: u64) -> (Host, Host, Checkpoint) {
    let mut run = host::try_start(s, quiet()).unwrap();
    let mut control = host::try_start(s, quiet()).unwrap();
    while run.kernel().handled() < taken {
        run.advance(Advance::OneEvent);
        control.advance(Advance::OneEvent);
    }
    let checkpoint = run.checkpoint().expect("a checkpoint at the boundary");
    while run.kernel().handled() < later {
        run.advance(Advance::OneEvent);
        control.advance(Advance::OneEvent);
    }
    (run, control, checkpoint)
}

fn state_of(run: &Host) -> (String, florn_kernel::Instant, u64) {
    (run.chain_hex(), run.kernel().now(), run.kernel().handled())
}

/// The restore is refused, nothing of the run has changed, and the run goes on exactly as a run
/// that was never asked to restore does: event by event for a while, then to the end.
fn refused_and_untouched(mut run: Host, mut control: Host, damaged: &Checkpoint, what: &str) {
    let before = state_of(&run);
    assert_eq!(before, state_of(&control), "{what}: the pair began alike");
    let err = run.restore_in_place(damaged).expect_err(what);
    assert!(
        matches!(err, HostError::Malformed(_) | HostError::Engine(_)),
        "{what}: {err:?}"
    );
    assert_eq!(state_of(&run), before, "{what}: the run is as it was");
    for step in 0..60 {
        run.advance(Advance::OneEvent);
        control.advance(Advance::OneEvent);
        assert_eq!(state_of(&run), state_of(&control), "{what}: event {step}");
    }
    run.run_to_end();
    control.run_to_end();
    assert_eq!(
        state_of(&run),
        state_of(&control),
        "{what}: the same end as a run never touched"
    );
}

/// A state of the network that is not the one it has and that it accepts: the scenario has no link,
/// so its state is three empty counts (links, the down list, black holes), and this one holds one
/// black hole of 5 frames at actor 7.
fn another_network_state(current: &[u8]) -> Vec<u8> {
    assert_eq!(current, [0u8; 12], "no link, nothing down, no black hole");
    let mut v = vec![0u8; 8];
    v.extend_from_slice(&1u32.to_le_bytes());
    v.extend_from_slice(&7u32.to_le_bytes());
    v.extend_from_slice(&5u64.to_le_bytes());
    v
}

/// The highest-numbered actor of the checkpoint, so that every actor before it has been restored
/// when it is met.
fn last_actor(c: &Checkpoint) -> florn_kernel::Identity {
    *c.actors.keys().next_back().expect("a guest")
}

#[test]
fn a_damaged_actor_state_leaves_the_run_as_it_was() {
    let s = shipped::dv_triangle(200);
    let (run, control, mut c) = pair(&s, 40, 120);
    assert!(c.actors.len() >= 2, "an actor is restored before the last");
    let last = last_actor(&c);
    // A global the module does not have: found only when the state is written into the instance.
    c.actors.get_mut(&last).unwrap().globals.push((
        "no-such-global".into(),
        florn_admission::GlobalKind::I32,
        0,
    ));
    refused_and_untouched(
        run,
        control,
        &c,
        "an actor's state refused after others applied",
    );
}

#[test]
fn a_damaged_domain_state_leaves_the_run_as_it_was() {
    let s = shipped::dv_triangle(200);
    let (run, control, mut c) = pair(&s, 40, 120);
    let bytes = c.domains.get_mut("network").expect("the network's state");
    bytes.pop();
    refused_and_untouched(run, control, &c, "the network's state cut short");
}

#[test]
fn a_domain_state_refused_after_another_domain_applied_its_own_leaves_the_run_as_it_was() {
    // Both domains hold state in this scenario; the circuit's comes after the network's.
    let s = cps_loop();
    let (run, control, mut c) = pair(&s, 200, 600);
    assert!(c.domains.contains_key("network") && c.domains.contains_key("circuit"));
    // The network's state is another valid one (the same, but for a link's delay), so that it is
    // accepted and applied; the circuit's is cut short.
    let other = another_network_state(&c.domains["network"]);
    c.domains.insert("network".into(), other);
    c.domains.get_mut("circuit").unwrap().pop();
    refused_and_untouched(
        run,
        control,
        &c,
        "the circuit's state refused after the network's applied",
    );
}

#[test]
fn a_restore_that_is_accepted_still_goes_back() {
    // The same pair with nothing damaged: the restore is accepted and the run is then the control
    // at the checkpoint's instant, which both reach again with the same digest.
    let s = shipped::dv_triangle(200);
    let (mut run, mut control, c) = pair(&s, 40, 120);
    run.restore_in_place(&c).expect("a good checkpoint");
    assert_eq!(run.kernel().handled(), c.kernel.handled);
    run.run_to_end();
    control.run_to_end();
    assert_eq!(state_of(&run), state_of(&control));
}

#[test]
fn the_domains_restore_is_all_or_nothing_by_itself() {
    // `Composite::restore` does not rely on the Host to put the domains back: the network applies
    // its state, the circuit refuses its own, and the network is given back what it had.
    let s = cps_loop();
    let manifest = s.manifest();
    let domains = host::domains().instantiate(&manifest).expect("the domains");
    let mut world = florn_host::domain::Composite::new(&manifest, domains, 1).expect("composed");
    let order: Vec<&str> = world.domains().iter().map(|d| d.name()).collect();
    let before = world.export();
    assert!(before.contains_key("network") && before.contains_key("circuit"));
    assert!(
        order.iter().position(|n| *n == "network") < order.iter().position(|n| *n == "circuit"),
        "the network applies before the circuit refuses: {order:?}"
    );
    let mut states = before.clone();
    let other = another_network_state(&before["network"]);
    states.insert("network".into(), other);
    states.get_mut("circuit").unwrap().pop();
    // The network's changed state is one it accepts, and it differs from what it had.
    let mut alone = florn_domain_network::NetworkDomain::new();
    florn_host::domain::Domain::compose(&mut alone, &manifest, 1);
    assert!(florn_host::domain::Domain::restore(
        &mut alone,
        &states["network"]
    ));
    assert_ne!(
        florn_host::domain::Domain::export(&alone),
        before["network"]
    );
    assert!(!world.restore(&states), "refused");
    // Giving the network its own state back also takes away the black hole the other held: a
    // restore replaces what was counted since (before PR-58a it only added to it).
    assert_eq!(world.export(), before, "and every domain is as it was");
    assert!(world.restore(&before), "its own state is accepted");
}
