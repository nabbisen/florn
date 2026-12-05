//! What no scenario reaches: a checked step that fails ends the run (RFC 016 rule 11;
//! `market.arithmetic`, RFC 015 rule 19), produced by the venue's fault-injection switch.

use std::collections::BTreeSet;

use florn_host::domain::{BuiltinEvent, Domain, EndRequest};
use florn_kernel::{Instant, Quotas, Sink};
use florn_model::{HostMaxima, Manifest};

use super::notice::Notice;
use crate::wire::{Side, ToVenue};
use crate::{CLASS_ARRIVAL, CLASS_REPORT, MarketDomain, VENUE};

const SCENARIO: &str = r#"florn = 1
name = "venue"
domains = ["core", "market"]

[time]
tick = "1ns"
end = "100ns"

[order]
tie = "by-identity"

[seed]
root = 1

[market]
bar-span = "10ns"

[[market.instruments]]
id = 7
name = "ACME"
currency = "CR"
price-step = "0.01CR"
min-price = "0.01CR"
max-price = "1000.00CR"

[modules.a]
sha256 = "0000000000000000000000000000000000000000000000000000000000000000"
contract = "florn:market/agent@0.1.0"

[[actors]]
id = 1
name = "venue"
kind = "builtin"
builtin = "market/venue"
ports = [{ id = 0, name = "s0", type = "market/session" }, { id = 1, name = "s1", type = "market/session" }]

[[actors]]
id = 2
name = "b"
kind = "module"
module = "a"
ports = [{ id = 0, name = "venue", type = "market/session" }]

[[actors]]
id = 3
name = "s"
kind = "module"
module = "a"
ports = [{ id = 0, name = "venue", type = "market/session" }]

[[connections]]
id = 100
name = "b"
type = "market/session"
ports = ["venue.s0", "b.venue"]
[connections.attrs]
latency = "5ns"

[[connections]]
id = 101
name = "s"
type = "market/session"
ports = ["venue.s1", "s.venue"]
[connections.attrs]
latency = "5ns"
"#;

fn arrive(market: &mut MarketDomain, port: u32, side: Side) {
    let order = ToVenue::Order {
        instrument: 7,
        client_id: 1,
        side,
        price: Some(10_000),
        quantity: 1,
    }
    .encode();
    let mut sink = Sink::new(Quotas::default(), vec![0, 1], vec![1, 2]);
    let message = BuiltinEvent::Message {
        port,
        payload: &order,
    };
    market.builtin(1, VENUE, &message, &mut sink);
    assert!(sink.refusal().is_none());
}

#[test]
fn a_failed_checked_step_says_so_and_ends_the_run() {
    let manifest = Manifest::parse(SCENARIO, &HostMaxima::native()).expect("loads");
    assert!(
        MarketDomain::new(Vec::new())
            .validate(&manifest)
            .iter()
            .all(|n| n.code == "market.tie-by-identity")
    );
    let mut market = MarketDomain::new(Vec::new());
    market.compose(&manifest, 1);
    let live = market.live.as_mut().expect("composed");
    live.venue.fail = Some("cash");
    arrive(&mut market, 0, Side::Buy);
    // Nothing has failed: a resting order checks no step.
    assert!(market.take_notices().is_empty());
    assert_eq!(market.end_requested(), None);
    arrive(&mut market, 1, Side::Sell);
    let notices = market.take_notices();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].code, "market.arithmetic");
    notices[0].check().expect("as catalogued");
    assert_eq!(market.end_requested(), Some(EndRequest::HostFault));
    // Each is told once.
    assert!(market.take_notices().is_empty());
    assert_eq!(market.end_requested(), None);
}

#[test]
fn a_notice_is_read_as_it_is_written() {
    let at = Instant {
        tick: 1 << 40,
        microstep: 7,
    };
    for notice in [
        Notice::Trading,
        Notice::Faulted { session: 101 },
        Notice::Throttled { session: 100, at },
    ] {
        assert_eq!(Notice::decode(&notice.encode()), Some(notice));
    }
    assert_eq!(Notice::decode(&[]), None);
    assert_eq!(Notice::decode(&[9; 17]), None);
}

