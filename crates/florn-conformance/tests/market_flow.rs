//! The flow (RFC 016 rule 10; RFC 015 rule 14; checklist B-68): hand-worked cases, written before
//! the code. What a flow attempts is told by an independent model (`market_kit/flow.rs`) written
//! from the rule: the stream owned by the flow's identity with the purpose `flow`, five draws at
//! each timer and then the gap, and one model price for every flow. A flow is on a session of
//! latency 5, as the kit has it.

mod market_kit;

use florn_conformance::host;
use florn_domain_market::wire::{Liquidity, Rejection, Request, Side, ToVenue, decode_to_venue};
use florn_host::Advance;
use market_kit::flow::{Attempt, Flow, Params, START, alone, attempts};
use market_kit::*;

fn flow_market(p: Params, end: u64) -> Market {
    let mut m = market(Vec::new());
    m.flow = true;
    m.end = end;
    m.flow_config = p.text();
    m
}

/// What a flow sent, with the tick: every order and cancel, in the order it sent them.
fn sent(run: &host::Host, flow: u32) -> Vec<(u64, ToVenue)> {
    host::sends(run, flow)
        .into_iter()
        .map(|(at, _, bytes)| (at.tick, decode_to_venue(&bytes).expect("a message")))
        .collect()
}

/// The orders of attempts, numbered from 1 as a flow numbers what it sends.
fn numbered(list: &[Attempt]) -> Vec<(u64, ToVenue)> {
    list.iter()
        .enumerate()
        .map(|(i, a)| (a.tick, a.order(i as u64 + 1)))
        .collect()
}

/// What the venue answered to a session as a rejection: the tick it sent it, the id, the
/// request and the reason.
fn rejections(run: &host::Host, session: u32) -> Vec<(u64, u64, Request, Rejection)> {
    venue_sent(run, session)
        .into_iter()
        .filter_map(|(at, m)| match m {
            florn_domain_market::wire::FromVenue::Rejected {
                client_id,
                request,
                reason,
                ..
            } => Some((at, client_id, request, reason)),
            _ => None,
        })
        .collect()
}

fn busy() -> Params {
    Params {
        mean_gap: 8,
        max_offset: 4,
        max_size: 6,
        market_per_thousand: 250,
        max_walk: 5,
    }
}

/// Rule 10: the gap, then at each timer the five draws in their order and the gap again. A flow
/// that nothing refuses sends exactly what the model attempts, from `client-id` 1.
#[test]
fn a_flow_sends_what_the_rule_draws() {
    for seed in [1, 7, 23] {
        let mut m = flow_market(busy(), 400);
        m.seed = seed;
        let run = m.run();
        let want = alone(seed, 2, busy(), 400);
        assert!(want.len() > 20, "seed {seed}: {} attempts", want.len());
        assert!(want.iter().any(|a| a.price.is_none()), "market orders");
        assert!(want.iter().any(|a| a.price.is_some()), "limit orders");
        assert_eq!(sent(&run, 2), numbered(&want), "seed {seed}");
    }
}

/// No timer is set at or after the end: the last attempt of a short run is before it.
#[test]
fn no_timer_is_set_at_or_after_the_end() {
    let mut m = flow_market(Params::plain(30), 40);
    m.seed = 3;
    let run = m.run();
    let want = alone(3, 2, Params::plain(30), 40);
    assert!(want.iter().all(|a| a.tick < 40));
    assert_eq!(sent(&run, 2), numbered(&want));
}

