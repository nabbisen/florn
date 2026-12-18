//! A rejection reaches the timeline (RFC 016 rule 4, as amended by PR-71a; RFC 017 rule 6): for each
//! `rejected` the venue sends, the domain writes one notice `market.order-rejected` to the run's
//! log, as `market.throttled` is, with the session's owner, the `client-id`, the request and the
//! reason. It is not in the trace, the digest or the checkpoint: the log is not a run input.

mod market_kit;

use florn_conformance::scenario::Scenario;
use florn_conformance::{host, shipped};
use florn_domain_market::wire::{FromVenue, Rejection, Request};
use florn_host::Advance;
use market_kit::*;

/// The log's notices of a code: the tick and the parameters as text, an enumeration's value as its
/// name (the kit's `logged` writes it as its debug form, which other tests' expectations hold).
fn logged(run: &host::Host, code: &str) -> Vec<(u64, Vec<(String, String)>)> {
    run.log()
        .entries()
        .iter()
        .filter(|e| e.notification.code == code)
        .map(|e| {
            let n = &e.notification;
            n.check().unwrap_or_else(|e| panic!("{e:?}"));
            let params = n
                .params
                .iter()
                .map(|(k, v)| {
                    let v = match v {
                        florn_control::Value::Name(s) | florn_control::Value::Enum(s) => s.clone(),
                        florn_control::Value::Count(c) => c.to_string(),
                        other => panic!("{other:?}"),
                    };
                    (k.clone(), v)
                })
                .collect();
            (n.at.map_or(0, |a| a.tick), params)
        })
        .collect()
}

const CODE: &str = "market.order-rejected";

fn shipped_run(name: &str) -> host::Host {
    let s: Scenario = shipped::all()
        .into_iter()
        .map(|s| s.scenario)
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("the shipped scenario {name}"));
    host::run(&s)
}

fn notice(actor: &str, client_id: u64, request: &str, reason: &str) -> Vec<(String, String)> {
    pairs(&[
        ("actor", actor),
        ("client-id", &client_id.to_string()),
        ("request", request),
        ("reason", reason),
    ])
}

/// A cancel of an order that is not there: the venue answers at the tick the cancel arrives (10 sent,
/// 5 ticks of latency), and the notice is written there.
#[test]
fn a_cancel_of_an_order_that_is_not_there_is_a_notice_at_the_tick_the_venue_answers() {
    let run = market(vec![agent("a", 5, "10:C,99")]).run();
    assert_eq!(
        logged(&run, CODE),
        [(15, notice("a", 99, "cancel", "order-unknown"))]
    );
}

/// A halt by intervention at tick 20: the order sent at 30 arrives at 35 and is refused `halted`.
#[test]
fn an_order_into_a_halted_market_is_a_notice_with_the_halted_reason() {
    let mut run = market(vec![agent("a", 5, "10:B,10000,1;30:B,10001,1")]).start();
    run.advance(Advance::ToTick(20));
    run.intervene_map(None, WORLD, &content("trading", "state", "halted"))
        .expect("a halt");
    run.run_to_end();
    assert_eq!(
        logged(&run, CODE),
        [(35, notice("a", 2, "order", "halted"))]
    );
    // And the venue's message to the owner is the one the notice is written for.
    assert!(
        told(&run, 2).iter().any(|(at, m)| *at == 40
            && matches!(
                m,
                FromVenue::Rejected {
                    client_id: 2,
                    reason: Rejection::Halted,
                    ..
                }
            )),
        "{:?}",
        told(&run, 2)
    );
}

/// Each malformed form of `bad-layout` is one notice, in the order the venue sent them, with the
/// request its kind gives and the client id that could be read.
#[test]
fn every_rejected_message_is_one_notice_and_each_says_what_the_message_says() {
    let run = shipped_run("bad-layout");
    let sent: Vec<_> = venue_sent(&run, 0)
        .into_iter()
        .filter_map(|(at, m)| match m {
            FromVenue::Rejected {
                client_id,
                request,
                reason,
                ..
            } => Some((at, client_id, request, reason)),
            _ => None,
        })
        .collect();
    assert!(sent.len() >= 12, "{} rejections", sent.len());
    let notices = logged(&run, CODE);
    assert_eq!(notices.len(), sent.len());
    for ((at, client_id, request, reason), (tick, params)) in sent.iter().zip(&notices) {
        assert_eq!(tick, at);
        let name = params[0].1.clone();
        assert_eq!(
            *params,
            notice(&name, *client_id, request.name(), reason.name())
        );
    }
    assert!(notices.iter().any(
        |(_, p)| p[2].1 == Request::Unreadable.name() && p[3].1 == Rejection::Malformed.name()
    ));
}

