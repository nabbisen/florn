//! The shipped market scenarios show what RFC 015 rule 15 says they show, with the tie policy
//! the rule asks of them, `by-seed` (PR-70, after the verifier's report: nine of the ten
//! stated `by-identity`, which lets the lower identity win every race). `flood` and
//! `market-lab` have their cases in `market_budget.rs`. `market-quiet` and `market-latency` are
//! not here: nothing trades in either (a flow of one owner meets its own orders, and the
//! venue cancels them for `self-trade`), so there is no story to assert; that is a finding for
//! the architect, in the review request of PR-70.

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
