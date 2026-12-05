//! Sessions (RFC 015 rules 2 and 3): the connections of the market, who is on each end, and each
//! one's latency and limits, every limit with a maximum, over the scenario too.

use std::collections::BTreeSet;

use florn_control::{Code, Scope, Value};
use florn_model::manifest::{ActorKind, Connection, DomainValue, PortRef};
use florn_model::{Manifest, Param};

use super::{Notes, Time, name, text, ticks_text, time, written};
use crate::{FLOW, NAME, SESSION, VENUE};

/// The maxima over a scenario (rule 3).
const MAX_SESSIONS: u64 = 500;
const MAX_RESTING_SUM: u64 = 20_000;
const MAX_IN_FLIGHT_SUM: u64 = 5_000;

/// A count of rule 3: its key, its default and its largest value; the least is 1.
struct Count {
    key: &'static str,
    default: u32,
    most: u32,
}

const MAX_ORDER: Count = Count {
    key: "max-order",
    default: 100,
    most: u32::MAX,
};
const MAX_POSITION: Count = Count {
    key: "max-position",
    default: 1_000,
    most: u32::MAX,
};
const MAX_RESTING: Count = Count {
    key: "max-resting",
    default: 100,
    most: 1_000,
};
const MAX_IN_FLIGHT: Count = Count {
    key: "max-in-flight",
    default: 16,
    most: 1_000,
};

const ATTRS: &str = "latency, max-order, max-position, max-resting, max-in-flight";
const LATENCY: &str = "a time in whole ticks, such as 1ms";

/// A session's latency and limits (rule 3). A value that was refused is held at its default, so
/// that one mistake is told once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SessionLimits {
    /// Ticks, at least one.
    pub latency: u64,
    pub max_order: u32,
    pub max_position: u32,
    pub max_resting: u32,
    pub max_in_flight: u32,
}

/// One connection of the market.
pub(super) struct Session {
    pub connection: u32,
    /// The ports on it.
    pub ports: Vec<PortRef>,
    pub limits: SessionLimits,
    defaulted: Defaulted,
}

/// Which of a session's summed values are defaults: the scenario writes none, or what it writes
/// was refused (`market.sum-maximum` says how many are).
#[derive(Clone, Copy)]
struct Defaulted {
    max_resting: bool,
    max_in_flight: bool,
}

pub(super) struct Sessions(pub Vec<Session>);

impl Sessions {
    pub fn limits(&self) -> Vec<(u32, SessionLimits)> {
        self.0.iter().map(|s| (s.connection, s.limits)).collect()
    }
    /// The session an actor's port is on.
    pub fn of(&self, port: PortRef) -> Option<&Session> {
        self.0.iter().find(|s| s.ports.contains(&port))
    }
}

/// What stands on one end of a session.
#[derive(PartialEq)]
enum End {
    Venue,
    /// An agent or a flow: the session's owner.
    Owner,
    /// A built-in that can be neither.
    Other,
}

fn end(scenario: &Manifest, port: PortRef) -> End {
    match scenario.actor(port.actor).map(|a| &a.kind) {
        Some(ActorKind::Builtin(k)) if k == VENUE => End::Venue,
        Some(ActorKind::Builtin(k)) if k == FLOW => End::Owner,
        Some(ActorKind::Module(_)) => End::Owner,
        _ => End::Other,
    }
}

