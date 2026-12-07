//! The market's checkpoint (RFC 015 rule 20; RFC 016 rule 16; RFC 009; checklist B-68):
//! hand-worked cases, written before the code. A checkpoint of a run in the middle restores, and
//! the run goes on to the digest of the run that was never stopped; a state that is not the
//! market's is refused and changes nothing. That the digest is the same in the other Host is
//! PR-70's case (RFC 015 rule 20, checklist B-70).

mod market_kit;

use florn_conformance::scenario::Scenario;
use florn_conformance::{host, shipped};
use florn_domain_market::MarketDomain;
use florn_host::{Advance, Checkpoint, Domain, Options, Run};
use market_kit::flow::{Params, alone};
use market_kit::*;

fn options() -> Options {
    Options {
        checkpoint_interval: 0,
        checkpoint_memory: u64::MAX,
        ..host::options()
    }
}

/// The checkpoint of a run stopped at `tick`, as a file would hold it.
fn taken(m: &Market, tick: u64) -> Checkpoint {
    let mut run = m.start_with(options());
    run.advance(Advance::ToTick(tick));
    assert!(
        run.request_checkpoint() || {
            run.advance(Advance::OneInstant);
            !run.kept().is_empty()
        },
        "a checkpoint at tick {tick}"
    );
    Checkpoint::decode_file(&run.kept().last().unwrap().checkpoint().encode(), u64::MAX)
        .expect("a checkpoint file")
}

/// A run continuing from a checkpoint.
fn resumed(m: &Market, c: &Checkpoint) -> host::Host {
    let s = m.scenario();
    Run::from_checkpoint(
        host::engine(),
        host::admission(),
        &mut florn_platform::FixedPlatform::default(),
        &host::domains(),
        s.manifest(),
        &s.modules(),
        c,
        options(),
    )
    .expect("restores")
}

/// A market with every part in use: two agents at two latencies, one of them over its bound in
/// flight, a flow that walks, a halt, bars of 25 ticks, and trades.
fn busy() -> Market {
    let mut m = market(vec![
        agent(
            "a",
            3,
            "10:F,4,9990,1;40:B,10005,2;70:S,10000,2;130:F,3,9990,1",
        )
        .attrs("max-in-flight = 2"),
        agent("b", 7, "12:S,10010,5;50:B,10020,4;60:S,10000,1;75:S,9980,6").react("B,9000,1"),
    ]);
    m.flow = true;
    m.end = 160;
    m.bar_span = 25;
    m.flow_config = Params {
        mean_gap: 6,
        max_offset: 4,
        max_size: 5,
        market_per_thousand: 200,
        max_walk: 4,
    }
    .text();
    m.changes = change(80, "trading", "state", "halted") + &change(95, "trading", "state", "open");
    m
}

/// A checkpoint at any point of the run restores in a Host that never saw the run before it, and
/// the run goes on to the digest of the run that was not stopped.
#[test]
fn a_market_restored_mid_run_goes_on_to_the_same_digest() {
    let m = busy();
    let whole = m.run();
    assert!(!trades(&whole).is_empty() && !bars(&whole).is_empty());
    assert!(!logged(&whole, "market.throttled").is_empty());
    for tick in [8, 20, 42, 81, 96, 131] {
        let mut run = resumed(&m, &taken(&m, tick));
        run.run_to_end();
        assert_eq!(run.chain_hex(), whole.chain_hex(), "restored at {tick}");
    }
}

/// The finding of the review of PR-67: a loss at tick 12 comes after the loss of tick 10 and
/// before the first notice, at 20. A checkpoint at 14 holds both instants, so the restored run
/// writes both notices, each with what its instant lost.
#[test]
fn a_checkpoint_between_the_second_loss_and_the_first_notice_keeps_both_notices() {
    let mut m = market(vec![
        agent("f", 5, "10:F,3,1,1;12:B,1,1").attrs("max-in-flight = 1"),
    ]);
    m.end = 60;
    let whole = m.run();
    let told_whole = told(&whole, 2);
    assert!(told_whole.contains(&(20, throttled(2, 2, 3, 3))));
    assert!(told_whole.contains(&(22, throttled(1, 4, 4, 3))));
    for tick in [11, 14, 19, 21] {
        let mut run = resumed(&m, &taken(&m, tick));
        run.run_to_end();
        let heard = told(&run, 2);
        for notice in [(20, throttled(2, 2, 3, 3)), (22, throttled(1, 4, 4, 3))] {
            assert_eq!(
                heard.contains(&notice),
                notice.0 > tick,
                "restored at {tick}: {notice:?} in {heard:?}"
            );
        }
        assert_eq!(run.chain_hex(), whole.chain_hex(), "restored at {tick}");
    }
}

