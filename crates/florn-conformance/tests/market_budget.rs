//! The ladder in the lab, and the size of what it makes (RFC 015 rule 14, RFC 016 rule 17;
//! checklist B-69). The headless draft of `market-lab` is the shipped scenario: its agents keep
//! within every limit the venue tells them, the run record stays under the budget, and a venue
//! holding the sums' maximum of resting orders can be inspected.

mod market_kit;

use florn_conformance::scenario::Scenario;
use florn_conformance::{host, shipped};
use florn_domain_market::wire::{Cancellation, FromVenue, Rejection, Request};
use florn_host::EndReason;
use florn_host::record::{self, Contents};
use market_kit::*;

const SECOND: u64 = 1_000_000_000;

fn shipped_scenario(name: &str) -> Scenario {
    shipped::all()
        .into_iter()
        .map(|s| s.scenario)
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("the shipped scenario {name}"))
}

/// The lab's sessions, in the order they sit on the venue: the flow, the maker and the two
/// followers (RFC 017 rule 8). Nothing the shipped agents send is refused or lost, but for the
/// orders the halt at 120 s refuses, which the story explains, and the cancels a fill overtook
/// (`order-unknown`); the venue's notices of a loss never come.
#[test]
fn the_shipped_agents_keep_within_every_limit_in_the_lab() {
    let run = host::run(&shipped_scenario("market-lab"));
    assert_eq!(host::ended(&run), EndReason::EndReached);
    assert!(host::faults(&run).is_empty());
    assert!(
        logged(&run, "market.throttled").is_empty(),
        "nothing was throttled"
    );
    let (halt, resume) = (120 * SECOND, 130 * SECOND);
    let mut halted = 0;
    for session in 0..4 {
        for (tick, m) in venue_sent(&run, session) {
            if let FromVenue::Rejected {
                reason, request, ..
            } = m
            {
                if request == Request::Cancel {
                    // A cancel overtaken by a fill: the order is gone (finding-overtaken-cancel).
                    assert_eq!(
                        reason,
                        Rejection::OrderUnknown,
                        "session {session} at {tick}"
                    );
                    continue;
                }
                assert_eq!(reason, Rejection::Halted, "session {session} at {tick}");
                assert!(
                    (halt..resume).contains(&tick),
                    "session {session} at {tick}"
                );
                halted += 1;
            }
        }
    }
    eprintln!("market-lab: {halted} orders refused for the halt, none for anything else");
    // The market is alive: trades, bars, and every agent was heard.
    assert!(trades(&run).len() > 100, "{} trades", trades(&run).len());
    for session in 1..4 {
        assert!(
            venue_sent(&run, session)
                .iter()
                .any(|(_, m)| matches!(m, FromVenue::Filled { .. } | FromVenue::Rested { .. })),
            "session {session} traded"
        );
    }
}

// No example agent is told `self-trade` (RFC 015 rule 14, as amended with PR-70c): the maker does
// not place a leg at a price that would meet its other quote. Whatever the seed, in the lab and
// the three scenarios that run the maker beside traffic: seeds 1 to 8, every session. (The
// `crosser` is the one agent meant to be told it, and none of these scenarios has it.) Measured at
// PR-70c: before the maker waited, 0 to 4 a seed in the lab and 11 to 24 in `flood`.

fn told_self_trade_at_seeds_1_to_8(name: &str) {
    let mut told = Vec::new();
    for seed in 1..=8 {
        let mut scenario = shipped_scenario(name);
        scenario.seed = seed;
        let run = host::run(&scenario);
        for session in 0..8 {
            for (tick, m) in venue_sent(&run, session) {
                if let FromVenue::Cancelled {
                    reason: Cancellation::SelfTrade,
                    client_id,
                    ..
                } = m
                {
                    told.push(format!(
                        "seed {seed}: session {session}, order {client_id}, at {tick}"
                    ));
                }
            }
        }
    }
    assert!(
        told.is_empty(),
        "{name} told self-trade:\n{}",
        told.join("\n")
    );
}

#[test]
fn no_example_agent_is_told_self_trade_in_the_lab() {
    told_self_trade_at_seeds_1_to_8("market-lab");
}

#[test]
fn no_example_agent_is_told_self_trade_in_market_maker() {
    told_self_trade_at_seeds_1_to_8("market-maker");
}