pub(super) fn read(scenario: &Manifest, notes: &mut Notes) -> Sessions {
    let mut sessions = Vec::new();
    let mut connected = BTreeSet::new();
    for (i, c) in scenario.connections.iter().enumerate() {
        if scenario.connection_domain(c) != NAME {
            continue;
        }
        connected.extend(c.ports.iter().map(|p| (p.actor, p.port)));
        let at = format!("connections[{i}]");
        if c.r#type.is_none() {
            let field = format!("{at}.type");
            notes.core(
                "manifest.missing-field",
                &field,
                vec![("field", Param::Text(field.clone()))],
            );
            continue;
        }
        ends(scenario, c, notes);
        let (limits, defaulted) = limits(scenario, c, &at, notes);
        sessions.push(Session {
            connection: c.id,
            ports: c.ports.clone(),
            limits,
            defaulted,
        });
    }
    // A session port on no session leads nowhere (rule 2).
    for a in &scenario.actors {
        for p in &a.ports {
            if p.r#type == SESSION && !connected.contains(&(a.id, p.id)) {
                notes.push(
                    Code::MarketSessionUnconnected,
                    Scope::port(a.id, p.id),
                    vec![name(&a.name), name(&p.name)],
                );
            }
        }
    }
    sums(scenario, &sessions, notes);
    instant_bound(scenario, &sessions, notes);
    Sessions(sessions)
}