/// A flow's stream is the domain's, not the kernel's: a checkpoint carries its count of draws,
/// and the restored flow sends what the model says it sends from there, numbered on.
#[test]
fn a_flow_restored_mid_run_draws_on_from_its_count() {
    let p = Params {
        market_per_thousand: 300,
        max_walk: 3,
        ..Params::plain(7)
    };
    let mut m = market(Vec::new());
    m.flow = true;
    m.end = 200;
    m.flow_config = p.text();
    let all = alone(1, 2, p, 200);
    let done = all.iter().filter(|a| a.tick <= 100).count();
    assert!(done > 5 && all.len() > done + 5);
    let mut run = resumed(&m, &taken(&m, 100));
    run.run_to_end();
    let sent: Vec<(u64, florn_domain_market::wire::ToVenue)> = host::sends(&run, 2)
        .into_iter()
        .map(|(at, _, b)| {
            (
                at.tick,
                florn_domain_market::wire::decode_to_venue(&b).unwrap(),
            )
        })
        .collect();
    let want: Vec<_> = all[done..]
        .iter()
        .enumerate()
        .map(|(i, a)| (a.tick, a.order((done + i) as u64 + 1)))
        .collect();
    assert_eq!(sent, want);
}

/// The domain a scenario composes, at its start.
fn composed(m: &Market) -> MarketDomain {
    let mut d = MarketDomain::new(Vec::new());
    d.compose(&m.scenario().manifest(), 1);
    d
}

/// The market's state in the middle of the busy run.
fn state() -> Vec<u8> {
    taken(&busy(), 90)
        .domains
        .get("market")
        .expect("the market's state")
        .clone()
}

/// A version byte first (RFC 015 rule 20); a state restores whole and exports as it was.
#[test]
fn a_state_restores_whole_and_exports_the_same_bytes() {
    let bytes = state();
    assert_eq!(bytes[0], 1, "the version");
    assert!(bytes.len() > 200, "{} bytes", bytes.len());
    let mut d = composed(&busy());
    assert!(d.restore(&bytes));
    assert_eq!(d.export(), bytes);
}

/// What is not a state of the market is refused and changes nothing: every shorter prefix, a
/// state with a byte more, the empty state, one of another scenario, and a version it does not
/// know.
#[test]
fn what_is_not_a_state_is_refused_and_changes_nothing() {
    let bytes = state();
    let mut d = composed(&busy());
    let before = d.export();
    for end in 0..bytes.len() {
        assert!(!d.restore(&bytes[..end]), "a prefix of {end} bytes");
        assert_eq!(d.export(), before, "a prefix of {end} bytes");
    }
    let mut longer = bytes.clone();
    longer.push(0);
    assert!(!d.restore(&longer));
    let mut other_version = bytes.clone();
    other_version[0] = 2;
    assert!(!d.restore(&other_version));
    assert_eq!(d.export(), before);
    // The state of a market of two sessions into one of three.
    let mut small = composed(&{
        let mut m = market(vec![agent("a", 3, "")]);
        m.end = 160;
        m
    });
    let small_before = small.export();
    assert!(!small.restore(&bytes));
    assert_eq!(small.export(), small_before);
}

/// Any one byte changed: the state is refused and nothing changes, or it is a state of the
/// market, which exports again to a state that is accepted (the fuzz target's property).
#[test]
fn a_state_with_one_byte_changed_is_refused_or_exports_again() {
    let bytes = state();
    let mut d = composed(&busy());
    let before = d.export();
    let (mut refused, mut accepted) = (0, 0);
    for at in 0..bytes.len() {
        for value in [0, 1, 2, 0xff, bytes[at] ^ 0x80] {
            if value == bytes[at] {
                continue;
            }
            let mut mutated = bytes.clone();
            mutated[at] = value;
            if d.restore(&mutated) {
                accepted += 1;
                let again = d.export();
                assert!(d.restore(&again), "byte {at} = {value}");
                assert_eq!(d.export(), again, "byte {at} = {value}");
            } else {
                refused += 1;
                assert_eq!(d.export(), before, "byte {at} = {value}");
            }
            assert!(
                d.restore(&before),
                "byte {at} = {value} accepted: {}",
                d.export() == mutated
            );
        }
    }
    assert!(refused > 0, "a state with a byte past its end is refused");
    assert!(accepted > 0, "a state with a changed price is a state");
}