/// Rule 3 as `deliver` gives it: a send within the bound is one arrival a latency later; the first
/// loss of an instant is one notice, back to its sender at twice the latency; the later losses of
/// that instant are nothing at all, which the instant's bound of rule 13 counts on.
#[test]
fn an_instant_that_loses_schedules_one_notice() {
    let manifest = Manifest::parse(SCENARIO, &HostMaxima::native()).expect("loads");
    let mut market = MarketDomain::new(Vec::new());
    market.compose(&manifest, 1);
    let order = [0; 40];
    let mut send = |tick| {
        let now = Instant { tick, microstep: 0 };
        let sent = market.deliver(now, 2, 1, 0, &order, &BTreeSet::new());
        sent.iter()
            .map(|d| (d.target, d.class, d.delay))
            .collect::<Vec<_>>()
    };
    let arrival = (1, CLASS_ARRIVAL, 5);
    let notice = (2, CLASS_REPORT, 10);
    for _ in 0..16 {
        assert_eq!(send(0), [arrival]);
    }
    assert_eq!(send(0), [notice]);
    assert!(send(0).is_empty());
    assert!(send(0).is_empty());
    assert_eq!(send(1), [notice]);
    assert!(send(1).is_empty());
}

// The market's checkpoint (RFC 016 rule 16; RFC 015 rule 20).

use super::bars::Bar;
use super::flow::Held;
use crate::wire::Level;

/// The market of the scenario above with a flow on a third session and a bound of two in flight
/// on the first.
fn flowing() -> String {
    let with_bound = SCENARIO.replace(
        "[connections.attrs]\nlatency = \"5ns\"\n\n[[connections]]\nid = 101",
        "[connections.attrs]\nlatency = \"5ns\"\nmax-in-flight = 2\n\n[[connections]]\nid = 101",
    );
    assert_ne!(with_bound, SCENARIO);
    let with_session = with_bound.replace(
        "{ id = 1, name = \"s1\", type = \"market/session\" }]",
        "{ id = 1, name = \"s1\", type = \"market/session\" }, { id = 2, name = \"s2\", type = \"market/session\" }]",
    );
    let with_price = with_session.replace(
        "max-price = \"1000.00CR\"\n",
        "max-price = \"1000.00CR\"\nmodel-price = \"100.00CR\"\n",
    );
    format!(
        "{with_price}\n[[actors]]\nid = 4\nname = \"flow\"\nkind = \"builtin\"\nbuiltin = \"market/flow\"\n\
         ports = [{{ id = 0, name = \"venue\", type = \"market/session\" }}]\n\
         [actors.config]\nmean-gap = \"10ns\"\nmax-walk = 3\n\n\
         [[connections]]\nid = 102\nname = \"flow\"\ntype = \"market/session\"\n\
         ports = [\"venue.s2\", \"flow.venue\"]\n[connections.attrs]\nlatency = \"5ns\"\n"
    )
}

fn composed(text: &str) -> MarketDomain {
    let manifest = Manifest::parse(text, &HostMaxima::native()).expect("loads");
    let mut market = MarketDomain::new(Vec::new());
    market.compose(&manifest, 1);
    assert!(market.live.is_some(), "composed");
    market
}

