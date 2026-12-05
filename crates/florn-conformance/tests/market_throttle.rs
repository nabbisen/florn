//! The throttle and the instant's bound (RFC 016 rules 3 and 13; RFC 015 rule 19): hand-worked
//! cases, written before the code. A `throttled` notice reaches its owner two latencies after the
//! instant of the loss, behind what the venue's messages of that instant, since its sender is the
//! owner itself and the cases take the tie by identity.

mod market_kit;

use florn_conformance::host;
use florn_host::HostError;
use market_kit::*;

/// A bound of three in flight: the fourth and fifth are lost at tick 10, the sixth at tick 11,
/// and a seventh at tick 17 goes through. Each notice is written when it arrives, so the first
/// one's `total` counts the loss of tick 11 too.
#[test]
fn what_passes_the_bound_is_not_sent_and_one_notice_per_instant_says_it() {
    let run = market(vec![
        agent("f", 5, "10:F,5,1,1;11:B,1,1;17:B,1,1").attrs("max-in-flight = 3"),
    ])
    .run();
    assert_eq!(
        told(&run, 2),
        [
            (5, instrument(100, 3)),
            (20, rested(1, 1)),
            (20, rested(2, 1)),
            (20, rested(3, 1)),
            (20, throttled(2, 4, 5, 3)),
            (21, data(Some((1, 3)), None, None, false)),
            (21, throttled(1, 6, 6, 3)),
            (27, rested(7, 1)),
            (28, data(Some((1, 4)), None, None, false)),
        ]
    );
    // The venue never saw the three.
    let sent: Vec<u64> = venue_sent(&run, 0).iter().map(|(at, _)| *at).collect();
    assert_eq!(sent, [0, 15, 15, 15, 16, 22, 23]);
    assert_eq!(
        logged(&run, "market.throttled"),
        [(10, pairs(&[("actor", "f"), ("total", "2")]))]
    );
}

/// RFC 016 rule 3: at one instant the notice is the owner's own delivery, so its place among the
/// venue's messages follows RFC 001 rule 14 (the identity of the sender), and an agent must not
/// rely on it. With the venue's identity above the owner's the notice comes first: the same
/// scenario as the first case, whose venue is actor 1, with the venue as actor 20.
#[test]
fn a_notice_is_ahead_of_the_venues_messages_when_the_venue_is_above_its_owner() {
    let mut m = market(vec![
        agent("f", 5, "10:F,5,1,1;11:B,1,1;17:B,1,1").attrs("max-in-flight = 3"),
    ]);
    m.venue = 20;
    let run = m.run();
    assert_eq!(
        told(&run, 2),
        [
            (5, instrument(100, 3)),
            // Tick 20: the notice of tick 10 (its sender is the owner, 2) before the venue's
            // three `rested` (its sender is 20); tick 21: the notice of tick 11 before the data.
            (20, throttled(2, 4, 5, 3)),
            (20, rested(1, 1)),
            (20, rested(2, 1)),
            (20, rested(3, 1)),
            (21, throttled(1, 6, 6, 3)),
            (21, data(Some((1, 3)), None, None, false)),
            (27, rested(7, 1)),
            (28, data(Some((1, 4)), None, None, false)),
        ]
    );
}

/// A cancel is named by the order's `client-id`.
#[test]
fn a_lost_cancel_is_named_by_its_orders_id() {
    let run = market(vec![
        agent("f", 5, "10:B,1,1;10:C,1;10:B,1,1").attrs("max-in-flight = 1"),
    ])
    .run();
    assert!(told(&run, 2).contains(&(20, throttled(2, 1, 2, 2))));
}

/// The loss is sticky for the instant. At tick 15 the agent's timer finds the two of tick 10
/// still in flight and loses an order; the venue then handles the two, and a `market-data`
/// arrives at the same instant: what the agent sends on it is lost too.
#[test]
fn once_one_is_lost_every_later_send_of_the_instant_is_lost() {
    let mut m = market(vec![
        agent("f", 5, "10:F,2,1,1;15:F,1,1,1")
            .react("B,1,1")
            .attrs("max-in-flight = 2"),
        agent("o", 5, "4:S,5000,1"),
    ]);
    m.end = 30;
    let run = m.run();
    assert_eq!(
        told(&run, 2),
        [
            (5, instrument(100, 2)),
            (15, data(None, Some((5_000, 1)), None, false)),
            (20, rested(1, 1)),
            (20, rested(2, 1)),
            (21, data(Some((1, 2)), Some((5_000, 1)), None, false)),
            (25, throttled(2, 3, 4, 2)),
        ]
    );
    // The next instant is not under the loss: the order sent on the data of tick 21 arrives.
    assert!(venue_sent(&run, 0).contains(&(26, rested(5, 1))));
}

