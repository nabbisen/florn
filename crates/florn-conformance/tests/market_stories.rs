//! The shipped market scenarios show what RFC 015 rule 15 says they show, with the tie policy
//! the rule asks of them, `by-seed` (PR-70, after the verifier's report: nine of the ten
//! stated `by-identity`, which lets the lower identity win every race). `flood` and
//! `market-lab` have their cases in `market_budget.rs`. `market-quiet` and `market-latency` show
//! their stories since PR-70a: a flow trades with its own orders (RFC 016 rule 8 as amended on
//! the owner's decision of 2026-12-08), so a flow alone forms a price and bars, and the two
//! followers of `market-latency` have a last price to follow.

mod market_kit;

use florn_conformance::scenario::Scenario;
use florn_conformance::{host, shipped};
use florn_domain_market::wire::{Cancellation, FromVenue, Rejection};
use florn_host::EndReason;
use market_kit::*;

const MS: u64 = 1_000_000;

fn run(name: &str) -> host::Host {
    let s: Scenario = shipped::all()
        .into_iter()
        .map(|s| s.scenario)
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("the shipped scenario {name}"));
    host::run(&s)
}

/// The flow's model alone forms a price and bars: its orders trade with one another, none is
/// cancelled `self-trade`, and its account stays where it began (every execution is with itself).
#[test]
fn market_quiet_forms_a_price_and_bars_from_the_flow_alone() {
    let run = run("market-quiet");
    assert_eq!(host::ended(&run), EndReason::EndReached);
    assert!(trades(&run).len() > 20, "{} trades", trades(&run).len());
    assert!(!bars(&run).is_empty());
    // The flow is on the venue's first port.
    let told = venue_sent(&run, 0);
    assert!(
        told.iter().all(|(_, m)| !matches!(
            m,
            FromVenue::Cancelled {
                reason: Cancellation::SelfTrade,
                ..
            }
        )),
        "a self-trade told to a flow"
    );
    assert!(
        told.iter()
            .any(|(_, m)| matches!(m, FromVenue::Filled { .. }))
    );
    // A flow alone has a price to mark and nothing it holds: its profit and loss is zero.
    let sessions = field(&run, VENUE, "sessions");
    let row: Vec<&str> = sessions.split(';').next().unwrap().split('|').collect();
    assert_eq!(
        (row[3], row[4], row[5]),
        ("0", "0.00 CR", "0.00 CR"),
        "{sessions}"
    );
}

/// Both followers trade, and what each earns differs: the same rule at 1 ms and at 20 ms of
/// latency, against a flow whose model price walks (RFC 015 rules 14 and 15; FIN-005).
#[test]
fn market_latency_has_two_followers_that_trade_and_earn_differently() {
    let run = run("market-latency");
    assert_eq!(host::ended(&run), EndReason::EndReached);
    // Actors: venue 1, flow 2, fast 3, slow 4.
    let (fast, slow) = (host::sends(&run, 3), host::sends(&run, 4));
    assert!(
        !fast.is_empty() && !slow.is_empty(),
        "{} and {} orders",
        fast.len(),
        slow.len()
    );
    let sessions = field(&run, VENUE, "sessions");
    let rows: Vec<Vec<&str>> = sessions
        .split(';')
        .map(|r| r.split('|').collect())
        .collect();
    let row = |name: &str| {
        rows.iter()
            .find(|r| r[0] == name)
            .unwrap_or_else(|| panic!("{sessions}"))
    };
    let (fast, slow) = (row("fast"), row("slow"));
    for r in [fast, slow] {
        assert_ne!(r[5], "no price yet", "{sessions}");
    }
    assert_ne!(fast[5], slow[5], "the same earnings: {sessions}");
}

/// The maker rests a bid and an ask, and moves them when the market data changes; the flow trades
/// against them.
#[test]
fn market_maker_quotes_and_moves_its_quotes() {
    let run = run("market-maker");
    assert_eq!(host::ended(&run), EndReason::EndReached);
    // Actors: venue 1, flow 2, maker 3.
    let mut ticks: Vec<u64> = host::sends(&run, 3)
        .iter()
        .map(|(at, _, _)| at.tick)
        .collect();
    ticks.dedup();
    assert!(
        ticks.len() > 10,
        "the maker sends at {} instants",
        ticks.len()
    );
    assert!(!trades(&run).is_empty());
}

/// The model price jumps at one second, trading halts at two and resumes at two and a half:
/// nothing trades in the halt, and trades go on before and after it.
#[test]
fn market_shock_halts_and_resumes() {
    let run = run("market-shock");
    assert_eq!(host::ended(&run), EndReason::EndReached);
    let at: Vec<u64> = trades(&run).iter().map(|(t, _)| *t).collect();
    let (halt, open) = (2_000 * MS, 2_500 * MS);
    assert!(at.iter().any(|t| *t < halt), "trades before the halt");
    assert!(at.iter().any(|t| *t >= open), "trades after the halt");
    assert!(!at.iter().any(|t| (halt..open).contains(t)), "none in it");
}

/// The crosser rests a bid and sends a sell at its price: the venue cancels the sell for
/// `self-trade`, and nothing trades.
#[test]
fn self_trade_cancels_the_crossing_sell() {
    let run = run("self-trade");
    assert_eq!(host::ended(&run), EndReason::EndReached);
    // The crosser sits on the venue's first port.
    let told = venue_sent(&run, 0);
    assert!(
        told.iter().any(|(_, m)| matches!(
            m,
            FromVenue::Cancelled {
                reason: Cancellation::SelfTrade,
                ..
            }
        )),
        "{told:?}"
    );
    assert!(trades(&run).is_empty());
}

/// Each malformed form is refused `malformed`, and the run goes on to its end.
#[test]
fn bad_layout_is_refused_malformed() {
    let run = run("bad-layout");
    assert_eq!(host::ended(&run), EndReason::EndReached);
    let refused = venue_sent(&run, 0)
        .iter()
        .filter(|(_, m)| {
            matches!(
                m,
                FromVenue::Rejected {
                    reason: Rejection::Malformed,
                    ..
                }
            )
        })
        .count();
    assert!(refused >= 4, "{refused} refusals");
}

/// The agent traps with orders resting: under `drop` the run reaches its end and the venue
/// cancels what rested for `faulted`; under `stop-run` it ends with `actor-fault`.
#[test]
fn agent_fault_is_dropped_or_stops_the_run() {
    let dropped = run("agent-fault");
    assert_eq!(host::ended(&dropped), EndReason::EndReached);
    assert_eq!(logged(&dropped, "market.agent-faulted").len(), 1);
    // Actors: venue 1, flow 2, the faulting agent 3, on the venue's second port.
    assert_eq!(
        host::faults(&dropped).iter().filter(|f| f.0 == 3).count(),
        1
    );
    let cancelled = venue_sent(&dropped, 1)
        .iter()
        .filter(|(_, m)| {
            matches!(
                m,
                FromVenue::Cancelled {
                    reason: Cancellation::Faulted,
                    ..
                }
            )
        })
        .count();
    assert!(cancelled >= 1, "{cancelled} orders cancelled for faulted");
    let stopped = run("agent-fault-stop");
    assert_eq!(host::ended(&stopped), EndReason::ActorFault);
}
