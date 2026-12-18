//! What the story of `market-lab` says, and the guide with it, is true of the lab as shipped
//! (RFC 017 rules 8 and 10; PR-73): every number the story states is asserted here, at the lab's
//! own seed, and what it says of other seeds at the eight the budget test runs.
mod market_kit;

use florn_conformance::scenario::Scenario;
use florn_conformance::{host, shipped};
use florn_domain_market::wire::{FromVenue, Rejection, Request};
use florn_host::Advance;
use market_kit::*;

const SECOND: u64 = 1_000_000_000;

/// The sessions of the lab, in the order they sit on the venue (RFC 017 rule 8).
const FLOW: u32 = 0;
const MAKER: u32 = 1;
const FAST: u32 = 2;
const SLOW: u32 = 3;

fn lab() -> Scenario {
    shipped::all()
        .into_iter()
        .map(|s| s.scenario)
        .find(|s| s.name == "market-lab")
        .expect("the lab")
}

fn lab_at(seed: u64) -> host::Host {
    let mut s = lab();
    s.seed = seed;
    host::run(&s)
}

/// The lab with a person halting at `at` ticks (the run paused there, "Halt trading") and
/// resuming `for_` ticks later ("Resume trading"): each intervention is applied at the next
/// instant boundary, as the application's buttons are.
fn halted_by_hand(at: u64, for_: u64) -> host::Host {
    let mut run = host::start(&lab());
    run.advance(Advance::ToTick(at));
    run.intervene_map(None, WORLD, &content("trading", "state", "halted"))
        .expect("a halt");
    run.advance(Advance::ToTick(at + for_));
    run.intervene_map(None, WORLD, &content("trading", "state", "open"))
        .expect("a resume");
    run.run_to_end();
    run
}

/// Every refusal the venue sent, as (session, tick, request, reason).
fn refusals(run: &host::Host) -> Vec<(u32, u64, Request, Rejection)> {
    let mut out = Vec::new();
    for session in 0..4 {
        for (tick, m) in venue_sent(run, session) {
            if let FromVenue::Rejected {
                request, reason, ..
            } = m
            {
                out.push((session, tick, request, reason));
            }
        }
    }
    out
}

fn halted_refusals(run: &host::Host) -> Vec<(u32, u64)> {
    refusals(run)
        .into_iter()
        .filter(|(_, _, _, r)| *r == Rejection::Halted)
        .map(|(s, t, _, _)| (s, t))
        .collect()
}

/// A session's row of the profit and loss table: position and profit and loss as the table
/// writes them.
fn row(run: &host::Host, owner: &str) -> (String, String) {
    let sessions = field(run, VENUE, "sessions");
    let r: Vec<&str> = sessions
        .split(';')
        .map(|r| r.split('|').collect::<Vec<_>>())
        .find(|r| r[0] == owner)
        .unwrap_or_else(|| panic!("{owner} in {sessions}"))
        .into_iter()
        .collect();
    (r[3].to_string(), r[5].to_string())
}

/// The profit and loss of a session in hundredths of a credit.
fn hundredths(text: &str) -> i64 {
    let digits: String = text
        .chars()
        .filter(|c| c.is_ascii_digit() || *c == '-')
        .collect();
    digits
        .parse()
        .unwrap_or_else(|_| panic!("an amount in {text}"))
}

/// The story's second and third paragraphs: the two followers follow one rule at 1 ms and at 20 ms
/// and earn differently because of it.
#[test]
fn the_followers_differ_by_their_latency_at_the_first_seed_and_at_the_other_seven() {
    let run = lab_at(1);
    let (fast_pos, fast_pl) = row(&run, "fast");
    let (slow_pos, slow_pl) = row(&run, "slow");
    assert_eq!(
        (fast_pos.as_str(), fast_pl.as_str()),
        ("-228", "-629.53 CR")
    );
    assert_eq!(
        (slow_pos.as_str(), slow_pl.as_str()),
        ("-228", "-667.73 CR")
    );
    assert_eq!(
        hundredths(&fast_pl) - hundredths(&slow_pl),
        3_820,
        "38.20 CR"
    );
    // The flow is the model's: its row is there, with what the story says of it.
    assert_eq!(row(&run, "flow"), ("520".into(), "1539.60 CR".into()));
    // At every seed of the eight the two differ, and the fast one ends ahead.
    for seed in 1..=8 {
        let run = lab_at(seed);
        let (fast, slow) = (
            hundredths(&row(&run, "fast").1),
            hundredths(&row(&run, "slow").1),
        );
        assert!(fast > slow, "seed {seed}: fast {fast}, slow {slow}");
    }
}