/// A halt: the draws go on, the sends stop, the flow says why. An order in flight when trading
/// halts is rejected with `halted`, and the flow takes it calmly; trading resumes with the draws
/// that the run without a halt has at those ticks.
#[test]
fn a_halt_stops_the_sends_and_not_the_draws() {
    let all = alone(1, 2, busy(), 400);
    // Trading halts two ticks after the twelfth attempt, so that it is in flight, and resumes
    // eighty ticks later.
    let (from, to) = (all[12].tick + 2, all[12].tick + 82);
    let mut m = flow_market(busy(), 400);
    m.changes =
        change(from, "trading", "state", "halted") + &change(to, "trading", "state", "open");
    let run = m.run();
    let sends: Vec<Attempt> = all
        .iter()
        .filter(|a| !(from..to).contains(&a.tick))
        .copied()
        .collect();
    let withheld = all.len() - sends.len();
    assert!(withheld > 5, "{withheld} attempts in the halt");
    assert_eq!(sent(&run, 2), numbered(&sends));
    assert_eq!(field(&run, 2, "not-sent"), withheld.to_string());
    assert_eq!(field(&run, 2, "last-reason"), "halted");
    // Sent in the five ticks before the halt, the orders arrive after it.
    let in_flight: Vec<(u64, u64, Request, Rejection)> = numbered(&sends)
        .into_iter()
        .filter(|(tick, _)| (from - 5..from).contains(tick))
        .map(|(tick, order)| match order {
            ToVenue::Order { client_id, .. } => {
                (tick + 5, client_id, Request::Order, Rejection::Halted)
            }
            ToVenue::Cancel { .. } => unreachable!(),
        })
        .collect();
    assert!(!in_flight.is_empty(), "an order in flight at the halt");
    assert_eq!(rejections(&run, 0), in_flight);
}

/// The draws do not depend on what the orders did: a book that fills the flow's orders, and one
/// that does not, give the flow the same stream, so the same orders at the same ticks. The flow
/// is actor 3 in both, so that its stream is the same.
#[test]
fn the_draws_are_the_same_whatever_the_book_did() {
    let p = Params {
        market_per_thousand: 0,
        max_walk: 3,
        ..busy()
    };
    let mut alone_in_the_market = flow_market(p, 300);
    alone_in_the_market.first = 3;
    let mut crowded = market(vec![agent(
        "taker",
        1,
        "30:S,9990,30;60:B,10010,40;90:S,9900,50;120:B,10100,50;150:S,9800,60",
    )]);
    crowded.flow = true;
    crowded.end = 300;
    crowded.flow_config = p.text();
    let (a, b) = (alone_in_the_market.run(), crowded.run());
    let want = numbered(&alone(1, 3, p, 300));
    assert_eq!(sent(&a, 3), want);
    assert_eq!(sent(&b, 3), want);
    assert!(
        trades(&b).len() > trades(&a).len(),
        "the taker traded with the flow: {} and {} trades",
        trades(&b).len(),
        trades(&a).len()
    );
}

/// A flow whose limits are tight sends nothing the venue would refuse: of everything the venue
/// says to it, no rejection is one of the rules it can foresee, and nothing is lost to the
/// throttle. Each attempt is an order sent or an order counted, and it says why the last was not
/// sent.
#[test]
fn a_flow_at_its_limits_sends_nothing_the_venue_would_refuse() {
    let p = Params {
        mean_gap: 2,
        max_offset: 8,
        max_size: 6,
        market_per_thousand: 400,
        max_walk: 3,
    };
    let mut m = flow_market(p, 300);
    m.flow_attrs = "max-resting = 3\nmax-in-flight = 2\nmax-position = 10\n".into();
    let run = m.run();
    for r in rejections(&run, 0) {
        assert!(
            matches!(
                (r.2, r.3),
                (Request::Cancel, Rejection::OrderUnknown) | (Request::Order, Rejection::Halted)
            ),
            "a rejection the flow could have foreseen: {r:?}"
        );
    }
    assert!(logged(&run, "market.throttled").is_empty(), "nothing lost");
    let orders = sent(&run, 2)
        .iter()
        .filter(|(_, m)| matches!(m, ToVenue::Order { .. }))
        .count();
    let unsent: usize = field(&run, 2, "not-sent").parse().expect("a count");
    let attempted = alone(1, 2, p, 300).len();
    assert!(unsent > 0, "the limits bit");
    assert_eq!(orders + unsent, attempted);
    let why = field(&run, 2, "last-reason");
    assert!(
        ["in-flight", "position-limit", "cash-range", "price-bound"].contains(&why.as_str()),
        "{why}"
    );
    // It cancelled to make room: at most the session's three rest at any time.
    assert!(
        sent(&run, 2)
            .iter()
            .any(|(_, m)| matches!(m, ToVenue::Cancel { .. }))
    );
}