/// A session's two ports are the venue's and an owner's.
fn ends(scenario: &Manifest, c: &Connection, notes: &mut Notes) {
    // A port of another type on a market connection is one the core has refused: the parser
    // allows one domain to a connection, and the market registers no other type. Nothing more
    // is said of that port; the others are held to their ends.
    let refused = |p: &PortRef| {
        scenario
            .port(p.actor, p.port)
            .is_some_and(|port| port.r#type != SESSION)
    };
    // The first port that is one too many on its end. The core refuses a connection of fewer
    // than two ports, so one with no such port and none refused has the venue's and an owner's.
    let (mut venue, mut owner) = (false, false);
    let misplaced =
        c.ports
            .iter()
            .copied()
            .filter(|p| !refused(p))
            .find(|p| match end(scenario, *p) {
                End::Venue => std::mem::replace(&mut venue, true),
                End::Owner => std::mem::replace(&mut owner, true),
                End::Other => true,
            });
    if let Some(p) = misplaced
        && let Some(port) = scenario.port(p.actor, p.port)
    {
        notes.push(
            Code::MarketSessionPorts,
            Scope::connection(c.id),
            vec![name(&c.name), name(&port.name), text(&port.r#type)],
        );
    }
}

fn limits(
    scenario: &Manifest,
    c: &Connection,
    at: &str,
    notes: &mut Notes,
) -> (SessionLimits, Defaulted) {
    let connection = || name(&c.name);
    let unknown = |notes: &mut Notes, field: String, key: &str| {
        notes.field(
            Code::MarketAttrUnknown,
            field,
            vec![connection(), name(key), text(ATTRS)],
        );
    };
    for key in c.attrs.keys() {
        if ![
            "latency",
            "max-order",
            "max-position",
            "max-resting",
            "max-in-flight",
        ]
        .contains(&key.as_str())
        {
            unknown(notes, format!("{at}.attrs.{key}"), key);
        }
    }
    // A session has no attribute of one end only.
    for (p, map) in &c.per_port {
        for key in map.keys() {
            unknown(
                notes,
                format!("{at}.attrs.per-port.{}.{}.{key}", p.actor, p.port),
                key,
            );
        }
    }

    // The value, and whether it is the default.
    let count = |count: Count, notes: &mut Notes| -> (u32, bool) {
        let field = format!("{at}.attrs.{}", count.key);
        match c.attrs.get(count.key) {
            None => (count.default, true),
            Some(DomainValue::Integer(n)) => match u32::try_from(*n) {
                Ok(v) if (1..=count.most).contains(&v) => (v, false),
                _ => {
                    notes.field(
                        Code::MarketAttrRange,
                        field,
                        vec![
                            connection(),
                            name(count.key),
                            text(n.to_string()),
                            text("1"),
                            text(count.most.to_string()),
                        ],
                    );
                    (count.default, true)
                }
            },
            Some(_) => {
                notes.field(
                    Code::MarketAttrType,
                    field,
                    vec![connection(), name(count.key), text("a whole number")],
                );
                (count.default, true)
            }
        }
    };
    let (max_order, _) = count(MAX_ORDER, notes);
    let (max_position, _) = count(MAX_POSITION, notes);
    let (max_resting, resting_default) = count(MAX_RESTING, notes);
    let (max_in_flight, in_flight_default) = count(MAX_IN_FLIGHT, notes);

    let limits = SessionLimits {
        latency: latency(scenario, c, at, notes),
        max_order,
        max_position,
        max_resting,
        max_in_flight,
    };
    let defaulted = Defaulted {
        max_resting: resting_default,
        max_in_flight: in_flight_default,
    };
    (limits, defaulted)
}

/// `latency`: required, at least one tick, and a round trip before the scenario's end.
fn latency(scenario: &Manifest, c: &Connection, at: &str, notes: &mut Notes) -> u64 {
    let tick = scenario.time.tick;
    let field = format!("{at}.attrs.latency");
    // Twice the latency is before the end: at most half of the last tick.
    let most = scenario.time.end.saturating_sub(1) / 2;
    let Some(value) = c.attrs.get("latency") else {
        notes.field(
            Code::MarketAttrMissing,
            field,
            vec![name(&c.name), name("latency"), text(LATENCY)],
        );
        return 1;
    };
    match time(value, tick) {
        Time::Ticks(n) if (1..=most).contains(&n) => return n,
        Time::Not => notes.field(
            Code::MarketAttrType,
            field,
            vec![name(&c.name), name("latency"), text(LATENCY)],
        ),
        Time::Ticks(_) | Time::Outside => notes.field(
            Code::MarketAttrRange,
            field,
            vec![
                name(&c.name),
                name("latency"),
                text(written(value)),
                text(ticks_text(1, tick)),
                text(ticks_text(most, tick)),
            ],
        ),
    }
    1
}

fn sums(scenario: &Manifest, sessions: &[Session], notes: &mut Notes) {
    // The sum of one limit over the sessions, and how many of what was added are defaults.
    let sum = |of: fn(&Session) -> (u32, bool)| {
        sessions
            .iter()
            .map(of)
            .fold((0, 0), |(sum, n), (v, default)| {
                (sum + u64::from(v), n + u64::from(default))
            })
    };
    let resting = sum(|s| (s.limits.max_resting, s.defaulted.max_resting));
    let in_flight = sum(|s| (s.limits.max_in_flight, s.defaulted.max_in_flight));
    for (key, (found, defaults), maximum) in [
        ("sessions", (sessions.len() as u64, 0), MAX_SESSIONS),
        ("max-resting", resting, MAX_RESTING_SUM),
        ("max-in-flight", in_flight, MAX_IN_FLIGHT_SUM),
    ] {
        if found > maximum {
            notes.push(
                Code::MarketSumMaximum,
                Scope::file(&scenario.name),
                vec![
                    name(key),
                    Value::Count(found),
                    Value::Count(maximum),
                    Value::Count(defaults),
                ],
            );
        }
    }
}

/// RFC 016 rule 13: the market's events at one instant, in the worst case, are
/// `F + D·(2·O + 5·F + 2·N)`, and half of the scenario's `events-per-instant` must hold them.
fn instant_bound(scenario: &Manifest, sessions: &[Session], notes: &mut Notes) {
    let sum =
        |of: fn(&Session) -> u32| -> u128 { sessions.iter().map(|s| u128::from(of(s))).sum() };
    let resting = sum(|s| s.limits.max_resting);
    let in_flight = sum(|s| s.limits.max_in_flight);
    let latencies: BTreeSet<u64> = sessions.iter().map(|s| s.limits.latency).collect();
    let sessions = sessions.len() as u128;
    // At most 500 sessions' counts, each at most 1,000: 128 bits hold it many times over.
    let needed = in_flight + latencies.len() as u128 * (2 * resting + 5 * in_flight + 2 * sessions);
    let allowed = scenario
        .order
        .events_per_instant
        .unwrap_or(florn_kernel::Config::default().events_per_instant);
    let limit = allowed / 2;
    if needed > u128::from(limit) {
        notes.push(
            Code::MarketInstantBound,
            Scope::file(&scenario.name),
            vec![
                Value::Count(u64::try_from(needed).unwrap_or(u64::MAX)),
                Value::Count(limit),
            ],
        );
    }
}
