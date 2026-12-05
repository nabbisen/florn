//! Reading a scenario's market: one pass over the `[market]` table, the sessions and the
//! built-ins that yields what the domain composes and every refusal, with the codes of RFC 015
//! rule 19. One reading serves `validate` and `compose`, so that what is checked is what runs.

use std::collections::BTreeSet;

use florn_control::{Code, Notification, Scope, Value};
use florn_host::domain::{change_unsupported, refusal};
use florn_host::{FaultPolicy, OtherDomain};
use florn_model::manifest::{ChangeTarget, DomainValue, TiePolicy, domain_of};
use florn_model::{Manifest, Param, Quantity, QuantityRefusal, TickLength};

use crate::{NAME, SESSION};

mod actors;
mod session;
mod table;

pub use actors::FlowParams;
pub use session::SessionLimits;
pub use table::Instrument;

/// What a scenario says of its market. Present whenever the scenario was read; a part that was
/// refused is absent from it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    faulted_policy: FaultPolicy,
    bar_span: u64,
    instrument: Option<Instrument>,
    sessions: Vec<(u32, SessionLimits)>,
    flows: Vec<(u32, FlowParams)>,
}

impl Config {
    /// `faulted-policy` (rule 4).
    pub fn faulted_policy(&self) -> FaultPolicy {
        self.faulted_policy
    }
    /// The ticks one price bar covers (rule 4).
    pub fn bar_span(&self) -> u64 {
        self.bar_span
    }
    /// The one instrument (rule 4; decision D1).
    pub fn instrument(&self) -> Option<&Instrument> {
        self.instrument.as_ref()
    }
    /// Every session's limits, by the connection's identity (rule 3).
    pub fn sessions(&self) -> &[(u32, SessionLimits)] {
        &self.sessions
    }
    /// Every flow's parameters, by the actor's identity (rule 7).
    pub fn flows(&self) -> &[(u32, FlowParams)] {
        &self.flows
    }
}

/// The refusals and warnings of one reading, in the order found.
struct Notes(Vec<Notification>);

impl Notes {
    fn push(&mut self, code: Code, scope: Scope, values: Vec<Value>) {
        self.0.push(code.notification(scope, values));
    }
    fn field(&mut self, code: Code, field: impl Into<String>, values: Vec<Value>) {
        self.push(code, Scope::field(field), values);
    }
    /// A refusal of the core's own codes at a field.
    fn core(&mut self, code: &str, field: &str, params: Vec<(&'static str, Param)>) {
        self.0.push(refusal(code, field, params));
    }
}

fn name(text: &str) -> Value {
    Value::Name(text.into())
}

fn text(text: impl Into<String>) -> Value {
    Value::Text(text.into())
}

/// Whether a refused value is the scenario's or the one its key takes when it is not written: a
/// person who never wrote the key is not left looking for it (`enum(value-source)`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    AsWritten,
    TheDefault,
}

impl Source {
    fn of<T>(written: Option<T>) -> Self {
        match written {
            Some(_) => Self::AsWritten,
            None => Self::TheDefault,
        }
    }
    fn value(self) -> Value {
        Value::Enum(
            match self {
                Self::AsWritten => "as-written",
                Self::TheDefault => "the-default",
            }
            .into(),
        )
    }
}

/// A value as the scenario writes it, for a message.
fn written(v: &DomainValue) -> String {
    match v {
        DomainValue::Integer(n) => n.to_string(),
        DomainValue::Decimal(s) | DomainValue::Text(s) => s.clone(),
        DomainValue::Boolean(b) => b.to_string(),
        DomainValue::List(_) => "a list".into(),
        DomainValue::Map(_) => "a table".into(),
    }
}

/// Ticks as a time a person can write: `599ns`.
fn ticks_text(ticks: u64, tick: TickLength) -> String {
    let unit = &tick.as_str()[1..];
    format!("{ticks}{unit}")
}

/// A time read where a time is expected.
#[derive(Debug, PartialEq, Eq)]
enum Time {
    /// A whole number of ticks, zero or more.
    Ticks(u64),
    /// Below zero, or more ticks than 64 bits count: outside every range.
    Outside,
    /// No time, or not a whole number of ticks.
    Not,
}