/// A cancel of the oldest that crosses that order's last fill is rejected with `order-unknown`
/// and taken calmly: the flow goes on, and its next order is the one sent behind the cancel.
#[test]
fn a_cancel_that_crosses_a_fill_is_taken_calmly() {
    let p = Params {
        max_offset: 3,
        max_size: 3,
        ..Params::plain(20)
    };
    // A seed whose second timer comes at least eight ticks after the first.
    let (seed, first, second) = (1u64..)
        .find_map(|seed| {
            let a = alone(seed, 3, p, 200);
            (a.len() >= 3 && a[1].tick - a[0].tick >= 8).then(|| (seed, a[0], a[1]))
        })
        .expect("a seed");
    let price = first.price.expect("a limit order");
    // The taker hits the order at the second timer's tick, a tick before the cancel is there.
    let step = match first.side {
        Side::Sell => format!("{}:B,{price},{}", second.tick, first.quantity),
        Side::Buy => format!("{}:S,{price},{}", second.tick, first.quantity),
    };
    let mut m = market(vec![agent("taker", 1, &step)]);
    m.flow = true;
    m.end = 200;
    m.seed = seed;
    m.flow_config = p.text();
    m.flow_attrs = "max-resting = 1\n".into();
    let run = m.run();
    assert_eq!(
        sent(&run, 3)[..3],
        [
            (first.tick, first.order(1)),
            (
                second.tick,
                ToVenue::Cancel {
                    instrument: INSTRUMENT,
                    client_id: 1
                }
            ),
            (second.tick, second.order(2)),
        ]
    );
    let told: Vec<_> = venue_sent(&run, 1)
        .into_iter()
        .filter(|(at, _)| *at <= second.tick + 5)
        .collect();
    assert_eq!(
        told,
        [
            (0, instrument(1, 16)),
            (first.tick + 5, rested(1, first.quantity)),
            (
                second.tick + 1,
                filled(1, price, first.quantity, 0, Liquidity::Resting)
            ),
            (
                second.tick + 5,
                florn_domain_market::wire::FromVenue::Rejected {
                    instrument: INSTRUMENT,
                    client_id: 1,
                    request: Request::Cancel,
                    reason: Rejection::OrderUnknown,
                }
            ),
            (second.tick + 5, rested(2, second.quantity)),
        ]
    );
    // It went on: the flow's timers after the second are the model's.
    assert!(sent(&run, 3).len() > 3);
}

/// There is one model price: two flows walk it in the key order of their timers, and a shock
/// sets it before the timers of its tick.
#[test]
fn two_flows_walk_one_model_price() {
    let p = Params {
        max_walk: 4,
        market_per_thousand: 0,
        ..busy()
    };
    let q = Params {
        mean_gap: 5,
        max_walk: 2,
        ..p
    };
    let mut m = flow_market(p, 300);
    m.more_flows = vec![q.text()];
    m.changes = change(100, "model-price", "price", "150.00CR");
    let run = m.run();
    let mut flows = [Flow::new(1, 2, p, 300), Flow::new(1, 3, q, 300)];
    let (all, model) = attempts(&mut flows, &[(100, 15_000)]);
    let of = |id: u32| -> Vec<Attempt> {
        all.iter()
            .filter(|(f, _)| *f == id)
            .map(|(_, a)| *a)
            .collect()
    };
    assert!(of(2).len() > 10 && of(3).len() > 10);
    assert_eq!(sent(&run, 2), numbered(&of(2)));
    assert_eq!(sent(&run, 3), numbered(&of(3)));
    assert!(of(3).iter().any(|a| a.price.is_some_and(|p| p > 14_000)));
    assert_ne!(model, START);
    assert_eq!(
        field(&run, WORLD, "model-price"),
        format!("{}.{:02} CR", model / 100, model % 100)
    );
}

