//! The profit and loss table of RFC 017 rules 5 and 6, worked by hand: a maker long 12 lots with a
//! gain of 40.00 CR, a taker that faulted at tick 150 short 3 with a loss of 12.50 CR, a follower
//! even, and the flow's two rows below them.
use super::*;
use crate::market::tests::*;
use florn_control::message::ActorSummary;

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
        name: "profit".into(),
        sha256: String::new(),
        tick: "1ns".into(),
        end: 1000,
        tie: "by-identity".into(),
        seed: 1,
        actors: vec![
            actor(1, "venue", Some("market/venue")),
            actor(2, "maker", None),
            actor(3, "taker", None),
            actor(4, "follower", None),
            actor(5, "flow-a", Some("market/flow")),
            actor(6, "flow-b", Some("market/flow")),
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

const COLUMNS: [&str; 9] = [
    "owner",
    "state",
    "faulted-at",
    "position",
    "cash",
    "profit-and-loss",
    "resting",
    "in-flight",
    "not-sent",
];

/// A session's row as the venue writes it.
fn session(
    owner: &str,
    faulted: Option<u64>,
    position: i64,
    profit: InspectCell,
) -> Vec<InspectCell> {
    vec![
        text(owner),
        text(if faulted.is_some() { "faulted" } else { "" }),
        faulted.map_or_else(|| text(""), ticks),
        count(position),
        money(-12_345),
        profit,
        count(0),
        count(0),
        count(0),
    ]
}

fn venue_with(rows: Vec<Vec<InspectCell>>) -> Inspection {
    venue(vec![table("sessions", &COLUMNS, rows)])
}

fn gain(steps: i64) -> Profit {
    Profit::Amount(Amount {
        value: steps,
        scale: STEP,
        unit: "CR".into(),
    })
}

fn rows() -> Vec<Vec<InspectCell>> {
    vec![
        session("maker", None, 12, money(4_000)),
        session("taker", Some(150), -3, money(-1_250)),
        session("flow-a", None, 0, money(0)),
        session("follower", None, 0, money(0)),
        session("flow-b", None, 7, money(310)),
    ]
}

#[test]
fn the_agents_come_first_in_the_venues_order_and_the_flows_below_them() {
    let t = Table::of(&venue_with(rows()), &scenario());
    let names = |r: &[Row]| r.iter().map(|r| r.owner.clone()).collect::<Vec<_>>();
    assert_eq!(names(&t.agents), ["maker", "taker", "follower"]);
    assert_eq!(names(&t.flows), ["flow-a", "flow-b"]);
}

#[test]
fn a_row_holds_the_position_and_the_profit_as_the_venue_wrote_them() {
    let t = Table::of(&venue_with(rows()), &scenario());
    assert_eq!(t.agents[0].position, 12);
    assert_eq!(t.agents[0].profit, gain(4_000));
    assert_eq!(t.agents[1].position, -3);
    assert_eq!(t.agents[1].profit, gain(-1_250));
}

#[test]
fn a_faulted_agent_has_its_time_and_keeps_its_position_and_profit_as_at_the_fault() {
    let t = Table::of(&venue_with(rows()), &scenario());
    assert_eq!(t.agents[0].faulted, None);
    assert_eq!(t.agents[1].faulted, Some(150));
    assert_eq!(t.agents[1].position, -3);
    assert_eq!(t.agents[1].profit, gain(-1_250));
}

#[test]
fn before_the_first_trade_every_profit_is_no_price_yet_and_never_zero() {
    let none = vec![
        session("maker", None, 0, text("no price yet")),
        session("flow-a", None, 0, text("no price yet")),
    ];
    let t = Table::of(&venue_with(none), &scenario());
    assert_eq!(t.agents[0].profit, Profit::NoPriceYet);
    assert_eq!(t.flows[0].profit, Profit::NoPriceYet);
    assert_ne!(t.agents[0].profit, gain(0));
}

#[test]
fn rows_are_never_ranked() {
    // The venue lists the taker's loss between a gain and an even row; the table keeps it there.
    let t = Table::of(&venue_with(rows()), &scenario());
    let profits: Vec<_> = t.agents.iter().map(|r| r.profit.clone()).collect();
    assert_eq!(profits, [gain(4_000), gain(-1_250), gain(0)]);
}

#[test]
fn a_venue_with_no_sessions_table_gives_an_empty_table() {
    assert_eq!(Table::of(&venue(Vec::new()), &scenario()), Table::default());
}

#[test]
fn an_owner_the_scenario_does_not_name_is_an_agent() {
    let t = Table::of(
        &venue_with(vec![session("stranger", None, 1, money(5))]),
        &scenario(),
    );
    assert_eq!(t.agents.len(), 1);
    assert!(t.flows.is_empty());
}
