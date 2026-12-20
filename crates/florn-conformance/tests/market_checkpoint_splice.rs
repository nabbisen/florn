//! An imported checkpoint's market state is not cross-checked with the kernel's queue (RFC 006
//! section 5, the threat model's row for a checkpoint file; PR-74's audit). The state is read whole
//! and checked against itself and the scenario (its sessions and flows, the book's order, limits
//! and prices: `Live::accepts`), but nothing ties it to the messages and timers the kernel's part of
//! the file holds, so a file may carry the market of one instant with the queue of another. What
//! that costs, held here at the lab's own sizes: a run goes on and ends; the venue's own checks
//! still apply to every order, so every trade is at a price inside the instrument's bounds, for a
//! whole number of lots, and no agent trades with itself; what the splice changes is what the
//! flows and the agents were told and when, never the rules the venue keeps.
mod market_kit;

use florn_conformance::scenario::Scenario;
use florn_conformance::{host, shipped};
use florn_host::{Advance, Checkpoint, EndReason, Options, Run};
use market_kit::*;

const FLOW: u64 = 2;
const MAX_PRICE_STEPS: u64 = 100_000;

fn options() -> Options {
    Options {
        checkpoint_interval: 0,
        checkpoint_memory: u64::MAX,
        ..host::options()
    }
}

fn lab() -> Scenario {
    shipped::all()
        .into_iter()
        .map(|s| s.scenario)
        .find(|s| s.name == "market-lab")
        .expect("the shipped scenario market-lab")
}

/// The checkpoint files of one run at the given ticks, as a file would hold them.
fn files_at(s: &Scenario, ticks: &[u64]) -> Vec<Checkpoint> {
    let mut run = host::try_start(s, options()).expect("starts");
    ticks
        .iter()
        .map(|&t| {
            run.advance(Advance::ToTick(t));
            Checkpoint::decode_file(&run.checkpoint().expect("a checkpoint").encode(), u64::MAX)
                .expect("a checkpoint file")
        })
        .collect()
}

fn resumed(s: &Scenario, c: &Checkpoint) -> Option<host::Host> {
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
    .ok()
}

/// What the venue's rules say of every trade the run wrote.
fn trades_within_the_rules(run: &host::Host, what: &str) -> usize {
    let all = trades(run);
    for (tick, [price, quantity, buyer, seller, _]) in &all {
        assert!(
            (1..=MAX_PRICE_STEPS).contains(price),
            "{what}: a price of {price} steps at {tick}"
        );
        assert!(*quantity > 0, "{what}: a trade of no lots at {tick}");
        assert!(
            buyer != seller || *buyer == FLOW,
            "{what}: agent {buyer} traded with itself at {tick}"
        );
    }
    all.len()
}

#[test]
fn a_market_state_with_another_instants_queue_ends_and_trades_by_the_rules() {
    let s = lab();
    let files = files_at(&s, &[40_000_000_000, 100_000_000_000, 125_000_000_000]);
    let honest = {
        let mut run = resumed(&s, &files[1]).expect("an honest file restores");
        run.run_to_end();
        assert_eq!(run.ended(), Some(EndReason::EndReached));
        run
    };
    let whole = trades_within_the_rules(&honest, "the honest file");
    assert!(whole > 0);

    let mut ended = 0;
    let mut refused = 0;
    // Every pair: the queue of one instant (the kernel's part), the market of another.
    for (queue, state) in [(0, 1), (1, 0), (0, 2), (2, 0), (1, 2), (2, 1)] {
        let mut spliced = files[queue].clone();
        spliced.domains = files[state].domains.clone();
        let what = format!("the queue of file {queue} with the market of file {state}");
        let Some(mut run) = resumed(&s, &spliced) else {
            refused += 1;
            continue;
        };
        run.run_to_end();
        assert!(
            matches!(
                run.ended(),
                Some(EndReason::EndReached | EndReason::HostFault)
            ),
            "{what}: {:?}",
            run.ended()
        );
        trades_within_the_rules(&run, &what);
        ended += 1;
        let n = trades(&run).len();
        // The cost: the queue of the first file holds the lab's halt at 120 s and resume at 130 s,
        // the market of the third is halted already with the flow's own count of what it did not
        // send, and the flow, which follows its timer from the market's state, stays silent.
        if (queue, state) == (0, 2) {
            assert_eq!(n, 0, "{what}: the flow is silent");
        } else {
            assert!(n > 0, "{what}: trades");
        }
    }
    assert_eq!(
        (ended, refused),
        (6, 0),
        "every spliced file restores and ends"
    );
}
