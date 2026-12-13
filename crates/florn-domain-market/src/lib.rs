//! The market domain (RFC 015 and RFC 016) over the domain interface of `florn-host`: sessions
//! of type `market/session` between a venue and the agents and flows that trade with it, one
//! instrument whose prices and money are integers, and the checks of RFC 015 rules 1 to 6, 9, 10
//! and 19 on a scenario.
//!
//! An agent is a guest of the world [`AGENT_WORLD`] (rule 11), and what it exchanges with the
//! venue is read by [`wire`] (rule 12).
//!
//! The venue (RFC 016) is the built-in `market/venue`: it matches the book of [`venue`], and
//! around it are the sessions' latency and throttle, market data, bars, the trading state, faults
//! and the inspections.
//!
//! The domain is **discrete** (RFC 001 section 1.1): every value it computes is an integer, and
//! nothing here uses floating point (FIN-012). The kernel knows nothing of this crate (ARCH-006).
//!
//! The flow (RFC 016 rule 10) is the built-in `market/flow`: five draws at each timer, in a fixed
//! order, from the domain's stream of its own, and an order that it does not send when the venue
//! would refuse it. The domain's `export` and `restore` hold the whole of the market's state
//! (rule 16; RFC 015 rule 20).
#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use florn_admission::manifest::ModuleManifest;
use florn_control::Notification;
use florn_control::message::InspectField;
use florn_host::domain::{
    Action, BuiltinEvent, Domain, DomainEvent, DomainWorld, EndRequest, Guest,
};
use florn_host::{CallIn, FaultPolicy, OtherDomain};
use florn_kernel::{Delivery, Identity, Instant, Sink};
use florn_model::Manifest;
use florn_model::manifest::DomainMap;

use live::Live;

mod change;
mod display;
mod inspect;
mod live;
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
    /// The market of the run, once composed.
    live: Option<Live>,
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
            live: None,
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

    fn builtin_channels(&self, kind: &str) -> Vec<u32> {
        if kind == VENUE {
            vec![live::TRADE_CHANNEL, live::BAR_CHANNEL]
        } else {
            Vec::new()
        }
    }

    fn intervention_kinds(&self) -> Vec<&'static str> {
        vec![change::TRADING, change::MODEL_PRICE]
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

    fn compose(&mut self, scenario: &Manifest, root_seed: u64) {
        self.config = read::read(scenario, &self.others).0;
        self.taken = read::declared_units(scenario, &self.others);
        self.live = self
            .config
            .as_ref()
            .and_then(|c| Live::new(scenario, c, root_seed));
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
        now: Instant,
        origin: Identity,
        _seq: u64,
        port: u32,
        payload: &[u8],
        _dead: &BTreeSet<Identity>,
    ) -> Vec<Delivery> {
        // A message to a faulted owner is dropped where it arrives (rule 2).
        self.live
            .as_mut()
            .map_or_else(Vec::new, |l| l.deliver(now, origin, port, payload))
    }

    /// A change without a `kind` does not exist here: `validate` refuses each.
    fn change(&mut self, _now: Instant, _target: Identity, _payload: &DomainMap) -> Vec<Action> {
        Vec::new()
    }

    fn check_intervention(
        &self,
        target: Identity,
        kind: &str,
        content: &DomainMap,
    ) -> Result<(), Box<Notification>> {
        match &self.live {
            Some(live) => change::read(live, target, kind, content).map(|_| ()),
            None => Err(change::invalid("kind")),
        }
    }

    fn intervene(
        &mut self,
        _now: Instant,
        target: Identity,
        kind: &str,
        content: &DomainMap,
    ) -> Vec<Action> {
        let Some(live) = self.live.as_mut() else {
            return Vec::new();
        };
        match change::read(live, target, kind, content) {
            Ok(change) => change::apply(live, change),
            Err(_) => Vec::new(),
        }
    }

    fn event(&mut self, event: &DomainEvent, alive: bool) -> Vec<Action> {
        self.live
            .as_mut()
            .map_or_else(Vec::new, |l| l.event(event, alive))
    }

    fn faulted(&mut self, now: Instant, actor: Identity) -> Vec<Action> {
        self.live
            .as_mut()
            .map_or_else(Vec::new, |l| l.faulted(now, actor))
    }

    fn take_notices(&mut self) -> Vec<Notification> {
        self.live.as_mut().map_or_else(Vec::new, Live::take_notices)
    }

    fn end_requested(&mut self) -> Option<EndRequest> {
        let failed = self.live.as_mut().is_some_and(Live::take_failure);
        failed.then_some(EndRequest::HostFault)
    }

    fn inspect(&self, target: Identity) -> Option<Vec<InspectField>> {
        self.live.as_ref().and_then(|l| inspect::inspect(l, target))
    }

    /// The venue's `bar` report is five series (RFC 017 rule 1; finding C-2 (a)).
    fn display_series(
        &self,
        actor: Identity,
        channel: u32,
        payload: &[u8],
    ) -> Vec<(u8, display::Shown)> {
        let venue = self.live.as_ref().map(|l| l.venue_actor);
        display::display_series(venue, actor, channel, payload)
    }

    fn answer(
        &mut self,
        _actor: Identity,
        _function: &str,
        _args: &[florn_abi::Val],
    ) -> Option<florn_abi::Val> {
        None
    }

    fn builtin(&mut self, actor: Identity, kind: &str, event: &BuiltinEvent<'_>, sink: &mut Sink) {
        let Some(live) = self.live.as_mut() else {
            return;
        };
        if kind == VENUE {
            live.venue_event(event, sink);
        } else {
            live.flow_event(actor, event, sink);
        }
    }

    /// Its whole state for a checkpoint (RFC 015 rule 20; RFC 016 rule 16).
    fn export(&self) -> Vec<u8> {
        self.live.as_ref().map_or_else(Vec::new, Live::export)
    }

    fn restore(&mut self, bytes: &[u8]) -> bool {
        match self.live.as_mut() {
            Some(live) => live.restore(bytes),
            None => bytes.is_empty(),
        }
    }

    /// The venue's channels with their fields (RFC 015 rule 8).
    fn telemetry(&self) -> Vec<(&'static str, Vec<(&'static str, &'static str)>)> {
        let fields = |list: &[(&'static str, &'static str)]| list.to_vec();
        vec![
            (
                "trade",
                fields(&[
                    ("price", "s64"),
                    ("quantity", "u64"),
                    ("buyer", "u64"),
                    ("seller", "u64"),
                    ("aggressor-side", "u64"),
                ]),
            ),
            (
                "bar",
                fields(&[
                    ("start", "u64"),
                    ("open", "s64"),
                    ("high", "s64"),
                    ("low", "s64"),
                    ("close", "s64"),
                    ("volume", "u64"),
                    ("trades", "u64"),
                ]),
            ),
        ]
    }
}
