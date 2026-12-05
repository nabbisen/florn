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