/// The story's fourth paragraph: the shock at 60 s moves the price from about 99.5 CR to above
/// 110 CR within five seconds.
#[test]
fn the_shock_at_a_minute_moves_the_price_above_110_within_five_seconds() {
    let run = lab_at(1);
    let bars = bars(&run);
    let close_at = |s: u64| {
        bars.iter()
            .filter(|(t, _)| *t <= s * SECOND)
            .next_back()
            .map(|(_, b)| b[4])
            .expect("a bar")
    };
    assert_eq!(close_at(59), 9951, "99.51 CR before the shock");
    assert!(close_at(65) >= 11_000, "above 110.00 CR five seconds after");
    assert_eq!(close_at(65), 11_008, "110.08 CR");
}

/// The story's fifth paragraph: the halt at 120 s stops every trade for ten seconds, and at the
/// shipped seed it refuses no order (RFC 017 rule 8: an agent that has seen the halt sends none).
#[test]
fn the_lab_s_own_halt_stops_trading_for_ten_seconds_and_refuses_no_order() {
    let run = lab_at(1);
    let at: Vec<u64> = trades(&run).iter().map(|(t, _)| *t).collect();
    let (halt, open) = (120 * SECOND, 130 * SECOND);
    assert!(at.iter().any(|t| *t < halt), "trades before the halt");
    assert!(at.iter().any(|t| *t >= open), "trades after it");
    assert!(!at.iter().any(|t| (halt..open).contains(t)), "none in it");
    assert!(
        halted_refusals(&run).is_empty(),
        "{:?}",
        halted_refusals(&run)
    );
}

/// The try-it: a person halting at 151 s finds the slow follower's order on its way and the venue
/// refuses it; at 150 s nothing is on its way and nothing is refused. The time is the guide's.
#[test]
fn a_halt_by_hand_at_151_s_refuses_the_slow_followers_order_and_at_150_s_none() {
    let run = halted_by_hand(151 * SECOND, 10 * SECOND);
    let refused = halted_refusals(&run);
    assert_eq!(refused.len(), 1, "{refused:?}");
    let (session, tick) = refused[0];
    assert_eq!(
        session, SLOW,
        "the follower whose orders are 20 ms on their way"
    );
    assert!(
        (151 * SECOND..151 * SECOND + 20_000_000).contains(&tick),
        "refused at {tick}"
    );
    let none = halted_by_hand(150 * SECOND, 10 * SECOND);
    assert!(
        halted_refusals(&none).is_empty(),
        "{:?}",
        halted_refusals(&none)
    );
}

/// The story's last paragraph: the maker's cancels that a fill overtook are refused
/// `order-unknown`, which latency makes unavoidable; nothing else of it is refused.
#[test]
fn the_makers_refusals_are_cancels_that_a_fill_overtook() {
    let run = lab_at(1);
    let maker: Vec<_> = refusals(&run)
        .into_iter()
        .filter(|(s, ..)| *s == MAKER)
        .collect();
    assert!(
        !maker.is_empty(),
        "the maker has cancels overtaken in the lab"
    );
    assert!(
        maker
            .iter()
            .all(|(_, _, q, r)| *q == Request::Cancel && *r == Rejection::OrderUnknown),
        "{maker:?}"
    );
    for session in [FLOW, FAST, SLOW] {
        assert!(
            refusals(&run)
                .iter()
                .filter(|(s, ..)| *s == session)
                .all(|(_, _, q, r)| *q == Request::Cancel && *r == Rejection::OrderUnknown),
            "session {session}"
        );
    }
}
