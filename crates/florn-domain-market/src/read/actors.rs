//! The built-ins (RFC 015 rule 7): exactly one venue, which takes no parameter, and any number of
//! flows, each on one session, with the parameters of its model.

use florn_control::{Code, Scope, Value};
use florn_host::OtherDomain;
use florn_model::manifest::{Actor, ActorKind, DomainValue, Port, PortRef};
use florn_model::{Manifest, Param};

use super::session::Sessions;
use super::{Notes, Source, Time, is_refused_by_the_core, name, text, ticks_text, time, written};
use crate::{FLOW, SESSION, VENUE};

const FLOW_KEYS: &str = "mean-gap, max-offset, max-size, market-orders-per-thousand, max-walk";
const MEAN_GAP: &str = "a time in whole ticks, such as 10ms";
/// The largest mean gap: a gap is drawn from `2 · mean − 1` ticks, which 64 bits must count.
const MAX_MEAN_GAP: u64 = 1 << 63;

/// A flow's parameters (rule 7). A value that was refused is held at its default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlowParams {
    /// Ticks, at least one.
    pub mean_gap: u64,
    pub max_offset: u32,
    pub max_size: u32,
    pub market_orders_per_thousand: u32,
    pub max_walk: u32,
}

pub(super) fn read(
    scenario: &Manifest,
    others: &[OtherDomain],
    sessions: &Sessions,
    notes: &mut Notes,
) -> Vec<(u32, FlowParams)> {
    let mut venues = 0;
    let mut flows = Vec::new();
    for (i, a) in scenario.actors.iter().enumerate() {
        let ActorKind::Builtin(kind) = &a.kind else {
            continue;
        };
        // A port the core has refused is told once, by the core.
        let refused = a
            .ports
            .iter()
            .any(|p| is_refused_by_the_core(&p.r#type, scenario, others));
        let ports = || {
            a.ports
                .iter()
                .enumerate()
                .filter(|(_, p)| !is_refused_by_the_core(&p.r#type, scenario, others))
        };
        if kind == VENUE {
            venues += 1;
            port_types(i, a, ports(), sessions, notes);
            for key in a.config.keys() {
                param_unknown(notes, i, a, key, "no parameter");
            }
        } else if kind == FLOW {
            port_types(i, a, ports(), sessions, notes);
            if !refused && a.ports.len() != 1 {
                notes.core(
                    "module.port-count",
                    &format!("actors[{i}].ports"),
                    vec![
                        ("actor", Param::Identity(a.id)),
                        ("kind", Param::Name(SESSION.into())),
                        ("found", Param::Count(a.ports.len() as u64)),
                        ("min", Param::Count(1)),
                        ("max", Param::Count(1)),
                    ],
                );
            }
            flows.push((a.id, flow(scenario, i, a, sessions, notes)));
        }
    }
    if venues != 1 {
        notes.push(
            Code::MarketVenueCount,
            Scope::file(&scenario.name),
            vec![Value::Count(venues)],
        );
    }
    flows
}

/// A port of another type on a venue or a flow, which the core accepts: its own types, and
/// another declared domain's. It is the core's `module.port-type-unknown`.
fn port_types<'a>(
    index: usize,
    a: &Actor,
    ports: impl Iterator<Item = (usize, &'a Port)>,
    sessions: &Sessions,
    notes: &mut Notes,
) {
    for (j, p) in ports {
        let on_a_session = sessions
            .of(PortRef {
                actor: a.id,
                port: p.id,
            })
            .is_some();
        if p.r#type != SESSION && !on_a_session {
            notes.core(
                "module.port-type-unknown",
                &format!("actors[{index}].ports[{j}].type"),
                vec![
                    ("actor", Param::Identity(a.id)),
                    ("port", Param::Name(p.name.clone())),
                    ("type", Param::Text(p.r#type.clone())),
                ],
            );
        }
    }
}

fn param_unknown(notes: &mut Notes, index: usize, a: &Actor, key: &str, expected: &str) {
    notes.field(
        Code::MarketParamUnknown,
        format!("actors[{index}].config.{key}"),
        vec![name(&a.name), name(key), text(expected)],
    );
}

fn flow(
    scenario: &Manifest,
    index: usize,
    a: &Actor,
    sessions: &Sessions,
    notes: &mut Notes,
) -> FlowParams {
    for key in a.config.keys() {
        if !FLOW_KEYS.split(", ").any(|k| k == key) {
            param_unknown(notes, index, a, key, FLOW_KEYS);
        }
    }
    // The largest order is the session's: without a session there is none to hold it to.
    let max_order = a
        .ports
        .iter()
        .find_map(|p| {
            sessions.of(PortRef {
                actor: a.id,
                port: p.id,
            })
        })
        .map_or(u32::MAX, |s| s.limits.max_order);

    let field = |key: &str| format!("actors[{index}].config.{key}");
    let wrong_type = |notes: &mut Notes, key: &str, expected: &str| {
        notes.field(
            Code::MarketParamType,
            field(key),
            vec![name(&a.name), name(key), text(expected)],
        );
    };
    let out_of_range = |notes: &mut Notes, key: &str, found: String, ends: (String, String)| {
        let source = Source::of(a.config.get(key));
        notes.field(
            Code::MarketParamRange,
            field(key),
            vec![
                name(&a.name),
                name(key),
                text(found),
                source.value(),
                text(ends.0),
                text(ends.1),
            ],
        );
    };

    let tick = scenario.time.tick;
    let mean_gap = match a.config.get("mean-gap") {
        None => {
            notes.field(
                Code::MarketParamMissing,
                field("mean-gap"),
                vec![name(&a.name), name("mean-gap"), text(MEAN_GAP)],
            );
            1
        }
        Some(v) => match time(v, tick) {
            Time::Ticks(n) if (1..=MAX_MEAN_GAP).contains(&n) => n,
            Time::Not => {
                wrong_type(notes, "mean-gap", MEAN_GAP);
                1
            }
            Time::Ticks(_) | Time::Outside => {
                out_of_range(
                    notes,
                    "mean-gap",
                    written(v),
                    (ticks_text(1, tick), ticks_text(MAX_MEAN_GAP, tick)),
                );
                1
            }
        },
    };

    // The default of a count is held to its range too: `max-size` of 10 on a session that takes
    // no order above 5 is refused, and not lowered in silence.
    let count = |notes: &mut Notes, key: &str, default: u32, least: u32, most: u32| -> u32 {
        let value = a.config.get(key);
        let n = match value {
            None => i64::from(default),
            Some(DomainValue::Integer(n)) => *n,
            Some(_) => {
                wrong_type(notes, key, "a whole number");
                return default.min(most);
            }
        };
        match u32::try_from(n) {
            Ok(v) if (least..=most).contains(&v) => v,
            _ => {
                out_of_range(
                    notes,
                    key,
                    n.to_string(),
                    (least.to_string(), most.to_string()),
                );
                default.min(most)
            }
        }
    };
    FlowParams {
        mean_gap,
        max_offset: count(notes, "max-offset", 10, 1, 1_000),
        max_size: count(notes, "max-size", 10, 1, max_order),
        market_orders_per_thousand: count(notes, "market-orders-per-thousand", 100, 0, 1_000),
        max_walk: count(notes, "max-walk", 0, 0, 1_000),
    }
}