/// A flood beside a market maker: the flooder stays, what passes its bound never reaches the
/// venue, one notice per instant, the maker keeps quoting, and the run reaches its end.
fn flood() -> Market {
    market(vec![
        agent("f", 5, "10:F,100,1,1;11:F,100,1,1;30:F,100,1,1"),
        agent("m", 5, "5:S,200,1;25:S,199,1;45:S,198,1"),
    ])
}

fn check_flood(run: &host::Host) {
    let rests = |at, ids: std::ops::RangeInclusive<u64>| ids.map(move |id| (at, rested(id, 1)));
    let ask = |bid, price| data(bid, Some((price, 1)), None, false);
    let mut f = vec![(5, welcome()), (16, ask(None, 200))];
    f.extend(rests(20, 1..=16));
    f.extend([
        (20, throttled(84, 17, 100, 184)),
        (21, ask(Some((1, 16)), 200)),
        (21, throttled(100, 101, 200, 184)),
        (36, ask(Some((1, 16)), 199)),
    ]);
    f.extend(rests(40, 201..=216));
    f.extend([
        (40, throttled(84, 217, 300, 268)),
        (41, ask(Some((1, 32)), 199)),
        (56, ask(Some((1, 32)), 198)),
    ]);
    assert_eq!(told(run, 2), f);
    assert_eq!(
        told(run, 3),
        [
            (5, welcome()),
            (15, rested(1, 1)),
            (16, ask(None, 200)),
            (21, ask(Some((1, 16)), 200)),
            (35, rested(2, 1)),
            (36, ask(Some((1, 16)), 199)),
            (41, ask(Some((1, 32)), 199)),
            (55, rested(3, 1)),
            (56, ask(Some((1, 32)), 198)),
        ]
    );
    assert_eq!(
        logged(run, "market.throttled"),
        [(10, pairs(&[("actor", "f"), ("total", "84")]))]
    );
    assert!(host::faults(run).is_empty());
}

#[test]
fn a_flooder_stays_alive_beside_a_market_maker_that_keeps_quoting() {
    let mut run = flood().start();
    assert_eq!(run.run_to_end(), florn_host::EndReason::EndReached);
    check_flood(&run);
}

/// Two sessions at one latency with the defaults: `F` 32, `O` 200, so `F + D·(2·O + 5·F + 2·N)`
/// is 596, and half of `events-per-instant` must hold it.
#[test]
fn a_scenario_whose_instant_could_pass_half_the_limit_is_refused() {
    let mut m = flood();
    m.order = "events-per-instant = 1190\n".to_string();
    assert_eq!(
        refusals(&m),
        [(
            "market.instant-bound".to_string(),
            pairs(&[("needed", "596"), ("limit", "595")])
        )]
    );
    // Just below it, the flood runs to its end.
    m.order = "events-per-instant = 1192\n".to_string();
    let mut run = m.start();
    assert_eq!(run.run_to_end(), florn_host::EndReason::EndReached);
    check_flood(&run);
}

/// RFC 016 rule 13's own example: twenty agents at twenty latencies and one flow at one of them
/// are refused with the defaults, and run with every session at `max-resting = 10`.
#[test]
fn twenty_latencies_are_refused_with_the_defaults_and_run_with_less_resting() {
    let build = |attrs: &str| {
        let mut m = market(
            (1..=20)
                .map(|i| agent(&format!("a{i}"), i, "").attrs(attrs))
                .collect(),
        );
        m.flow = true;
        m.flow_attrs = attrs.to_string();
        m
    };
    assert_eq!(
        refusals(&build("")),
        [(
            "market.instant-bound".to_string(),
            pairs(&[("needed", "118776"), ("limit", "50000")])
        )]
    );
    let mut run = build("max-resting = 10").start();
    assert_eq!(run.run_to_end(), florn_host::EndReason::EndReached);
}

/// The domain's refusals of a scenario at its start: each code with its parameters.
fn refusals(m: &Market) -> Vec<(String, Vec<(String, String)>)> {
    match host::try_start(&m.scenario(), host::options()) {
        Ok(_) => Vec::new(),
        Err(HostError::Domain(list)) => list.iter().map(coded).collect(),
        Err(other) => panic!("{other}"),
    }
}