/// The flow's inspector (RFC 016 rule 14): its parameters, its orders, what it did not send with
/// the last reason, and the model price. The words "a seeded model, not a real market" are the
/// catalogue's (RFC 017 rule 9).
#[test]
fn the_flow_says_what_it_holds_and_what_it_did_not_send() {
    let p = Params {
        mean_gap: 10,
        max_offset: 4,
        max_size: 3,
        market_per_thousand: 0,
        max_walk: 0,
    };
    let mut m = flow_market(p, 100);
    // Halted from the start of the run's second half; the orders before rest.
    m.changes = change(50, "trading", "state", "halted");
    let run = m.run();
    let all = alone(1, 2, p, 100);
    let before: Vec<&Attempt> = all.iter().filter(|a| a.tick < 50).collect();
    let after = all.len() - before.len();
    assert!(!before.is_empty() && after > 1);
    let got = inspect(&run, 2);
    let value = |name: &str| {
        got.iter()
            .find(|(n, _)| n == name)
            .unwrap_or_else(|| panic!("no {name} in {got:?}"))
            .1
            .clone()
    };
    assert_eq!(value("kind"), "flow");
    assert_eq!(value("mean-gap"), "10 ticks");
    assert_eq!(value("max-offset"), "0.04 CR");
    assert_eq!(value("max-size"), "3");
    assert_eq!(value("market-orders-per-thousand"), "0");
    assert_eq!(value("max-walk"), "0.00 CR");
    assert_eq!(value("model-price"), "100.00 CR");
    assert_eq!(value("not-sent"), after.to_string());
    assert_eq!(value("last-reason"), "halted");
    assert_eq!(
        value("orders.columns"),
        "client-id|side|price|quantity|state"
    );
    let rows: Vec<String> = before
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let side = if a.side == Side::Buy { "buy" } else { "sell" };
            let price = a.price.expect("a limit order");
            format!(
                "{}|{side}|{}.{:02} CR|{}|resting",
                i + 1,
                price / 100,
                price % 100,
                a.quantity
            )
        })
        .collect();
    assert_eq!(value("orders"), rows.join(";"));
    // Looking changes nothing (RFC 001 rule 39).
    let twin = {
        let mut r = m.start();
        r.advance(Advance::ToTick(60));
        let _ = inspect(&r, 2);
        let _ = inspect(&r, VENUE);
        r.run_to_end();
        r
    };
    assert_eq!(twin.chain_hex(), run.chain_hex());
}

/// Orders in flight count against the position limit: a flow that sends every tick over a latency
/// of five, on a limit of six lots, would have the venue refuse what it sent before the first
/// arrived, were they not counted.
#[test]
fn orders_in_flight_count_against_the_position_limit() {
    let p = Params {
        mean_gap: 1,
        max_offset: 5,
        max_size: 3,
        market_per_thousand: 0,
        max_walk: 0,
    };
    let mut m = flow_market(p, 60);
    m.flow_attrs = "max-position = 6\nmax-in-flight = 8\nmax-resting = 50\n".into();
    let run = m.run();
    assert_eq!(rejections(&run, 0), []);
    let unsent: usize = field(&run, 2, "not-sent").parse().expect("a count");
    assert!(unsent > 10, "{unsent} orders not sent");
    assert_eq!(field(&run, 2, "last-reason"), "position-limit");
    let orders = sent(&run, 2).len();
    assert_eq!(orders + unsent, alone(1, 2, p, 60).len());
}