fn time(v: &DomainValue, tick: TickLength) -> Time {
    let DomainValue::Text(s) = v else {
        return Time::Not;
    };
    match Quantity::classify_signed(s) {
        Ok(q) => match q.to_ticks(tick) {
            Ok(Some(0)) => Time::Ticks(0),
            Ok(Some(n)) if !q.negative => Time::Ticks(n),
            Ok(_) => Time::Outside,
            Err(_) => Time::Not,
        },
        Err(QuantityRefusal::OutOfRange { unit, .. })
            if Quantity::time_unit_femto_exponent(&unit).is_some() =>
        {
            Time::Outside
        }
        Err(_) => Time::Not,
    }
}

/// A unit of the core (RFC 004 rules 25 and 26).
pub(crate) fn is_core_unit(symbol: &str) -> bool {
    Quantity::time_unit_femto_exponent(symbol).is_some()
        || matches!(symbol, "B" | "KiB" | "MiB" | "GiB")
}

/// The other domains the scenario declares, of those the Host holds.
fn declared<'a>(
    scenario: &'a Manifest,
    others: &'a [OtherDomain],
) -> impl Iterator<Item = &'a OtherDomain> {
    others
        .iter()
        .filter(|o| scenario.domains.iter().any(|d| d == o.name))
}

/// The unit symbols of the other domains the scenario declares.
pub(crate) fn declared_units(scenario: &Manifest, others: &[OtherDomain]) -> BTreeSet<String> {
    declared(scenario, others)
        .flat_map(|o| o.units.iter().map(|u| u.symbol.to_string()))
        .collect()
}

/// Whether `symbol` is a unit of the core or of a domain the scenario declares (rule 5).
fn is_taken(symbol: &str, scenario: &Manifest, others: &[OtherDomain]) -> bool {
    is_core_unit(symbol)
        || declared(scenario, others).any(|o| o.units.iter().any(|u| u.symbol == symbol))
}

/// Whether the core refuses a port of this type (`reference.unresolved`): a type of a domain
/// that does not register it. The market says nothing more of such a port.
fn is_refused_by_the_core(port_type: &str, scenario: &Manifest, others: &[OtherDomain]) -> bool {
    match domain_of(port_type) {
        "core" => false,
        NAME => port_type != SESSION,
        _ => !declared(scenario, others).any(|o| o.port_types.contains(&port_type)),
    }
}

/// Read the market of `scenario`. Nothing is read of a scenario that does not declare the domain.
pub(crate) fn read(
    scenario: &Manifest,
    others: &[OtherDomain],
) -> (Option<Config>, Vec<Notification>) {
    if !scenario.domains.iter().any(|d| d == NAME) {
        return (None, Vec::new());
    }
    let mut notes = Notes(Vec::new());
    let table = table::read(scenario, others, &mut notes);
    let sessions = session::read(scenario, &mut notes);
    let flows = actors::read(scenario, others, &sessions, &mut notes);
    changes(scenario, &mut notes);
    // Rule 10: a warning, since the policy is the author's explicit choice.
    if scenario.order.tie == TiePolicy::ByIdentity {
        notes.push(
            Code::MarketTieByIdentity,
            Scope::file(&scenario.name),
            vec![],
        );
    }
    let config = Config {
        faulted_policy: table.faulted_policy,
        bar_span: table.bar_span,
        instrument: table.instrument,
        sessions: sessions.limits(),
        flows,
    };
    (Some(config), notes.0)
}

/// No change reaches the market yet (the intervention kinds of rule 16 are not here): each one
/// would do nothing, which RFC 004 rule 20 refuses. A change that carries a `kind` of its own is
/// read by the Host as a request is.
fn changes(scenario: &Manifest, notes: &mut Notes) {
    for (i, change) in scenario.changes.iter().enumerate() {
        if change.hashed_kind().is_some() {
            continue;
        }
        let target = match &change.target {
            ChangeTarget::World(n) => scenario
                .domains
                .get(*n as usize)
                .filter(|d| *d == NAME)
                .map(|_| format!("world:{NAME}")),
            ChangeTarget::Connection(id) => scenario
                .connection(*id)
                .filter(|c| scenario.connection_domain(c) == NAME)
                .map(|c| c.name.clone()),
            ChangeTarget::Actor(_) => None,
        };
        if let Some(target) = target {
            notes
                .0
                .push(change_unsupported(format!("changes[{i}].target"), &target));
        }
    }
}
