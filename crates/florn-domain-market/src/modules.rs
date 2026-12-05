//! The market's checks of guest modules (RFC 015 rules 5 and 11): what makes a module an agent,
//! checked when the module is admitted, and the currency of an agent's money parameters, checked
//! in the start hook against the instrument's price step.

use std::collections::BTreeSet;

use florn_admission::manifest::{ModuleManifest, ParamType};
use florn_control::{Code, Notification, Scope, Value};
use florn_host::domain::Guest;
use florn_model::Quantity;
use florn_model::manifest::DomainValue;

use crate::{AGENT_WORLD, NAME, PriceStep, SESSION};

/// The one kind of the `[market]` table of a module (rule 11).
const AGENT_KIND: &str = "agent";

fn refused(code: Code, module: &str, values: Vec<Value>) -> Notification {
    let mut all = vec![Value::Name(module.into())];
    all.extend(values);
    code.notification(Scope::file(module), all)
}

/// Rule 11, for every module of the scenario: a module of another world has no session port; an
/// agent says it is one, has its one session port, and reports no floating point (FIN-012).
pub(crate) fn validate(module: &str, manifest: &ModuleManifest) -> Vec<Notification> {
    let sessions: Vec<_> = manifest.ports.iter().filter(|p| p.ty == SESSION).collect();
    let not_agent = || {
        refused(
            Code::MarketNotAgent,
            module,
            vec![Value::Text(manifest.kind.clone())],
        )
    };
    if manifest.world != AGENT_WORLD {
        return if sessions.is_empty() {
            Vec::new()
        } else {
            vec![not_agent()]
        };
    }
    let mut out = Vec::new();
    let one_session = matches!(sessions.as_slice(), [p] if p.min == 1 && p.max == 1);
    match manifest.domain_tables.get(NAME).and_then(|t| t.get("kind")) {
        Some(DomainValue::Text(kind)) if kind == AGENT_KIND => {
            if !one_session {
                out.push(not_agent());
            }
        }
        Some(other) => out.push(refused(
            Code::MarketKindUnknown,
            module,
            vec![Value::Text(match other {
                DomainValue::Text(s) => s.clone(),
                DomainValue::Integer(n) => n.to_string(),
                DomainValue::Decimal(s) => s.clone(),
                DomainValue::Boolean(b) => b.to_string(),
                DomainValue::List(_) => "a list".into(),
                DomainValue::Map(_) => "a table".into(),
            })],
        )),
        None => out.push(not_agent()),
    }
    for channel in &manifest.telemetry {
        for (field, ty) in &channel.fields {
            // The other field types are the floating-point one and `bytes`.
            let exact = matches!(
                ty,
                ParamType::Bool | ParamType::U64 | ParamType::S64 | ParamType::Text
            );
            if !exact {
                out.push(refused(
                    Code::MarketTelemetryFloat,
                    module,
                    vec![
                        Value::Name(channel.name.clone()),
                        Value::Name(field.clone()),
                    ],
                ));
            }
        }
    }
    out
}

/// Rule 5, from the start hook: an `integer` parameter of an agent whose unit is neither the
/// core's nor a declared domain's is in a currency, and its unit is the price step exactly, or
/// the agent would be off by a factor without knowing it. `taken` says of a symbol whether the
/// core or a declared domain has it.
pub(crate) fn check_money(
    guests: &[Guest],
    step: &PriceStep,
    taken: &BTreeSet<String>,
    is_core_unit: fn(&str) -> bool,
) -> Result<(), Box<Notification>> {
    let exact = |q: &Quantity| (q.negative, q.number.normalised(), q.unit.clone());
    let wanted = Quantity::parse(step.written()).ok().map(|q| exact(&q));
    for guest in guests.iter().filter(|g| g.world() == AGENT_WORLD) {
        for p in &guest.manifest().params {
            let (ParamType::Integer, Some(unit)) = (p.ty, p.unit.as_deref()) else {
                continue;
            };
            let found = Quantity::parse(unit).ok();
            if found
                .as_ref()
                .is_some_and(|q| is_core_unit(&q.unit) || taken.contains(&q.unit))
            {
                continue;
            }
            if found.map(|q| exact(&q)) != wanted {
                return Err(Box::new(refused(
                    Code::MarketParamUnit,
                    &guest.module,
                    vec![
                        Value::Name(p.name.clone()),
                        Value::Text(step.written().into()),
                    ],
                )));
            }
        }
    }
    Ok(())
}