/// The market after a little of a run: orders resting on both sides, one that trades, a loss and
/// three timers of the flow.
fn driven() -> MarketDomain {
    let mut market = composed(&flowing());
    let mut sink = Sink::new(Quotas::default(), vec![0, 1, 2], vec![1, 2]);
    let mut order = |market: &mut MarketDomain, port, client_id, side, price, quantity| {
        let payload = ToVenue::Order {
            instrument: 7,
            client_id,
            side,
            price: Some(price),
            quantity,
        }
        .encode();
        let message = BuiltinEvent::Message {
            port,
            payload: &payload,
        };
        market.builtin(1, VENUE, &message, &mut sink);
    };
    order(&mut market, 0, 1, Side::Buy, 9_990, 3);
    order(&mut market, 0, 2, Side::Buy, 9_980, 2);
    order(&mut market, 1, 1, Side::Sell, 10_010, 4);
    order(&mut market, 1, 2, Side::Sell, 10_020, 1);
    order(&mut market, 1, 3, Side::Sell, 9_990, 1);
    for _ in 0..3 {
        let timer = BuiltinEvent::Timer { timer: 1 };
        market.builtin(4, crate::FLOW, &timer, &mut sink);
    }
    let now = Instant {
        tick: 3,
        microstep: 0,
    };
    for seq in 0..4 {
        market.deliver(now, 2, seq, 0, &[0; 40], &BTreeSet::new());
    }
    market
}

fn live(market: &mut MarketDomain) -> &mut super::Live {
    market.live.as_mut().expect("composed")
}

#[test]
fn what_is_exported_is_restored_and_exports_again() {
    let mut market = driven();
    let bytes = market.export();
    assert_eq!(bytes[0], 1, "a version byte first");
    let (flow, session) = {
        let live = live(&mut market);
        (
            live.flows[&4].held.len(),
            live.links[&100].traffic.not_sent(),
        )
    };
    assert!(flow > 0, "the flow has orders");
    assert!(session > 0, "the first session lost something");
    let mut fresh = composed(&flowing());
    assert!(fresh.restore(&bytes));
    assert_eq!(fresh.export(), bytes);
    for target in [1, 4, 100, 101, 102] {
        assert_eq!(
            format!("{:?}", fresh.inspect(target)),
            format!("{:?}", market.inspect(target)),
            "{target}"
        );
    }
}

/// A restore goes back as well as forward: the state replaces what there is, and what was waiting
/// to be said in the run left behind is not said in this one.
#[test]
fn a_restore_replaces_the_state_and_what_was_waiting() {
    let mut market = driven();
    let before = market.export();
    let mut sink = Sink::new(Quotas::default(), vec![0, 1, 2], vec![1, 2]);
    market.builtin(4, crate::FLOW, &BuiltinEvent::Timer { timer: 1 }, &mut sink);
    market.deliver(
        Instant {
            tick: 4,
            microstep: 0,
        },
        2,
        9,
        0,
        &[0; 40],
        &BTreeSet::new(),
    );
    assert_ne!(market.export(), before);
    live(&mut market).failed = true;
    assert!(market.restore(&before));
    assert_eq!(market.export(), before);
    assert_eq!(market.end_requested(), None);
    assert!(market.take_notices().is_empty());
}

/// A market that has no venue exports nothing and restores nothing but nothing.
#[test]
fn a_domain_without_a_venue_has_no_state() {
    let mut market = MarketDomain::new(Vec::new());
    assert!(market.export().is_empty());
    assert!(market.restore(&[]));
    assert!(!market.restore(&[1]));
}

/// Whether a fresh market takes what `change` makes of the driven market's state, and if it does
/// not, that it is as it was.
fn takes(text: &str, change: impl FnOnce(&mut super::Live)) -> bool {
    let mut market = driven();
    change(live(&mut market));
    let bytes = market.export();
    let mut fresh = composed(text);
    let before = fresh.export();
    let took = fresh.restore(&bytes);
    if !took {
        assert_eq!(fresh.export(), before, "a refusal changes nothing");
    }
    took
}