#[test]
fn no_example_agent_is_told_self_trade_in_market_shock() {
    told_self_trade_at_seeds_1_to_8("market-shock");
}

#[test]
fn no_example_agent_is_told_self_trade_in_flood() {
    told_self_trade_at_seeds_1_to_8("flood");
}

/// The run record's budget (RFC 016 rule 17): at most 200,000 trace records and 32 MiB of run
/// record with its trace and payloads, for a run of the lab to its end, with a fifth to spare:
/// 160,000 records and 25.6 MiB. The fifth is for what a learner changes, and the cheapest change
/// is the seed; so the lab is run at seeds 1 to 8, and every one keeps within it. (Measured at
/// PR-70a: before the maker quoted around the last price and not the mid, three of the eight fit.)
#[test]
fn the_lab_keeps_within_the_run_records_budget() {
    let (max_records, max_bytes) = (200_000 / 5 * 4, (32 << 20) / 5 * 4);
    let mut over = Vec::new();
    for seed in 1..=8 {
        let mut scenario = shipped_scenario("market-lab");
        scenario.seed = seed;
        let run = host::run(&scenario);
        let records = run.kernel().trace.records();
        let contents = Contents {
            run: Some(run.run_toml()),
            trace: run.records().map(|r| r.to_vec()),
            payloads: Some(run.payloads().clone()),
            log: run.log().clone(),
            readme: None,
        };
        let bytes = record::write(&contents).expect("the record").len();
        eprintln!(
            "market-lab, seed {seed}: {records} trace records, a run record of {bytes} bytes with payloads, {} trades",
            trades(&run).len()
        );
        if records > max_records || bytes > max_bytes {
            over.push(format!(
                "seed {seed}: {records} trace records (at most {max_records}), {bytes} bytes (at most {max_bytes})"
            ));
        }
    }
    assert!(over.is_empty(), "over the budget:\n{}", over.join("\n"));
}

/// The flooder is throttled and the run reaches its end, beside a maker that keeps quoting
/// (RFC 016 rule 3): the maker is still sending in the last tenth of the run.
#[test]
fn flood_reaches_its_end_beside_a_maker_that_keeps_quoting() {
    let run = host::run(&shipped_scenario("flood"));
    assert_eq!(host::ended(&run), EndReason::EndReached);
    assert_eq!(host::faults(&run), []);
    assert!(!logged(&run, "market.throttled").is_empty());
    // Actors: venue 1, flow 2, maker 3, flooder 4.
    assert!(run.alive(4));
    let late = host::sends(&run, 3)
        .into_iter()
        .filter(|(at, _, _)| at.tick > 900_000_000)
        .count();
    assert!(late > 0, "the maker still quotes at the end");
    let throttled = host::reports(&run, 4, 1);
    assert!(throttled.len() > 10, "{} notices", throttled.len());
}

/// A venue holding the sums' maximum of resting orders, 20,000 (RFC 015 rule 3), is inspected: it
/// answers, and its table of levels is the book's, not one row per order. 20 sessions of 1,000
/// resting each, in-flight at most 50 each, so that the instant's bound (RFC 016 rule 13) holds
/// at half of the Host's maximum.
#[test]
fn a_venue_at_the_sums_maximum_can_be_inspected() {
    let steps: Vec<String> = (1..=20)
        .map(|k| format!("{}:F,50,5000,1", 10 * k))
        .collect();
    let script = steps.join(";");
    let agents = (0..20)
        .map(|i| {
            agent(&format!("a{i}"), 3, &script).attrs("max-resting = 1000\nmax-in-flight = 50")
        })
        .collect();
    let mut m = market(agents);
    m.end = 400;
    m.order = "events-per-instant = 100000\n".to_string();
    let run = m.run();
    let started = std::time::Instant::now();
    let inspection = run.inspect(VENUE).expect("an inspection");
    let took = started.elapsed();
    let cells: usize = inspection
        .fields
        .iter()
        .map(|f| match &f.value {
            florn_control::message::InspectValue::Table(t) => t.rows.len() * t.columns.len(),
            _ => 1,
        })
        .sum();
    eprintln!(
        "inspection of the venue at 20,000 resting: {} fields, {cells} cells, {took:?}",
        inspection.fields.len()
    );
    assert_eq!(field(&run, VENUE, "bids"), "50.00 CR|20000|20000");
}