/// An order that is accepted, rests, fills or is cancelled writes no such notice.
#[test]
fn an_order_the_venue_takes_is_no_notice() {
    let run = market(vec![agent("a", 5, "10:B,10000,5;10:C,1")]).run();
    assert!(logged(&run, CODE).is_empty());
}

const SECOND: u64 = 1_000_000_000;

/// The lab at seeds 1 to 8: one notice for each refusal the venue sends to any of its four
/// sessions, whatever its kind; the orders refused for the halt of 120 s to 130 s are notices at
/// the ticks the venue refused them; every other refusal is a cancel an execution overtook
/// (`order-unknown`, RFC 015 rule 14). Counts of each go to the request.
#[test]
fn the_lab_writes_one_notice_for_each_refusal_at_seeds_1_to_8() {
    let (halt, resume) = (120 * SECOND, 130 * SECOND);
    for seed in 1..=8 {
        let mut s = shipped::all()
            .into_iter()
            .map(|s| s.scenario)
            .find(|s| s.name == "market-lab")
            .expect("the lab");
        s.seed = seed;
        let run = host::run(&s);
        let mut sent = Vec::new();
        for session in 0..4 {
            for (tick, m) in venue_sent(&run, session) {
                if let FromVenue::Rejected {
                    request, reason, ..
                } = m
                {
                    sent.push((tick, request.name(), reason.name()));
                }
            }
        }
        let mut written: Vec<(u64, String, String)> = logged(&run, CODE)
            .into_iter()
            .map(|(tick, p)| (tick, p[2].1.clone(), p[3].1.clone()))
            .collect();
        sent.sort();
        written.sort();
        let sent: Vec<(u64, String, String)> = sent
            .into_iter()
            .map(|(t, a, b)| (t, a.to_string(), b.to_string()))
            .collect();
        assert_eq!(written, sent, "seed {seed}");
        let halted = written.iter().filter(|(_, _, r)| r == "halted").count();
        let gone = written
            .iter()
            .filter(|(_, q, r)| q == "cancel" && r == "order-unknown")
            .count();
        assert_eq!(
            halted + gone,
            written.len(),
            "seed {seed}: no other refusal"
        );
        // A halt refuses only an order already on its way when it comes (RFC 017 rule 8), so the
        // lab's own, at 120 s, may refuse none: at the shipped seed it refuses none (the story
        // says so), and the halt J8 asks a person to make at 151 s refuses one
        // (`market_lab_story.rs`).
        assert!(
            seed != 1 || halted == 0,
            "the lab's own halt refuses no order at the shipped seed"
        );
        assert!(
            written
                .iter()
                .filter(|(_, _, r)| r == "halted")
                .all(|(t, _, _)| (halt..resume).contains(t)),
            "seed {seed}"
        );
        eprintln!(
            "market-lab, seed {seed}: {} notices, {halted} halted, {gone} cancel order-unknown, log of {} entries",
            written.len(),
            run.log().entries().len()
        );
    }
}

/// The notice is the owner's: its scope is the actor that sent the request, which is how the
/// timeline places the row on the owner's line (the agent is actor 2, beside the venue, actor 1).
#[test]
fn the_notice_is_scoped_to_the_actor_that_sent_the_request() {
    let run = market(vec![agent("a", 5, "10:C,99")]).run();
    let scopes: Vec<_> = run
        .log()
        .entries()
        .iter()
        .filter(|e| e.notification.code == CODE)
        .map(|e| e.notification.scope.actor)
        .collect();
    assert_eq!(scopes, [Some(2)]);
}

/// The enumeration of the catalogue is the contract's `request`: order 1, cancel 2, unreadable 0,
/// listed in that order (RFC 007 section 4.5).
#[test]
fn the_catalogues_requests_are_the_contracts_in_its_order() {
    let (_, values) = florn_control::catalogue::ENUMERATIONS
        .iter()
        .find(|(set, _)| *set == "market-request")
        .expect("the set");
    let contract: Vec<&str> = [1, 2, 0]
        .into_iter()
        .map(|n| Request::of(n).expect("a request").name())
        .collect();
    assert_eq!(*values, contract);
}