/// Each of these changes one thing of a state that is taken, and the state is refused.
#[test]
fn a_state_the_market_could_not_have_left_is_refused() {
    let text = flowing();
    assert!(takes(&text, |_| {}), "the state they change is taken");
    let now = |tick| Instant { tick, microstep: 0 };
    let held = |client_id, quantity, price| Held {
        client_id,
        side: Side::Buy,
        price: Some(price),
        quantity,
        cancelling: false,
    };
    type Change = Box<dyn FnOnce(&mut super::Live)>;
    let changes: Vec<(&str, Change)> = vec![
        (
            "a model price where there is none",
            Box::new(|l| l.model_price = None),
        ),
        (
            "a model price outside the bounds",
            Box::new(|l| l.model_price = Some(0)),
        ),
        (
            "published data outside the bounds",
            Box::new(|l| {
                l.published.bid = Some(Level {
                    price: 0,
                    quantity: 1,
                });
            }),
        ),
        (
            "a span that does not begin on its own",
            Box::new(|l| l.bars.start = 7),
        ),
        ("a span past the end", Box::new(|l| l.bars.start = 1_000)),
        (
            "a bar whose open is outside its range",
            Box::new(|l| {
                l.bars.current = Some(Bar {
                    open: 5,
                    high: 4,
                    low: 1,
                    close: 3,
                    volume: 1,
                    trades: 1,
                });
            }),
        ),
        (
            "a fault marked in one place",
            Box::new(|l| {
                l.links.get_mut(&100).unwrap().faulted = Some((1, 1));
            }),
        ),
        (
            "more in flight than the bound",
            Box::new(move |l| {
                let traffic = &mut l.links.get_mut(&100).unwrap().traffic;
                for _ in 0..3 {
                    traffic.admit(now(9), 10);
                }
            }),
        ),
        (
            "a loss after the last",
            Box::new(move |l| {
                let traffic = &mut l.links.get_mut(&101).unwrap().traffic;
                traffic.lose(now(5), 1);
                traffic.lose(now(3), 2);
            }),
        ),
        (
            "an order of the flow the next id has passed",
            Box::new(move |l| l.flows.get_mut(&4).unwrap().held.push(held(900, 1, 10_000))),
        ),
        (
            "an order of the flow with nothing left",
            Box::new(move |l| {
                let f = l.flows.get_mut(&4).unwrap();
                f.next_client_id = 1_000;
                f.held.push(held(900, 0, 10_000));
            }),
        ),
        (
            "an order of the flow larger than its session takes",
            Box::new(move |l| {
                let f = l.flows.get_mut(&4).unwrap();
                f.next_client_id = 1_000;
                f.held.push(held(900, 101, 10_000));
            }),
        ),
        (
            "an order of the flow outside the bounds",
            Box::new(move |l| {
                let f = l.flows.get_mut(&4).unwrap();
                f.next_client_id = 1_000;
                f.held.push(held(900, 1, 0));
            }),
        ),
        (
            "orders of the flow out of order",
            Box::new(move |l| {
                let f = l.flows.get_mut(&4).unwrap();
                f.next_client_id = 1_000;
                f.held.push(held(900, 1, 10_000));
                f.held.push(held(899, 1, 10_000));
            }),
        ),
        (
            "a next client id of none",
            Box::new(|l| {
                let f = l.flows.get_mut(&4).unwrap();
                f.held.clear();
                f.next_client_id = 0;
            }),
        ),
        (
            "a timer at the end",
            Box::new(|l| l.flows.get_mut(&4).unwrap().next = Some(1_000)),
        ),
    ];
    for (what, change) in changes {
        assert!(!takes(&text, change), "{what}");
    }
}

/// The state of a market is not the state of another: a scenario with no flow and one session
/// fewer does not take it.
#[test]
fn a_state_of_another_scenario_is_refused() {
    let bytes = driven().export();
    let mut other = composed(SCENARIO);
    let before = other.export();
    assert!(!other.restore(&bytes));
    assert_eq!(other.export(), before);
    // And the other way: a state of two sessions into three.
    let small_bytes = composed(SCENARIO).export();
    let mut fresh = composed(&flowing());
    assert!(!fresh.restore(&small_bytes));
}
