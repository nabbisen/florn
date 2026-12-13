//! The trade history of RFC 017 rule 2 and the one owner of RFC 015 rule 8's `trade` row.
use super::*;
use florn_control::At;
use florn_control::message::{ActorSummary, ReportEntry};

fn actor(id: u32, name: &str, builtin: Option<&str>) -> ActorSummary {
    ActorSummary {
        id,
        name: name.into(),
        module: builtin.is_none().then(|| name.into()),
        class: "default".into(),
        ports: Vec::new(),
        config: Vec::new(),
        builtin: builtin.map(Into::into),
    }
}

fn scenario() -> ScenarioSummary {
    ScenarioSummary {
        name: "trades".into(),
        sha256: String::new(),
        tick: "1ns".into(),
        end: 1000,
        tie: "by-identity".into(),
        seed: 1,
        actors: vec![
            actor(1, "venue", Some("market/venue")),
            actor(2, "maker", None),
            actor(5, "flow", Some("market/flow")),
        ],
        connections: Vec::new(),
        modules: Vec::new(),
        missing_modules: Vec::new(),
        domains: vec!["core".into(), "market".into()],
        changes: Vec::new(),
        classes: Vec::new(),
        limits: Vec::new(),
        tables: Vec::new(),
        views: String::new(),
    }
}

fn payload(price: i64, quantity: u64, buyer: u64, seller: u64, side: u64) -> Vec<u8> {
    let mut out = price.to_le_bytes().to_vec();
    for w in [quantity, buyer, seller, side] {
        out.extend_from_slice(&w.to_le_bytes());
    }
    out
}

fn entry(tick: u64, target: u32, channel: u32, payload: Option<Vec<u8>>) -> TraceEntry {
    TraceEntry::Handled {
        at: At { tick, microstep: 0 },
        class: 9,
        origin: 2,
        seq: 0,
        target,
        metered: 0,
        draws: 0,
        effects: 1,
        sends: Vec::new(),
        reports: vec![ReportEntry {
            seq: 0,
            channel,
            len: 40,
            payload,
        }],
    }
}

#[test]
fn a_trade_report_is_its_price_lots_owners_and_the_incoming_side() {
    let t = Trade::decode(77, &payload(10_010, 4, 2, 5, 1)).unwrap();
    assert_eq!(
        t,
        Trade {
            tick: 77,
            price: 10_010,
            quantity: 4,
            buyer: 2,
            seller: 5,
            aggressor: Aggressor::Buy
        }
    );
    assert_eq!(
        t.owners(),
        Owners::Two {
            buyer: 2,
            seller: 5
        }
    );
}

#[test]
fn a_flow_that_trades_with_itself_is_one_owner_not_two() {
    // RFC 016 rule 8: a flow's order meets its own; the report names the one identity twice.
    let t = Trade::decode(9, &payload(10_000, 1, 5, 5, 2)).unwrap();
    assert_eq!(t.owners(), Owners::One(5));
    assert_eq!(t.aggressor, Aggressor::Sell);
}

#[test]
fn a_side_that_is_neither_buy_nor_sell_and_a_short_report_are_not_trades() {
    assert_eq!(Trade::decode(1, &payload(1, 1, 1, 2, 0)), None);
    assert_eq!(Trade::decode(1, &payload(1, 1, 1, 2, 3)), None);
    assert_eq!(Trade::decode(1, &payload(1, 1, 1, 2, 1)[..39]), None);
}

#[test]
fn the_trades_of_a_window_are_the_venues_trade_reports_in_order() {
    let window = [
        entry(10, 1, 1, Some(payload(100, 1, 2, 5, 1))),
        // A bar report of the venue, a trade-looking report of another actor, and a report
        // without its payload are not trades.
        entry(20, 1, 2, Some(payload(1, 1, 1, 1, 1))),
        entry(21, 2, 1, Some(payload(1, 1, 1, 1, 1))),
        entry(22, 1, 1, None),
        entry(30, 1, 1, Some(payload(101, 2, 5, 5, 2))),
    ];
    let got = of_window(&scenario(), &window);
    assert_eq!(got.len(), 2);
    assert_eq!((got[0].tick, got[0].price), (10, 100));
    assert_eq!((got[1].tick, got[1].owners()), (30, Owners::One(5)));
}

#[test]
fn a_scenario_without_a_venue_has_no_trades() {
    let mut s = scenario();
    s.actors
        .retain(|a| a.builtin.as_deref() != Some("market/venue"));
    assert_eq!(
        of_window(&s, &[entry(1, 1, 1, Some(payload(1, 1, 1, 2, 1)))]),
        []
    );
}

#[test]
fn an_owner_is_its_name_or_its_identity_when_the_scenario_has_none() {
    let s = scenario();
    assert_eq!(owner_name(&s, 2), "maker");
    assert_eq!(owner_name(&s, 99), "99");
}