/// A move back restores the market in place: a run that went on past a checkpoint, restored to
/// it, goes to the digest of the run that never left.
#[test]
fn a_run_restored_in_place_goes_on_to_the_same_digest() {
    let m = busy();
    let whole = m.run();
    let mut run = m.start_with(options());
    run.advance(Advance::ToTick(60));
    assert!(
        run.request_checkpoint() || {
            run.advance(Advance::OneInstant);
            !run.kept().is_empty()
        }
    );
    let c = run.kept().last().unwrap().checkpoint().clone();
    run.advance(Advance::ToTick(120));
    assert_ne!(
        run.chain_hex(),
        host::Host::chain_hex(&m.start()),
        "it has moved"
    );
    run.restore_in_place(&c).expect("restores");
    run.run_to_end();
    assert_eq!(run.chain_hex(), whole.chain_hex());
}

/// A shipped scenario, by name.
fn shipped_scenario(name: &str) -> Scenario {
    shipped::all()
        .into_iter()
        .map(|s| s.scenario)
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("the shipped scenario {name}"))
}

/// A checkpoint's market state, restored in a market domain composed from the scenario and nothing
/// else, and exported at once.
fn restored_domain_exports(manifest: &florn_model::Manifest, state: &[u8]) -> Vec<u8> {
    let mut d = MarketDomain::new(Vec::new());
    d.compose(manifest, 1);
    assert!(d.restore(state), "the state restores");
    d.export()
}

/// What a restore leaves is what was exported (RFC 016 rule 16; the verifier's finding A2 on PR-70):
/// the digest of a run restored does not see a session's faulted mark or a flow's count of orders
/// not sent, which an inspection shows and nothing the run then sends. So the restored state is
/// compared with the state it came from, byte for byte, in a market composed afresh each time (one
/// that was restored before would keep what the last restore gave it): at every instant of the
/// small scenarios (the faulting agent's two runs, where a session is faulted; the flow alone; the
/// maker beside a flow; the shock, where trading halts and a flow does not send, so that its count
/// of orders not sent is not zero), and at forty ticks of the two large ones, `flood` and the lab
/// (halted from 120 s to 130 s).
#[test]
fn a_restored_market_exports_the_state_it_was_restored_from() {
    let mut taken = 0;
    for name in [
        "agent-fault-stop",
        "agent-fault",
        "market-quiet",
        "market-maker",
        "market-shock",
    ] {
        let s = shipped_scenario(name);
        let manifest = s.manifest();
        let mut run = host::try_start(&s, options()).expect("starts");
        let mut instant = 0;
        while run.ended().is_none() {
            let state = run.checkpoint().expect("a checkpoint").domains["market"].clone();
            assert_eq!(
                restored_domain_exports(&manifest, &state),
                state,
                "{name}: the market's state, restored at instant {instant}"
            );
            taken += 1;
            instant += 1;
            run.advance(Advance::OneInstant);
        }
    }
    for (name, end) in [
        ("flood", 1_000_000_000_u64),
        ("market-lab", 180_000_000_000),
    ] {
        let s = shipped_scenario(name);
        let manifest = s.manifest();
        let mut run = host::try_start(&s, options()).expect("starts");
        for k in 1..=40 {
            run.advance(Advance::ToTick(end / 41 * k));
            let state = run.checkpoint().expect("a checkpoint").domains["market"].clone();
            assert_eq!(
                restored_domain_exports(&manifest, &state),
                state,
                "{name}: the market's state, restored at {k}/41 of the run"
            );
            taken += 1;
        }
    }
    assert!(taken > 4_000, "{taken} states");
}

/// The same, a checkpoint file through a Host that never saw the run, at a few instants: the whole
/// file is what the restored Host exports (the kernel's part with the market's).
#[test]
fn a_host_restored_from_a_checkpoint_file_exports_that_file() {
    for (name, ticks) in [
        (
            "agent-fault",
            [30_000_000_u64, 149_999_999, 150_000_001, 400_000_000],
        ),
        (
            "market-maker",
            [1, 250_000_000, 1_000_000_000, 1_900_000_000],
        ),
    ] {
        let s = shipped_scenario(name);
        let mut run = host::try_start(&s, options()).expect("starts");
        for tick in ticks {
            run.advance(Advance::ToTick(tick));
            let file = run.checkpoint().expect("a checkpoint").encode();
            let c = Checkpoint::decode_file(&file, u64::MAX).expect("a checkpoint file");
            let mut fresh = Run::from_checkpoint(
                host::engine(),
                host::admission(),
                &mut florn_platform::FixedPlatform::default(),
                &host::domains(),
                s.manifest(),
                &s.modules(),
                &c,
                options(),
            )
            .expect("restores");
            assert_eq!(
                fresh.checkpoint().expect("a checkpoint").encode(),
                file,
                "{name}: restored at {tick}"
            );
        }
    }
}
