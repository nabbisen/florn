//! The market domain (RFC 015 and RFC 016) over the domain interface of `florn-host`: sessions
//! of type `market/session` between a venue and the agents and flows that trade with it, one
//! instrument whose prices and money are integers, and the checks of RFC 015 rules 1 to 6, 9, 10
//! and 19 on a scenario.
//!
//! An agent is a guest of the world [`AGENT_WORLD`] (rule 11), and what it exchanges with the
//! venue is read by [`wire`] (rule 12).
//!
//! The domain is **discrete** (RFC 001 section 1.1): every value it computes is an integer, and
//! nothing here uses floating point (FIN-012). The kernel knows nothing of this crate (ARCH-006).
//!
//! What the venue and the flow do (RFC 016) is not here yet: a market scenario is checked and
//! composed, and nothing travels on its sessions. The units that add it are in
//! `rfcs/handoffs/015-market-domain/task-breakdown-pr-plan.md`.
#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use florn_admission::manifest::ModuleManifest;
use florn_control::{Ends, Notification, Scope, Severity, Value};
use florn_host::domain::{Action, BuiltinEvent, Domain, DomainEvent, DomainWorld, Guest};
use florn_host::{CallIn, FaultPolicy, OtherDomain};
use florn_kernel::{Delivery, Identity, Instant, Sink};
use florn_model::Manifest;
use florn_model::manifest::DomainMap;

mod modules;
mod money;
mod read;
pub mod venue;
pub mod wire;

pub use money::PriceStep;
pub use read::{Config, FlowParams, Instrument, SessionLimits};

pub const NAME: &str = "market";
/// The port type and the connection type (RFC 015 rule 2).
pub const SESSION: &str = "market/session";
/// The world of an agent (rule 11): the core world under the market's name.
pub const AGENT_WORLD: &str = "florn:market/agent@0.1.0";
/// The built-in kinds (rule 7).
pub const VENUE: &str = "market/venue";
pub const FLOW: &str = "market/flow";
/// The classes (rule 9): a message reaches the venue, a message reaches an agent or a flow, the
/// venue acts on news from outside the book.
pub const CLASS_ARRIVAL: u8 = 9;
pub const CLASS_REPORT: u8 = 10;
pub const CLASS_NOTICE: u8 = 11;

/// The market domain's state for one run.
#[derive(Clone, Debug)]
pub struct MarketDomain {
    others: Vec<OtherDomain>,
    config: Option<Config>,
    /// The unit symbols of the other domains the composed scenario declares (rule 5).
    taken: BTreeSet<String>,
}

impl MarketDomain {
    /// The domain beside the other domains the Host holds. A currency is read by the market and
    /// registered by nobody, so a symbol that is a unit of a domain the scenario declares is
    /// refused (rule 5); a port of a type no declared domain registers is the core's to refuse,
    /// and the market says nothing more of it. A Host registers the market with
    /// [`Domains::with_others`](florn_host::Domains::with_others), which tells it of all of them.
    pub fn new(others: Vec<OtherDomain>) -> Self {
        Self {
            others,
            config: None,
            taken: BTreeSet::new(),
        }
    }

    /// What the scenario says of the market, once composed.
    pub fn config(&self) -> Option<&Config> {
        self.config.as_ref()
    }
}

impl Domain for MarketDomain {
    fn name(&self) -> &'static str {
        NAME
    }

    fn connection_types(&self) -> Vec<&'static str> {
        vec![SESSION]
    }

    fn port_types(&self) -> Vec<&'static str> {
        vec![SESSION]
    }

    fn builtin_kinds(&self) -> Vec<&'static str> {
        vec![VENUE, FLOW]
    }

    fn classes(&self) -> Vec<(u8, &'static str)> {
        vec![
            (CLASS_ARRIVAL, "arrival"),
            (CLASS_REPORT, "report"),
            (CLASS_NOTICE, "notice"),
        ]
    }

    /// The agent's world adds no import and no export (rule 11): admission takes it from the
    /// module's manifest, and the faulted policy is applied by it (RFC 012 finding F-14).
    fn worlds(&self) -> Vec<DomainWorld> {
        vec![DomainWorld {
            name: AGENT_WORLD.into(),
            imports_ids: Vec::new(),
            exports_ids: Vec::new(),
            imports: Vec::new(),
            exports: Vec::new(),
            compounds: Vec::new(),
            records: Vec::new(),
        }]
    }

    fn validate(&self, scenario: &Manifest) -> Vec<Notification> {
        read::read(scenario, &self.others).1
    }

    fn compose(&mut self, scenario: &Manifest, _root_seed: u64) {
        self.config = read::read(scenario, &self.others).0;
        self.taken = read::declared_units(scenario, &self.others);
    }

    fn validate_module(&self, module: &str, manifest: &ModuleManifest) -> Vec<Notification> {
        modules::validate(module, manifest)
    }

    fn start_calling(
        &mut self,
        _calls: &mut dyn CallIn,
        guests: &[Guest],
    ) -> Result<Vec<Action>, Box<Notification>> {
        if let Some(instrument) = self.config.as_ref().and_then(Config::instrument) {
            modules::check_money(
                guests,
                &instrument.price_step,
                &self.taken,
                read::is_core_unit,
            )?;
        }
        Ok(Vec::new())
    }

    /// A message of a session, whichever way it went (rule 12; OBS-006).
    fn decode(&self, protocol: &str, payload: &[u8]) -> Option<Vec<(String, String)>> {
        (protocol == NAME).then(|| wire::fields(payload)).flatten()
    }

    fn faulted_policy(&self) -> FaultPolicy {
        self.config
            .as_ref()
            .map_or(FaultPolicy::Drop, Config::faulted_policy)
    }

    fn deliver(
        &mut self,
        _now: Instant,
        _origin: Identity,
        _seq: u64,
        _port: u32,
        _payload: &[u8],
        _dead: &BTreeSet<Identity>,
    ) -> Vec<Delivery> {
        Vec::new()
    }

    /// No change reaches the market yet: `validate` refuses every one.
    fn change(&mut self, _now: Instant, _target: Identity, _payload: &DomainMap) -> Vec<Action> {
        Vec::new()
    }

    /// The domain declares no intervention kind yet, so the Host asks this of none.
    fn check_intervention(
        &self,
        _target: Identity,
        _kind: &str,
        _content: &DomainMap,
    ) -> Result<(), Box<Notification>> {
        Err(Box::new(
            Notification::new(
                "control.invalid",
                Severity::Error,
                Scope::run(),
                Ends::Command,
            )
            .with("command", Value::Name("intervene".into()))
            .with("reason", Value::Enum("wrong-type".into()))
            .with("field", Value::Text("kind".into())),
        ))
    }

    fn intervene(
        &mut self,
        _now: Instant,
        _target: Identity,
        _kind: &str,
        _content: &DomainMap,
    ) -> Vec<Action> {
        Vec::new()
    }

    fn event(&mut self, _event: &DomainEvent, _alive: bool) -> Vec<Action> {
        Vec::new()
    }

    fn answer(
        &mut self,
        _actor: Identity,
        _function: &str,
        _args: &[florn_abi::Val],
    ) -> Option<florn_abi::Val> {
        None
    }

    fn builtin(
        &mut self,
        _actor: Identity,
        _kind: &str,
        _event: &BuiltinEvent<'_>,
        _sink: &mut Sink,
    ) {
    }
}
