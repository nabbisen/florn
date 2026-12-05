//! The domain interface (RFC 008 §2): what a domain crate implements, how the Host composes the
//! domains a scenario declares into one world, and how it routes to them. The kernel knows no
//! domain (ARCH-006); a domain reaches no adapter (RFC 005 rule 3).
//!
//! A domain is a value the Host builds for one run from a factory in [`Domains`]. The Host calls
//! its operations as RFC 008 rule 1 lists them: the types and codes at validation, the units at
//! config encoding, the classes and the world's signatures at composition, `deliver` per
//! committed send, `change` and `intervene` at their instants, `event` when the kernel hands out
//! an event of its classes, `answer` inside an activation, `builtin` for its built-in actors,
//! `export` and `restore` at checkpoints.
//!
//! Implemented by PR-15 of `rfcs/handoffs/008-network-domain/task-breakdown-pr-plan.md`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use florn_abi::core_world::{self, Signature};
use florn_abi::{Ty, Val};
use florn_admission::Admitted;
use florn_admission::config::{UnitDef, Units};
use florn_admission::manifest::ModuleManifest;
use florn_admission::world::{FuncSig, ImportInterface, WorldInterfaces, WorldSpec};
use florn_control::display::Record as DisplayRecord;
use florn_control::message::InspectField;
use florn_control::{Ends, Notification};
use florn_kernel::{Delivery, EventKey, Identity, Instant, Sink, Tick, World};
use florn_model::manifest::{
    ActorKind, Change, ChangeTarget, DomainMap, DomainValue, KIND_MESSAGE, Port, domain_of,
};
use florn_model::{Manifest, Param};

use crate::compound::{CallIn, Compound};
use crate::run::FaultPolicy;
use crate::world::{CLASS_MESSAGE, CLASS_TIMER, CoreWorld};

/// A refusal a domain reports (RFC 004 §7; RFC 008 rule 18): a code of RFC 007 §4 with its
/// parameters, at a field of the manifest.
pub fn refusal(
    code: &str,
    field: impl Into<String>,
    params: Vec<(&'static str, Param)>,
) -> Notification {
    Notification::from_error(code, params, Some(field.into()), None, Ends::Command)
}

/// `change.unsupported` (RFC 004 rule 20): the scheduled change at `field` would do nothing to
/// `target`. A domain that checks the changes addressed to it uses this for a key it does not
/// apply; the core uses it for a target no domain owns.
pub fn change_unsupported(field: impl Into<String>, target: &str) -> Notification {
    let field = field.into();
    refusal(
        "change.unsupported",
        field.clone(),
        vec![
            ("field", Param::Text(field)),
            ("target", Param::Name(target.to_string())),
        ],
    )
}

/// The world a domain adds to the core's (RFC 008 rule 6), in the type subset of RFC 002 rule
/// 7: the Host derives the flat signatures admission checks and the adapters bind from it.
#[derive(Clone, Debug, PartialEq)]
pub struct DomainWorld {
    /// `florn:network/router@0.1.0`
    pub name: String,
    /// The interface ids the world imports and exports beyond the core's, as the contract
    /// identity records them (RFC 002 rule 11).
    pub imports_ids: Vec<String>,
    pub exports_ids: Vec<String>,
    /// Imported interfaces: the module name and its functions.
    pub imports: Vec<(String, Vec<Signature>)>,
    /// Exported interfaces: the interface id and its functions; an export's canonical name is
    /// `<id>#<function>`.
    pub exports: Vec<(String, Vec<Signature>)>,
    /// The sequences of calls that form one activation (RFC 002 rule 44), by canonical export
    /// names; the circuit device's is `begin-step`, `evaluate`, `accept-step` or `reject-step`.
    pub compounds: Vec<Compound>,
    /// The imports that record an effect and answer nothing (RFC 002 rule 47; RFC 012 finding
    /// F-11).
    pub records: Vec<RecordedImport>,
}

/// An import of a domain's world that **records** a `send` and does not ask the domain: the
/// guest names a port and a value, the Host records the value's canonical bytes (the eight
/// bytes of a little-endian `f64`) as a `send` effect on that port, in the activation's sink, to
/// be committed or discarded with it. RFC 012 rule 11's `set-output` is the first: no new kind
/// of effect and no change to the trace's encoding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordedImport {
    /// The function's name in the world's import interface.
    pub function: &'static str,
    /// The index, among its arguments, of the `u32` that names the port.
    pub port: usize,
    /// The index of the `f64` whose eight bytes are the payload.
    pub value: usize,
    /// The rule a non-finite value violates (`RFC 012 rule 18` for `set-output`), as the text the
    /// Fault's parameter is read from; `None` records it as it is.
    pub non_finite: Option<&'static str>,
}

impl DomainWorld {
    /// The world of a module that is of several domains at once (RFC 002 rule 48; RFC 012 rule
    /// 22): everything the `parts` import and export, each interface once. An interface that
    /// two parts declare must be the same in both, or the composition is refused.
    pub fn compose(name: &str, parts: &[&DomainWorld]) -> Result<Self, String> {
        fn add<T: PartialEq + Clone>(
            into: &mut Vec<(String, T)>,
            id: &str,
            what: &T,
        ) -> Result<(), String> {
            match into.iter().find(|(i, _)| i == id) {
                Some((_, there)) if there != what => {
                    Err(format!("`{id}` differs between the worlds composed"))
                }
                Some(_) => Ok(()),
                None => {
                    into.push((id.to_string(), what.clone()));
                    Ok(())
                }
            }
        }
        fn push_id(ids: &mut Vec<String>, id: &str) {
            if !ids.iter().any(|i| i == id) {
                ids.push(id.to_string());
            }
        }
        let mut world = Self {
            name: name.to_string(),
            imports_ids: Vec::new(),
            exports_ids: Vec::new(),
            imports: Vec::new(),
            exports: Vec::new(),
            compounds: Vec::new(),
            records: Vec::new(),
        };
        for part in parts {
            for id in &part.imports_ids {
                push_id(&mut world.imports_ids, id);
            }
            for id in &part.exports_ids {
                push_id(&mut world.exports_ids, id);
            }
            for (id, functions) in &part.imports {
                add(&mut world.imports, id, functions)?;
            }
            for (id, functions) in &part.exports {
                add(&mut world.exports, id, functions)?;
            }
            for c in &part.compounds {
                if !world.compounds.contains(c) {
                    world.compounds.push(c.clone());
                }
            }
            for r in &part.records {
                match world.records.iter().find(|x| x.function == r.function) {
                    Some(x) if x != r => {
                        return Err(format!(
                            "the recording import `{}` differs between the worlds composed",
                            r.function
                        ));
                    }
                    Some(_) => {}
                    None => world.records.push(r.clone()),
                }
            }
        }
        Ok(world)
    }

    /// The admission specification: the core's imports and exports plus this world's.
    pub fn spec(&self) -> WorldSpec {
        let core = WorldSpec::core();
        let mut imports: Vec<&str> = core.interfaces.imports.iter().map(String::as_str).collect();
        imports.extend(self.imports_ids.iter().map(String::as_str));
        let mut exports: Vec<&str> = core.interfaces.exports.iter().map(String::as_str).collect();
        exports.extend(self.exports_ids.iter().map(String::as_str));
        let mut spec = WorldSpec {
            name: self.name.clone(),
            interfaces: WorldInterfaces::new(&imports, &exports),
            imports: core.imports,
            exports: core.exports,
        };
        for (module, functions) in &self.imports {
            spec.imports.push(ImportInterface {
                module: module.clone(),
                functions: functions
                    .iter()
                    .map(|s| FuncSig::import(s.name, &s.param_types(), s.result.as_ref()))
                    .collect(),
            });
        }
        for (id, functions) in &self.exports {
            for s in functions {
                spec.exports.push(FuncSig::export(
                    format!("{id}#{}", s.name),
                    &s.param_types(),
                    s.result.as_ref(),
                ));
            }
        }
        spec
    }
}

/// An event of a domain's class as the kernel hands it out (RFC 008 rule 1, `event`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DomainEvent {
    pub key: EventKey,
    pub target: Identity,
    pub payload: Vec<u8>,
}

/// What a domain asks the Host to do (RFC 008 rule 1: `change`, `event`).
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Activate an actor's export of the domain's world (`on-link`), with the values the
    /// canonical ABI lowers; nothing happens for an actor that is not alive.
    Call {
        actor: Identity,
        export: String,
        values: Vec<Val>,
    },
    /// Schedule an event of one of the domain's classes, `delay` ticks from now (zero is the
    /// next microstep), from `origin` (a connection or the world), to `target`.
    Schedule {
        origin: Identity,
        delay: Tick,
        class: u8,
        target: Identity,
        payload: Vec<u8>,
    },
    /// End the run now (RFC 012 finding F-7), as the request says. What the domain handles in
    /// `event`, `change`, `intervene` and `start_calling` returns this as an action; what its
    /// `deliver` finds is told by [`Domain::end_requested`], since a delivery returns no action.
    EndRun(EndRequest),
    /// Something for the diagnostic log and the timeline (RFC 008 rule 3): never a guest input.
    Notify(Notification),
}

/// Why a domain asks the Host to end the run (RFC 012 finding F-7). A domain does not end a run
/// for the user's reason, for the end's, or for the Host's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndRequest {
    /// Its solver could not find a state (`non-convergence`).
    NonConvergence,
    /// A guest of its world faulted and its policy is `stop-run` (`actor-fault`).
    ActorFault,
    /// The domain found a defect of the Host or of its own, which no scenario can reach (the
    /// market's `market.arithmetic`): the run ends with `host-fault` (RFC 015 finding C-5 (c)). The
    /// domain says what it found with a notice ([`Domain::take_notices`]), which the Host writes
    /// first; the run does not go on as if nothing was found.
    HostFault,
}

impl EndRequest {
    /// The end reason the run is recorded with.
    pub fn reason(self) -> crate::EndReason {
        match self {
            Self::NonConvergence => crate::EndReason::NonConvergence,
            Self::ActorFault => crate::EndReason::ActorFault,
            Self::HostFault => crate::EndReason::HostFault,
        }
    }
}

/// A limit of the domain's that a run met (RFC 012 rule 9: the pending breakpoints; finding F-7): the
/// Host reports it as `run.limit-exceeded` and ends the run with `host-fault`, which leaves the
/// run reproducible, as the kernel's own limits do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limit {
    /// A value of the enumeration `run-limit`.
    pub what: &'static str,
    pub limit: u64,
    /// The actors whose outputs or targets hold what exceeded it.
    pub origins: Vec<Identity>,
}

/// An activation of a built-in actor (RFC 008 rule 19).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BuiltinEvent<'a> {
    Init {
        ports: &'a [Port],
        config: &'a DomainMap,
    },
    Message {
        port: u32,
        payload: &'a [u8],
    },
    Timer {
        timer: u32,
    },
    Domain(&'a DomainEvent),
}

/// The tolerance of the comparison of Tier 2 (RFC 001 rule 62; RFC 013 rule 20): two values `a`
/// and `b` of one numeric field agree when `|a − b| ≤ atol + rtol·max(|a|, |b|)` in SI units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tolerance {
    pub atol: f64,
    pub rtol: f64,
}

/// Where in an activation's effects a payload sits, for [`Domain::numeric_fields`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Site {
    /// The payload of a committed `send` on this port.
    Send { port: u32 },
    /// The payload of a `report` on this channel.
    Report { channel: u32 },
}

/// A payload read for the comparison of Tier 2 (RFC 013 rule 20): its numeric fields, which take the
/// tolerance, and what is left of it, which is compared exactly (a tick such as `condition`'s
/// `located`, a count, a flag).
#[derive(Clone, Debug, PartialEq)]
pub struct Numeric {
    pub fields: Vec<NumericField>,
    /// The bytes of the payload that are no numeric field, in their order.
    pub exact: Vec<u8>,
}

/// One numeric field of a payload (RFC 013 rule 20, item 2): an `f64` the comparison holds to the
/// tolerance, in SI units. A field held in another unit says so: `factor` is the unit's factor to
/// the SI unit (the value in SI is `value × factor`), and `unit` its symbol, empty for a
/// dimensionless field (RFC 007 rule 6).
#[derive(Clone, Debug, PartialEq)]
pub struct NumericField {
    pub name: String,
    pub unit: String,
    pub factor: f64,
    pub value: f64,
}

/// A guest actor as a domain's start hook sees it (RFC 012 finding F-18): read-only, the actor's
/// identity, the scenario's name for its module and the admitted module, whose manifest holds its
/// world, its declared ports and channels and the tables a domain reads (RFC 008 rule 16).
#[derive(Clone, Debug)]
pub struct Guest {
    pub actor: Identity,
    pub module: String,
    pub admitted: Arc<Admitted>,
}

impl Guest {
    /// The world the module was admitted under.
    pub fn world(&self) -> &str {
        &self.admitted.world.name
    }
    /// The module's manifest.
    pub fn manifest(&self) -> &ModuleManifest {
        &self.admitted.manifest
    }
}

/// A domain of the Host core (RFC 008 rule 1). Every operation has the default of a domain
/// without that feature; `name`, the types and `deliver` are the least a domain gives.
pub trait Domain {
    /// The prefix of its types: `network`.
    fn name(&self) -> &'static str;
    /// The connection types it owns, each `<domain>/<name>`.
    fn connection_types(&self) -> Vec<&'static str>;
    /// The port types it owns.
    fn port_types(&self) -> Vec<&'static str>;
    /// The built-in kinds it runs.
    fn builtin_kinds(&self) -> Vec<&'static str> {
        Vec::new()
    }
    /// The telemetry channels a built-in kind reports on (RFC 002 rule 32 for a guest).
    fn builtin_channels(&self, _kind: &str) -> Vec<u32> {
        Vec::new()
    }
    /// The intervention kinds it decodes (RFC 008 rule 4), beside the core's `message`.
    fn intervention_kinds(&self) -> Vec<&'static str> {
        Vec::new()
    }
    /// Its event classes with their names (RFC 001 rule 15); 0 to 2 are the core's.
    fn classes(&self) -> Vec<(u8, &'static str)> {
        Vec::new()
    }
    /// The units it registers, each with its factor to the SI unit of its dimension and the
    /// dimension's name (RFC 004 rule 27; RFC 012 rule 5, finding F-13). The config encoder checks
    /// a quantity against the dimension its parameter declares, and converts it once.
    fn units(&self) -> Vec<UnitDef> {
        Vec::new()
    }
    /// The worlds it adds (RFC 008 rule 6; RFC 012 finding F-9), as many as its guests are of
    /// kinds: the circuit has a controller's and a device's. Empty when its guests need no more
    /// than the core.
    fn worlds(&self) -> Vec<DomainWorld> {
        Vec::new()
    }
    /// Check every connection of its types, every actor of its port types, its top-level
    /// table and every built-in's ports and config; report every error in one pass.
    fn validate(&self, scenario: &Manifest) -> Vec<Notification>;
    /// Check an admitted module's manifest for what concerns the domain: its table (RFC 008
    /// rule 16) and the layouts of the channels the domain's views read (rule 17). A warning
    /// reaches the log; an error refuses the run.
    fn validate_module(&self, _module: &str, _manifest: &ModuleManifest) -> Vec<Notification> {
        Vec::new()
    }
    /// Build the run's state from the validated scenario: the connections' attributes and the
    /// streams derived for them (RFC 001 rules 28 to 31; `florn_kernel::StreamKey::derive`
    /// with the connection's identity and the purpose label).
    fn compose(&mut self, scenario: &Manifest, root_seed: u64);
    /// The deliveries of a committed `send` on a port of its types (RFC 008 §4), in the
    /// kernel's terms: target, class, delay and kind; `dead` holds the actors that faulted.
    fn deliver(
        &mut self,
        now: Instant,
        origin: Identity,
        seq: u64,
        port: u32,
        payload: &[u8],
        dead: &BTreeSet<Identity>,
    ) -> Vec<Delivery>;
    /// A scheduled change addressed to one of its connections or to its world (RFC 004 rule
    /// 20), at its instant.
    fn change(&mut self, now: Instant, target: Identity, payload: &DomainMap) -> Vec<Action>;
    /// Whether an intervention of one of its kinds is well formed, at request time (RFC 005
    /// rule 26): a refusal names the field.
    fn check_intervention(
        &self,
        target: Identity,
        kind: &str,
        content: &DomainMap,
    ) -> Result<(), Box<Notification>>;
    /// An intervention of one of its kinds, addressed to `target` (one of its connections or
    /// its world), at its instant (RFC 001 rule 35).
    fn intervene(
        &mut self,
        now: Instant,
        target: Identity,
        kind: &str,
        content: &DomainMap,
    ) -> Vec<Action>;
    /// An event of its classes: `alive` says whether the target actor can be activated.
    fn event(&mut self, event: &DomainEvent, alive: bool) -> Vec<Action>;
    /// As [`Self::event`], given the call-in handle (RFC 012 finding F-3): while it handles the
    /// event the domain may open a compound activation of one of its guests, call it, and close
    /// it by commit or discard (RFC 002 rule 44). The Host calls this and never `event`
    /// directly; the default does not use the handle.
    fn event_calling(
        &mut self,
        event: &DomainEvent,
        alive: bool,
        _calls: &mut dyn CallIn,
    ) -> Vec<Action> {
        self.event(event, alive)
    }
    /// What happens to the events of a guest of its worlds that faulted, as the scenario declares
    /// (RFC 001 rule 26; RFC 012 rule 17 and finding F-14). Read once, after `compose`. The
    /// policy of an actor of a world of several domains is the more severe of theirs, and the
    /// Host's own option may be more severe still. The default drops them.
    fn faulted_policy(&self) -> FaultPolicy {
        FaultPolicy::Drop
    }
    /// Whether the domain asks the Host to end the run, for what `deliver` found (a delivery returns
    /// no [`Action`], RFC 012 finding F-7). The Host reads it after every commit, and the request
    /// is **taken**: it is told once. The default asks for nothing.
    fn end_requested(&mut self) -> Option<EndRequest> {
        None
    }
    /// Whether the run met one of the domain's own limits (RFC 012 rule 9; finding F-7): read
    /// after every event and every commit, **taken** when told, and the Host ends the run with
    /// `run.limit-exceeded` and the reason `host-fault`. The default has none.
    fn limit_reached(&mut self) -> Option<Limit> {
        None
    }
    /// A guest of the domain's port types faulted (RFC 015 finding C-5 (a)): called by the Host in
    /// the instant of the fault, before any later event, with the instant and the actor, so that
    /// the domain acts at once (the market marks the session faulted) and keeps no copy of the
    /// faulted set. What it returns is applied as an event's actions are. The default hears and
    /// does nothing; `deliver` still gets the set of faulted actors.
    fn faulted(&mut self, _now: Instant, _actor: Identity) -> Vec<Action> {
        Vec::new()
    }
    /// What the domain has to say that no action carried (RFC 015 finding C-5 (b)): the
    /// notifications of what its `deliver` and its `builtin` found, which return none. The Host
    /// reads it after every commit and every event, **taking** it (told once), and writes each in
    /// the log at the instant it is read, before any end request of the same moment. The default
    /// says nothing.
    fn take_notices(&mut self) -> Vec<Notification> {
        Vec::new()
    }
    /// Whether a `message` intervention may be addressed to this built-in (RFC 015 finding C-7).
    /// The default is `false`, and then the Host refuses one with `control.invalid` naming the
    /// target: a built-in acts on its domain's events, so a `message` is an input that does nothing
    /// (RFC 004 rule 20) or one that bypasses what the domain puts between a sender and a
    /// receiver. No built-in of the network, the circuit or the market accepts one.
    fn accepts_message(&self, _actor: Identity) -> bool {
        false
    }
    /// The tolerance of the comparison of Tier 2 for a run of this domain (RFC 001 rule 62; RFC 013
    /// rule 20), when the domain is **continuous** (RFC 001 section 1.1: the Host computes with
    /// floating point); `None` for a discrete domain, whose runs are compared exactly across Hosts
    /// too. Read once the domain is composed, so it may come from the scenario's own table.
    fn tolerance(&self) -> Option<Tolerance> {
        None
    }
    /// Whether an actor is of a continuous class (a controller, a sensor, a guest device, a
    /// detector): its consumed work and its draws are exempt from the comparison of Tier 2
    /// (RFC 013 rule 20, item 4). The default exempts none.
    fn continuous_actor(&self, _actor: Identity) -> bool {
        false
    }
    /// The numeric fields of a payload an actor of this domain committed, in the order of the
    /// payload, with the rest of it, for the comparison of Tier 2 (RFC 013 rule 20, items 2 and 3),
    /// or `None` for a payload that has none, which is compared by digest. Only a continuous
    /// domain answers.
    fn numeric_fields(&self, _actor: Identity, _site: Site, _payload: &[u8]) -> Option<Numeric> {
        None
    }
    /// The series a committed report of an actor of this domain carries for the display's plots
    /// (RFC 014 rules 2 and 3; RFC 015 finding C-2): each field the domain declares to draw, with
    /// its **index among the actor's fields of the kinds the domain draws (`f64`, `s64`, `u64`),
    /// counted in channel order and then field order** (so that a front end computes it from the
    /// channel summaries it holds), and its value, an integer's as the `f64` nearest it. The Host
    /// writes a `sample` record for each, before the batch's `instant`, its value a float of 32
    /// bits: an integer is itself there below 2²⁴ in magnitude. The default draws nothing.
    fn display_series(&self, _actor: Identity, _channel: u32, _payload: &[u8]) -> Vec<(u8, f64)> {
        Vec::new()
    }
    /// What the domain says of one of its elements (RFC 012 finding F-12): a built-in actor, a
    /// connection or its world, by identity. Named fields in the domain's order, text, or a real
    /// with its unit; read from the **last accepted state**, and changing nothing: opening an
    /// inspector leaves the run's digest as it was (RFC 001 rule 39). `None` for an identity the
    /// domain does not inspect; a guest is `actor`'s. The default inspects nothing.
    fn inspect(&self, _target: Identity) -> Option<Vec<InspectField>> {
        None
    }
    /// The start hook (RFC 012 finding F-15; rule 30): called once, after every guest's `init`
    /// has run at tick 0 and before the first event is handled, domains in the scenario's
    /// declaration order, with the call-in handle of finding F-3 (its activations are keyed as
    /// the actor's own `init` event) and, read-only, every guest actor of the scenario in
    /// ascending identity (finding F-18): its module, its world and its admitted manifest. The
    /// domain may return actions, and **may refuse the run**: the run does not start, and the
    /// notification is what the Host reports. The default does nothing.
    fn start_calling(
        &mut self,
        _calls: &mut dyn CallIn,
        _guests: &[Guest],
    ) -> Result<Vec<Action>, Box<Notification>> {
        Ok(Vec::new())
    }
    /// The guests at a restore (RFC 012 finding F-18, extended): a run continuing from a checkpoint
    /// does not run the start hook, so the Host gives the domain the same `guests` after its state
    /// is restored, that what the hook kept survives. The default keeps nothing.
    fn restored(&mut self, _guests: &[Guest]) {}
    /// An event of its classes that carried a message to an actor that faulted meanwhile:
    /// the frame is dropped at delivery (RFC 008 rule 5).
    fn undelivered(&mut self, _event: &DomainEvent) -> Vec<Action> {
        Vec::new()
    }
    /// An import of its world called by a guest, answered from the activation's starting state
    /// (RFC 002 rule 47). `None` refuses the call: the activation faults.
    fn answer(&mut self, actor: Identity, function: &str, args: &[Val]) -> Option<Val>;
    /// A built-in actor's activation: effects through the sink, as a guest's (RFC 008 rule 19).
    fn builtin(&mut self, actor: Identity, kind: &str, event: &BuiltinEvent<'_>, sink: &mut Sink);
    /// A payload's fields for the inspector, by the protocol a module declares (OBS-006).
    fn decode(&self, _protocol: &str, _payload: &[u8]) -> Option<Vec<(String, String)>> {
        None
    }
    /// The channel names and layouts its views read (RFC 008 §7): channel, then the fields
    /// with their types.
    fn telemetry(&self) -> Vec<(&'static str, Vec<(&'static str, &'static str)>)> {
        Vec::new()
    }
    /// Its own state for a checkpoint (RFC 003 §6); empty when it has none.
    fn export(&self) -> Vec<u8> {
        Vec::new()
    }
    /// Its state from a checkpoint; `false` when the bytes are not its own.
    fn restore(&mut self, bytes: &[u8]) -> bool {
        bytes.is_empty()
    }
}

/// What a domain may be told of another domain the Host holds, when its factory asks
/// ([`Domains::with_others`]): what the other registers that a scenario's text can name.
#[derive(Clone, Debug)]
pub struct OtherDomain {
    pub name: &'static str,
    pub units: Vec<UnitDef>,
    pub port_types: Vec<&'static str>,
}

#[derive(Clone)]
struct Factory {
    /// Whether the domain is told of the others.
    told: bool,
    make: Arc<dyn Fn(Vec<OtherDomain>) -> Box<dyn Domain>>,
}

/// The domains a Host provides: a factory per domain, run by name when a scenario declares it.
#[derive(Clone, Default)]
pub struct Domains {
    factories: Vec<(&'static str, Factory)>,
    /// The worlds that span several domains (RFC 002 rule 48), by name, each with the
    /// (domain, world) pairs it is made of.
    composed: Vec<Composed>,
}

/// A world of several domains: a name and the worlds of the domains it is made of.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Composed {
    name: String,
    spans: Vec<(&'static str, String)>,
}

impl fmt::Debug for Domains {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list()
            .entries(self.factories.iter().map(|(n, _)| n))
            .finish()
    }
}

impl Domains {
    /// The core alone: every 0.1 scenario.
    pub fn core() -> Self {
        Self::default()
    }

    /// With a domain. A second factory under the same name replaces the first.
    pub fn with<D: Domain + 'static>(self, make: impl Fn() -> D + 'static) -> Self {
        let name = make().name();
        self.held(name, false, move |_| Box::new(make()))
    }

    /// With a domain that is told what every other domain this Host holds registers, as the
    /// Host holds them when the domain is made: one added later is told of too. A domain's
    /// name, units and port types must not depend on what it is told.
    pub fn with_others<D: Domain + 'static>(
        self,
        make: impl Fn(Vec<OtherDomain>) -> D + 'static,
    ) -> Self {
        let name = make(Vec::new()).name();
        self.held(name, true, move |others| Box::new(make(others)))
    }

    fn held(
        mut self,
        name: &'static str,
        told: bool,
        make: impl Fn(Vec<OtherDomain>) -> Box<dyn Domain> + 'static,
    ) -> Self {
        self.factories.retain(|(n, _)| *n != name);
        let make = Arc::new(make);
        self.factories.push((name, Factory { told, make }));
        self
    }

    /// What every domain this Host holds other than `name` registers.
    pub fn others(&self, name: &str) -> Vec<OtherDomain> {
        self.factories
            .iter()
            .filter(|(n, _)| *n != name)
            .map(|(n, f)| {
                let domain = (f.make)(Vec::new());
                OtherDomain {
                    name: n,
                    units: domain.units(),
                    port_types: domain.port_types(),
                }
            })
            .collect()
    }

    /// A fresh value of the domain `name`, whose factory is `factory`.
    fn make(&self, name: &str, factory: &Factory) -> Box<dyn Domain> {
        let others = if factory.told {
            self.others(name)
        } else {
            Vec::new()
        };
        (factory.make)(others)
    }

    /// With a world that spans several domains (RFC 002 rule 48; RFC 012 finding F-9): `name`,
    /// made of the named worlds of the named domains, `(domain, world)` each. Neither domain
    /// owns it: the Host registers it **when it holds every domain it spans**, and not
    /// otherwise, so that a module of it is `module.contract-unsupported` on a Host that lacks
    /// one. A second registration under the same name replaces the first.
    pub fn with_composed(mut self, name: &str, spans: &[(&'static str, &str)]) -> Self {
        self.composed.retain(|c| c.name != name);
        self.composed.push(Composed {
            name: name.to_string(),
            spans: spans.iter().map(|(d, w)| (*d, w.to_string())).collect(),
        });
        self
    }

    pub fn names(&self) -> Vec<&'static str> {
        self.factories.iter().map(|(n, _)| *n).collect()
    }

    /// The worlds of every domain this Host holds, each with the name of its domain.
    fn domain_worlds(&self) -> Vec<(&'static str, DomainWorld)> {
        self.factories
            .iter()
            .flat_map(|(name, factory)| {
                let worlds = self.make(name, factory).worlds();
                worlds.into_iter().map(move |w| (*name, w))
            })
            .collect()
    }

    /// The composed worlds this Host can offer, each with the domains it spans: those whose
    /// every domain is held and has the named world, and whose parts agree (a composition that
    /// does not is left out, so a module of it is refused as an unsupported world).
    pub fn composed_worlds(&self) -> Vec<(DomainWorld, Vec<&'static str>)> {
        let held = self.domain_worlds();
        self.composed
            .iter()
            .filter_map(|c| {
                let parts: Option<Vec<&DomainWorld>> = c
                    .spans
                    .iter()
                    .map(|(d, w)| {
                        held.iter()
                            .find(|(hd, hw)| hd == d && hw.name == *w)
                            .map(|(_, hw)| hw)
                    })
                    .collect();
                let world = DomainWorld::compose(&c.name, &parts?).ok()?;
                let mut domains: Vec<&'static str> = Vec::new();
                for (d, _) in &c.spans {
                    if !domains.contains(d) {
                        domains.push(d);
                    }
                }
                Some((world, domains))
            })
            .collect()
    }

    /// The compositions the Host **holds every domain of** and cannot build: a named world that
    /// its domain does not have, or parts that differ on one interface; and a unit symbol that
    /// two held domains register, or one registers twice. Each is a defect of the
    /// Host's own configuration (the shell that registered it and the domains it holds), not of
    /// a scenario; [`Controller::new`](crate::Controller::new) stops on it. A composition with a
    /// domain the Host does not hold is not a defect: it is left out (see
    /// [`composed_worlds`](Self::composed_worlds)).
    pub fn composition_defects(&self) -> Vec<String> {
        let held = self.domain_worlds();
        let mut out = Vec::new();
        // A unit symbol registered twice, by two domains or by one, would be read as whichever
        // came first: the Host's configuration is wrong (RFC 004 rule 27; finding F-13).
        let mut owner_of: Vec<(&'static str, &'static str)> = Vec::new();
        for (domain, factory) in &self.factories {
            for unit in self.make(domain, factory).units() {
                match owner_of.iter().find(|(symbol, _)| *symbol == unit.symbol) {
                    Some((_, first)) if first == domain => out.push(format!(
                        "the unit `{}` is registered twice by the domain `{domain}`",
                        unit.symbol
                    )),
                    Some((_, first)) => out.push(format!(
                        "the unit `{}` is registered by the domains `{first}` and `{domain}`",
                        unit.symbol
                    )),
                    None => owner_of.push((unit.symbol, domain)),
                }
            }
        }
        for c in &self.composed {
            let domain_held = |d: &str| self.factories.iter().any(|(n, _)| *n == d);
            if !c.spans.iter().all(|(d, _)| domain_held(d)) {
                continue;
            }
            let mut parts = Vec::new();
            let mut missing = false;
            for (d, w) in &c.spans {
                match held.iter().find(|(hd, hw)| hd == d && hw.name == *w) {
                    Some((_, hw)) => parts.push(hw),
                    None => {
                        out.push(format!(
                            "the composed world `{}` names the world `{w}` of the domain `{d}`, which has no such world",
                            c.name
                        ));
                        missing = true;
                    }
                }
            }
            if !missing && let Err(why) = DomainWorld::compose(&c.name, &parts) {
                out.push(format!(
                    "the composed world `{}` cannot be built: {why}",
                    c.name
                ));
            }
        }
        out
    }

    /// The worlds every domain adds, and the composed ones the Host can offer, for admission
    /// (RFC 008 rule 6; RFC 002 rule 48).
    pub fn worlds(&self) -> Vec<WorldSpec> {
        self.domain_worlds()
            .iter()
            .map(|(_, w)| w.spec())
            .chain(self.composed_worlds().iter().map(|(w, _)| w.spec()))
            .collect()
    }

    /// The domains a world is of: the one that owns it, or those a composed world spans. Empty
    /// for the core's world and for a name no domain of this Host offers.
    pub fn domains_of_world(&self, world: &str) -> Vec<&'static str> {
        if let Some((domain, _)) = self.domain_worlds().iter().find(|(_, w)| w.name == world) {
            return vec![*domain];
        }
        self.composed_worlds()
            .into_iter()
            .find(|(w, _)| w.name == world)
            .map(|(_, domains)| domains)
            .unwrap_or_default()
    }

    /// Fresh domain values for a scenario, in the scenario's declaration order. A declared
    /// domain this Host does not provide is `domain.unknown`.
    pub fn instantiate(
        &self,
        scenario: &Manifest,
    ) -> Result<Vec<Box<dyn Domain>>, Box<Notification>> {
        let mut out = Vec::new();
        for name in &scenario.domains {
            if name == "core" {
                continue;
            }
            match self.factories.iter().find(|(n, _)| n == name) {
                Some((n, factory)) => out.push(self.make(n, factory)),
                None => {
                    return Err(Box::new(refusal(
                        "domain.unknown",
                        "domains",
                        vec![("domain", Param::Name(name.clone()))],
                    )));
                }
            }
        }
        Ok(out)
    }
}

/// A quantity in the text of an attribute a domain reads itself (RFC 012 rule 5: "a parameter **or
/// an attribute**"), converted as a parameter is: its SI value, or the notification of the refusal
/// the core would give a scenario's field (`quantity.missing-unit`, `manifest.type`,
/// `quantity.unknown-unit`, `quantity.dimension`, `quantity.out-of-range`). A domain calls it from
/// `validate` with its own units (`&self.units()`, or [`DomainUnits`]) and the dimension the
/// field expects. A sign is allowed; a field that cannot be negative is the domain's to check.
pub fn quantity_si(
    units: &dyn Units,
    field: &str,
    text: &str,
    expected: &'static str,
) -> Result<f64, Box<Notification>> {
    florn_admission::config::quantity_si(units, field, text, expected).map_err(|kind| {
        let error = florn_model::Error::new(*kind);
        Box::new(refusal(error.code(), field, error.params()))
    })
}

/// A quantity of money, or of any unit with no dimension, converted **exactly** to a whole number
/// of `step`s (RFC 015 finding C-8 and rule 5), as the core converts an `Integer` parameter with a
/// declared unit: `quantity_whole("instrument.price-step", "100.50CR", "0.01CR")` is `10050`. It
/// refuses with the notification of the core's own refusal: `quantity.unknown-unit` for another unit
/// than the step's, `quantity.not-whole-unit` naming the field, the value and the step,
/// `quantity.out-of-range` for a number or count beyond what is converted exactly, and
/// `manifest.type` for a text that is no quantity. A sign is allowed; a field that cannot be
/// negative is the domain's to check.
pub fn quantity_whole(field: &str, text: &str, step: &str) -> Result<i64, Box<Notification>> {
    florn_admission::config::quantity_whole(field, text, step).map_err(|kind| {
        let error = florn_model::Error::new(*kind);
        Box::new(refusal(error.code(), field, error.params()))
    })
}

/// The units of every composed domain, for config encoding (RFC 004 rule 27).
pub struct DomainUnits<'a>(pub &'a [Box<dyn Domain>]);

impl Units for DomainUnits<'_> {
    fn unit(&self, symbol: &str) -> Option<UnitDef> {
        self.0
            .iter()
            .flat_map(|d| d.units())
            .find(|u| u.symbol == symbol)
    }
}

/// Validate what the core routes to the domains (RFC 008 rule 1): a type of a declared domain
/// must be one the domain owns, then each domain checks its own.
pub fn validate(domains: &[Box<dyn Domain>], scenario: &Manifest) -> Vec<Notification> {
    let mut out = Vec::new();
    let owner = |ty: &str| domains.iter().find(|d| d.name() == domain_of(ty));
    for (i, c) in scenario.connections.iter().enumerate() {
        let Some(t) = &c.r#type else {
            continue;
        };
        if domain_of(t) == "core" {
            continue;
        }
        if !owner(t).is_some_and(|d| d.connection_types().contains(&t.as_str())) {
            out.push(refusal(
                "reference.unresolved",
                format!("connections[{i}].type"),
                vec![
                    ("reference", Param::Text(t.clone())),
                    ("kind", Param::Enum("connection")),
                ],
            ));
        }
    }
    for (i, a) in scenario.actors.iter().enumerate() {
        for (j, p) in a.ports.iter().enumerate() {
            if domain_of(&p.r#type) == "core" {
                continue;
            }
            if !owner(&p.r#type).is_some_and(|d| d.port_types().contains(&p.r#type.as_str())) {
                out.push(refusal(
                    "reference.unresolved",
                    format!("actors[{i}].ports[{j}].type"),
                    vec![
                        ("reference", Param::Text(p.r#type.clone())),
                        ("kind", Param::Enum("port")),
                    ],
                ));
            }
        }
        if let ActorKind::Builtin(kind) = &a.kind
            && !owner(kind).is_some_and(|d| d.builtin_kinds().contains(&kind.as_str()))
        {
            out.push(refusal(
                "reference.unresolved",
                format!("actors[{i}].builtin"),
                vec![
                    ("reference", Param::Text(kind.clone())),
                    ("kind", Param::Enum("actor")),
                ],
            ));
        }
    }
    // A scheduled change reaches a domain through a connection it owns or through its world
    // (RFC 004 rule 20): the core gives a change no meaning for an actor, and none for a
    // connection that no registered domain owns. Each domain checks the rest in its `validate`.
    for (i, c) in scenario.changes.iter().enumerate() {
        let target = match &c.target {
            ChangeTarget::Actor(id) => scenario
                .actor(*id)
                .filter(|_| c.kind.is_none())
                .map(|a| a.name.as_str()),
            ChangeTarget::Connection(id) => scenario
                .connection(*id)
                .filter(|k| {
                    let domain = scenario.connection_domain(k);
                    !domains.iter().any(|d| d.name() == domain)
                })
                .map(|k| k.name.as_str()),
            ChangeTarget::World(_) => None,
        };
        if let Some(name) = target {
            out.push(change_unsupported(format!("changes[{i}].target"), name));
        }
    }
    for d in domains {
        out.extend(d.validate(scenario));
    }
    out
}

/// The kinds a change without `kind` is read as, and so the kinds whose change is queued as the
/// plain payload it always was (RFC 015 finding C-1; RFC 004 rule 20): the network's `link` for a
/// connection and the circuit's `source` for its world. A change that names one of them and one
/// that names none are the same change in the run and its digest.
pub const PLAIN_CHANGE_KINDS: [&str; 2] = ["link", "source"];

/// The payload a scheduled change is queued with. A change of a plain kind (or none) is its
/// payload, as in 0.4; any other is the content of the intervention it is, with its `kind` and
/// its `target` as a request's recorded content has them (`decode_intervention`), and for a
/// `message` the port by its identity.
pub fn change_payload(scenario: &Manifest, c: &Change) -> Vec<u8> {
    let mut map = c.payload.clone();
    if let Some(kind) = c.kind.as_deref()
        && !PLAIN_CHANGE_KINDS.contains(&kind)
    {
        if kind == KIND_MESSAGE
            && let ChangeTarget::Actor(id) = &c.target
            && let Some(DomainValue::Text(name)) = map.get("port")
            && let Some(port) = scenario
                .actor(*id)
                .and_then(|a| a.ports.iter().find(|p| &p.name == name))
        {
            map.insert("port".into(), DomainValue::Integer(i64::from(port.id)));
        }
        map.insert("kind".into(), DomainValue::Text(kind.into()));
        map.insert(
            "target".into(),
            DomainValue::Integer(i64::from(c.target.identity())),
        );
    }
    let mut e = florn_model::canonical::Encoder::default();
    florn_model::canonical::domain_map(&mut e, &map);
    e.finish()
}

/// The signatures of one world as the Host calls and answers them: exports in the order the
/// slots resolve them (the core's three first), imports by name.
#[derive(Clone, Debug, PartialEq)]
pub struct WorldSigs {
    pub name: String,
    /// Canonical export names, their parameter types and their flat shapes.
    pub exports: Vec<(String, Vec<Ty>, florn_abi::Shape)>,
    /// Import name, module, parameter types, result type.
    pub imports: Vec<(String, String, Vec<Ty>, Option<Ty>)>,
    /// The result type of each export, in the order of `exports`: what the Host lifts when it
    /// calls one that returns a value (RFC 012 finding F-3).
    pub results: Vec<Option<Ty>>,
    /// The compound activations the world declares (RFC 002 rule 44).
    pub compounds: Vec<Compound>,
    /// The imports that record a `send` (RFC 012 finding F-11).
    pub records: Vec<RecordedImport>,
}

impl WorldSigs {
    pub fn core() -> Self {
        let mut w = Self {
            name: florn_admission::world::CORE_WORLD.to_string(),
            exports: Vec::new(),
            imports: Vec::new(),
            results: Vec::new(),
            compounds: Vec::new(),
            records: Vec::new(),
        };
        for s in core_world::actor_functions() {
            w.push_export(format!("{}{}", core_world::ACTOR_EXPORT_PREFIX, s.name), &s);
        }
        for s in core_world::host_functions() {
            w.imports.push((
                s.name.to_string(),
                core_world::HOST_MODULE.to_string(),
                s.param_types(),
                s.result.clone(),
            ));
        }
        w
    }

    fn push_export(&mut self, name: String, s: &Signature) {
        let (params, results) = Ty::export_signature(&s.param_types(), s.result.as_ref());
        let shape = florn_abi::Shape::of(&params, &results).expect("admission checked the shape");
        self.exports.push((name, s.param_types(), shape));
        self.results.push(s.result.clone());
    }

    /// The core's signatures followed by a domain world's.
    pub fn of(world: &DomainWorld) -> Self {
        let mut w = Self::core();
        w.name = world.name.clone();
        w.compounds = world.compounds.clone();
        w.records = world.records.clone();
        for (id, functions) in &world.exports {
            for s in functions {
                w.push_export(format!("{id}#{}", s.name), s);
            }
        }
        for (module, functions) in &world.imports {
            for s in functions {
                w.imports.push((
                    s.name.to_string(),
                    module.clone(),
                    s.param_types(),
                    s.result.clone(),
                ));
            }
        }
        w
    }

    pub fn export_index(&self, name: &str) -> Option<usize> {
        self.exports.iter().position(|(n, _, _)| n == name)
    }

    /// The compound activation `export` is a call of, if the world declares one.
    pub fn compound_of(&self, export: &str) -> Option<&Compound> {
        self.compounds.iter().find(|c| c.has(export))
    }
}

/// The composed world (RFC 008 rule 2): the core's connections and every domain's, dispatched
/// by the port's type; the routing tables for changes, interventions, events and built-ins.
pub struct Composite {
    core: CoreWorld,
    domains: Vec<Box<dyn Domain>>,
    by_port: BTreeMap<(Identity, u32), usize>,
    by_class: BTreeMap<u8, usize>,
    by_target: BTreeMap<Identity, usize>,
    by_kind: BTreeMap<String, usize>,
    by_module: BTreeMap<String, usize>,
    by_builtin: BTreeMap<Identity, (usize, String)>,
    /// The domains whose world declares a compound activation: only these are lent out.
    compounding: BTreeSet<usize>,
    class_names: BTreeMap<u8, &'static str>,
    /// Effects committed per domain origin (RFC 001 rule 17): connections and worlds.
    seq: BTreeMap<Identity, u64>,
    /// The actors that faulted, for `deliver`.
    pub dead: BTreeSet<Identity>,
    /// The guests that faulted and whose domains have not yet been told (`Domain::faulted`), in
    /// the order they faulted.
    unheard: Vec<Identity>,
    /// Each port's place for the display stream (RFC 005 rule 14): the connection's index in
    /// id order and the port's index in the connection, for the ports both fit.
    display_index: BTreeMap<(Identity, u32), (u16, u8)>,
    /// The flights of the batch in progress, when a front end subscribed to the display stream.
    display: Option<Vec<DisplayRecord>>,
}

impl Composite {
    /// Compose for a scenario: the classes must not collide (a Host defect, never a scenario's).
    pub fn new(
        scenario: &Manifest,
        mut domains: Vec<Box<dyn Domain>>,
        root_seed: u64,
    ) -> Result<Self, &'static str> {
        let mut class_names: BTreeMap<u8, &'static str> = [
            (0, "control"),
            (CLASS_TIMER, "timer"),
            (CLASS_MESSAGE, "message"),
        ]
        .into_iter()
        .collect();
        let mut by_class = BTreeMap::new();
        let mut by_kind = BTreeMap::new();
        let mut by_module = BTreeMap::new();
        for (i, d) in domains.iter().enumerate() {
            for w in d.worlds() {
                for (module, _) in &w.imports {
                    // Several worlds of one domain may import one interface; two domains may not.
                    if by_module
                        .insert(module.clone(), i)
                        .is_some_and(|other| other != i)
                    {
                        return Err("import interface assigned twice");
                    }
                }
            }
            for (class, name) in d.classes() {
                if class_names.insert(class, name).is_some() {
                    return Err("event class assigned twice");
                }
                by_class.insert(class, i);
            }
            for kind in d.intervention_kinds() {
                if kind == "message" || by_kind.insert(kind.to_string(), i).is_some() {
                    return Err("intervention kind assigned twice");
                }
            }
        }
        let index = |ty: &str| domains.iter().position(|d| d.name() == domain_of(ty));
        let mut by_port = BTreeMap::new();
        let mut by_builtin = BTreeMap::new();
        for a in &scenario.actors {
            for p in &a.ports {
                if let Some(i) = index(&p.r#type) {
                    by_port.insert((a.id, p.id), i);
                }
            }
            if let ActorKind::Builtin(kind) = &a.kind
                && let Some(i) = index(kind)
            {
                by_builtin.insert(a.id, (i, kind.clone()));
            }
        }
        let mut by_target = BTreeMap::new();
        for c in &scenario.connections {
            if let Some(i) = index(scenario.connection_domain(c)) {
                by_target.insert(c.id, i);
            }
        }
        for (n, name) in scenario.domains.iter().enumerate() {
            if let Some(i) = domains.iter().position(|d| d.name() == name) {
                by_target.insert(florn_model::manifest::WORLD_IDENTITY_BASE + n as u32, i);
            }
        }
        let compounding = domains
            .iter()
            .enumerate()
            .filter(|(_, d)| d.worlds().iter().any(|w| !w.compounds.is_empty()))
            .map(|(i, _)| i)
            .collect();
        for d in &mut domains {
            d.compose(scenario, root_seed);
        }
        let mut display_index = BTreeMap::new();
        for (i, c) in scenario.connections.iter().enumerate() {
            let Ok(connection) = u16::try_from(i) else {
                break;
            };
            for (j, p) in c.ports.iter().enumerate() {
                if let Ok(port) = u8::try_from(j) {
                    display_index.insert((p.actor, p.port), (connection, port));
                }
            }
        }
        Ok(Self {
            core: CoreWorld::from_scenario(scenario),
            domains,
            by_port,
            by_class,
            by_target,
            by_kind,
            by_module,
            by_builtin,
            compounding,
            class_names,
            seq: BTreeMap::new(),
            dead: BTreeSet::new(),
            unheard: Vec::new(),
            display_index,
            display: None,
        })
    }

    /// The scheduled changes of a kind they would not be read as without one (RFC 015 finding
    /// C-1), checked once the domains are composed: the kind's domain reads the content against
    /// the target as it reads a request (`check_intervention`, RFC 005 rule 26), and a `message`
    /// goes to an actor and, to a built-in, only if its domain accepts one (finding C-7). The
    /// refusal is a load's (RFC 004 rule 20): the domain's own code where it has one, else
    /// `change.unsupported`, naming the field of the scenario that is at fault. Every one is
    /// reported.
    pub fn check_changes(&mut self, scenario: &Manifest) -> Vec<Notification> {
        let mut out = Vec::new();
        for (i, c) in scenario.changes.iter().enumerate() {
            // A change without a `kind`, and one that names the kind it is read as, are one
            // change: the core and the domains check it with the scenario (`validate`).
            let Some(kind) = c.hashed_kind() else {
                continue;
            };
            let at = |what: &str| format!("changes[{i}].{what}");
            let target = match &c.target {
                ChangeTarget::Actor(id) => scenario.actor(*id).map(|a| a.name.clone()),
                ChangeTarget::Connection(id) => scenario.connection(*id).map(|k| k.name.clone()),
                ChangeTarget::World(n) => scenario
                    .domains
                    .get(*n as usize)
                    .map(|d| format!("world:{d}")),
            }
            .unwrap_or_default();
            // A load's refusal is RFC 004 rule 20's: the domain's own code where it has one,
            // else `change.unsupported`. `control.invalid` is a request's.
            let unsupported = |what: &str| change_unsupported(at(what), &target);
            if kind == KIND_MESSAGE {
                let ChangeTarget::Actor(id) = &c.target else {
                    out.push(unsupported("target"));
                    continue;
                };
                if let Some((d, _)) = self.builtin(*id)
                    && !d.accepts_message(*id)
                {
                    out.push(unsupported("target"));
                }
                continue;
            }
            let Some(d) = self.of_kind(kind) else {
                out.push(unsupported("kind"));
                continue;
            };
            // A change that would do nothing is refused (RFC 004 rule 20), with a `kind` too.
            if c.payload.is_empty() {
                out.push(unsupported("payload"));
                continue;
            }
            if let Err(n) = d.check_intervention(c.target.identity(), kind, &c.payload) {
                // What the domain says of a request, at the field this scenario spells.
                let field = n.params.iter().find_map(|(k, v)| match (k.as_str(), v) {
                    ("field", florn_control::Value::Text(t)) => Some(t.as_str()),
                    _ => None,
                });
                let what = match field {
                    Some("kind") => "kind".to_string(),
                    Some("target") => "target".to_string(),
                    Some(f) => match f.strip_prefix("content.") {
                        Some(key) => format!("payload.{key}"),
                        None => "payload".to_string(),
                    },
                    None => "payload".to_string(),
                };
                if n.code == "control.invalid" {
                    out.push(unsupported(&what));
                } else {
                    let mut n = *n;
                    n.scope = florn_control::Scope::field(at(&what));
                    for (k, v) in &mut n.params {
                        if k == "field" {
                            *v = florn_control::Value::Text(at(&what));
                        }
                    }
                    out.push(n);
                }
            }
        }
        out
    }

    /// A guest faulted: it is dead for `deliver`, and its domains are to be told (RFC 015 finding
    /// C-5 (a)) once the event is handled.
    pub fn fault(&mut self, actor: Identity) {
        if self.dead.insert(actor) {
            self.unheard.push(actor);
        }
    }
    /// The guests whose faults the domains have not heard, in order; told once.
    pub fn take_unheard(&mut self) -> Vec<Identity> {
        std::mem::take(&mut self.unheard)
    }
    /// Tell the domains that own a port of `actor` that it faulted, in the order of the scenario's
    /// domains, and collect what they ask for.
    pub fn faulted(&mut self, now: Instant, actor: Identity) -> Vec<Action> {
        let owners: BTreeSet<usize> = self
            .by_port
            .range((actor, 0)..=(actor, u32::MAX))
            .map(|(_, i)| *i)
            .collect();
        owners
            .into_iter()
            .flat_map(|i| self.domains[i].faulted(now, actor))
            .collect()
    }
    /// Write the display stream's flights from now on, or stop.
    pub fn set_display(&mut self, on: bool) {
        self.display = on.then(Vec::new);
    }
    /// The flights since the last take, in order; empty when the display is off.
    pub fn take_display(&mut self) -> Vec<DisplayRecord> {
        self.display
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }

    pub fn core(&self) -> &CoreWorld {
        &self.core
    }
    pub fn domains(&self) -> &[Box<dyn Domain>] {
        &self.domains
    }
    pub fn domains_mut(&mut self) -> &mut [Box<dyn Domain>] {
        &mut self.domains
    }
    /// The class names of the composed world (RFC 001 rule 15).
    pub fn class_names(&self) -> &BTreeMap<u8, &'static str> {
        &self.class_names
    }
    /// The domain of an event class, if a domain owns it.
    pub fn of_class(&mut self, class: u8) -> Option<&mut dyn Domain> {
        let i = *self.by_class.get(&class)?;
        Some(self.domains[i].as_mut())
    }
    /// Lend out the domain of an event class for the length of a call into a guest (RFC 012
    /// finding F-3: "the Host lends the domain out for the call"): the call needs the whole run,
    /// of which this world is a part, so the domain leaves it. A placeholder that answers no
    /// import, delivers nothing and handles nothing stands in its place; [`Self::take_back`]
    /// puts the domain back. `None` when no domain owns the class, or its world declares no
    /// compound activation (then nothing is lent and the event is handled in place).
    pub fn lend_class(&mut self, class: u8) -> Option<(usize, Box<dyn Domain>)> {
        let i = *self.by_class.get(&class)?;
        if !self.compounding.contains(&i) {
            return None;
        }
        let name = self.domains[i].name();
        Some((
            i,
            std::mem::replace(&mut self.domains[i], Box::new(Lent { name })),
        ))
    }
    /// Lend out the domain at `index` for the start hook, as [`Self::lend_class`] does for an
    /// event: `None` when its world declares no compound activation (nothing is lent, and the
    /// hook is called in place with a handle that refuses everything).
    pub fn lend_index(&mut self, index: usize) -> Option<Box<dyn Domain>> {
        if !self.compounding.contains(&index) {
            return None;
        }
        let name = self.domains[index].name();
        Some(std::mem::replace(
            &mut self.domains[index],
            Box::new(Lent { name }),
        ))
    }
    /// Put a lent domain back.
    pub fn take_back(&mut self, index: usize, domain: Box<dyn Domain>) {
        self.domains[index] = domain;
    }
    /// The domain of a change target (a connection or a world of its).
    pub fn of_target(&mut self, target: Identity) -> Option<&mut dyn Domain> {
        let i = *self.by_target.get(&target)?;
        Some(self.domains[i].as_mut())
    }
    pub fn of_kind(&self, kind: &str) -> Option<&dyn Domain> {
        let i = *self.by_kind.get(kind)?;
        Some(self.domains[i].as_ref())
    }
    /// The domain whose world imports `module` (RFC 008 rule 1, `answer`).
    pub fn of_module(&mut self, module: &str) -> Option<&mut dyn Domain> {
        let i = *self.by_module.get(module)?;
        Some(self.domains[i].as_mut())
    }
    pub fn of_kind_mut(&mut self, kind: &str) -> Option<&mut dyn Domain> {
        let i = *self.by_kind.get(kind)?;
        Some(self.domains[i].as_mut())
    }
    /// A built-in actor's domain and kind.
    pub fn builtin(&mut self, actor: Identity) -> Option<(&mut dyn Domain, String)> {
        let (i, kind) = self.by_builtin.get(&actor)?.clone();
        Some((self.domains[i].as_mut(), kind))
    }
    pub fn is_builtin(&self, actor: Identity) -> bool {
        self.by_builtin.contains_key(&actor)
    }
    /// The next sequence number of a domain origin (RFC 001 rule 17).
    pub fn next_seq(&mut self, origin: Identity) -> u64 {
        let n = self.seq.entry(origin).or_insert(0);
        *n += 1;
        *n
    }
    /// Every domain's state, by name, for a checkpoint; domains without state are left out.
    /// The sequence counters of the domain origins (RFC 001 rule 17), part of a checkpoint:
    /// an event's key carries them, so a run restored without them would order ties otherwise.
    pub fn origin_seqs(&self) -> Vec<(Identity, u64)> {
        self.seq.iter().map(|(o, s)| (*o, *s)).collect()
    }
    pub fn restore_origin_seqs(&mut self, seqs: &[(Identity, u64)]) {
        self.seq = seqs.iter().copied().collect();
    }
    pub fn export(&self) -> BTreeMap<String, Vec<u8>> {
        self.domains
            .iter()
            .filter_map(|d| {
                let bytes = d.export();
                (!bytes.is_empty()).then(|| (d.name().to_string(), bytes))
            })
            .collect()
    }
    /// Restore every domain's state; `false` when a domain refused its bytes, and then **every
    /// domain is as it was**: the ones that had applied theirs are given back what they exported
    /// first (a domain accepts exactly what its `export` produces; RFC 015 rule 20).
    pub fn restore(&mut self, states: &BTreeMap<String, Vec<u8>>) -> bool {
        let before = self.export();
        for i in 0..self.domains.len() {
            let d = &mut self.domains[i];
            let bytes = states.get(d.name()).map(Vec::as_slice).unwrap_or(&[]);
            if !d.restore(bytes) {
                // The refusing domain changed nothing (the same rule); those before it did.
                for earlier in &mut self.domains[..i] {
                    let own = before.get(earlier.name()).map(Vec::as_slice).unwrap_or(&[]);
                    let _ = earlier.restore(own);
                }
                return false;
            }
        }
        true
    }
}

impl World for Composite {
    fn deliver(
        &mut self,
        now: Instant,
        origin: Identity,
        seq: u64,
        port: u32,
        payload: &[u8],
    ) -> Vec<Delivery> {
        let deliveries = match self.by_port.get(&(origin, port)) {
            Some(&i) => self.domains[i].deliver(now, origin, seq, port, payload, &self.dead),
            None => self.core.deliver(now, origin, seq, port, payload),
        };
        // A delivery with a delay is in flight for that long (RFC 005 rule 14, `flight`), unless it
        // comes back to its own sender: it does not travel toward anyone (RFC 015 finding C-5 (d)).
        if let Some(display) = &mut self.display
            && let Some(&(connection, from)) = self.display_index.get(&(origin, port))
        {
            display.extend(
                deliveries
                    .iter()
                    .filter(|d| d.delay > 0 && d.target != origin)
                    .map(|d| DisplayRecord::Flight {
                        connection,
                        port: from,
                        delay: d.delay as f32,
                        sent: now.tick,
                    }),
            );
        }
        deliveries
    }
}

/// What stands in a [`Composite`] for a domain that is lent out (see [`Composite::lend_class`]):
/// it has the lent domain's name. A guest that calls an import of the lent domain's world
/// meanwhile is refused (`answer` gives `None`), as a guest of a compound activation that asks
/// for what the domain cannot give. **Every other method panics**: reaching a lent domain is a
/// defect of the Host, and a later unit that does must fail at once and not read a default.
struct Lent {
    name: &'static str,
}

impl Lent {
    fn reached(&self, what: &str) -> ! {
        panic!(
            "the domain `{}` is lent out for a call into a guest and `{what}` was asked of it",
            self.name
        )
    }
}

impl Domain for Lent {
    fn name(&self) -> &'static str {
        self.name
    }
    fn connection_types(&self) -> Vec<&'static str> {
        self.reached("connection_types")
    }
    fn port_types(&self) -> Vec<&'static str> {
        self.reached("port_types")
    }
    fn builtin_kinds(&self) -> Vec<&'static str> {
        self.reached("builtin_kinds")
    }
    fn builtin_channels(&self, _: &str) -> Vec<u32> {
        self.reached("builtin_channels")
    }
    fn intervention_kinds(&self) -> Vec<&'static str> {
        self.reached("intervention_kinds")
    }
    fn classes(&self) -> Vec<(u8, &'static str)> {
        self.reached("classes")
    }
    fn units(&self) -> Vec<UnitDef> {
        self.reached("units")
    }
    fn worlds(&self) -> Vec<DomainWorld> {
        self.reached("worlds")
    }
    fn validate(&self, _: &Manifest) -> Vec<Notification> {
        self.reached("validate")
    }
    fn validate_module(&self, _: &str, _: &ModuleManifest) -> Vec<Notification> {
        self.reached("validate_module")
    }
    fn compose(&mut self, _: &Manifest, _: u64) {
        self.reached("compose")
    }
    fn deliver(
        &mut self,
        _: Instant,
        _: Identity,
        _: u64,
        _: u32,
        _: &[u8],
        _: &BTreeSet<Identity>,
    ) -> Vec<Delivery> {
        self.reached("deliver")
    }
    fn change(&mut self, _: Instant, _: Identity, _: &DomainMap) -> Vec<Action> {
        self.reached("change")
    }
    fn check_intervention(
        &self,
        _: Identity,
        _: &str,
        _: &DomainMap,
    ) -> Result<(), Box<Notification>> {
        self.reached("check_intervention")
    }
    fn intervene(&mut self, _: Instant, _: Identity, _: &str, _: &DomainMap) -> Vec<Action> {
        self.reached("intervene")
    }
    fn event(&mut self, _: &DomainEvent, _: bool) -> Vec<Action> {
        self.reached("event")
    }
    fn event_calling(&mut self, _: &DomainEvent, _: bool, _: &mut dyn CallIn) -> Vec<Action> {
        self.reached("event_calling")
    }
    fn start_calling(
        &mut self,
        _: &mut dyn CallIn,
        _: &[Guest],
    ) -> Result<Vec<Action>, Box<Notification>> {
        self.reached("start_calling")
    }
    fn end_requested(&mut self) -> Option<EndRequest> {
        self.reached("end_requested")
    }
    fn limit_reached(&mut self) -> Option<Limit> {
        self.reached("limit_reached")
    }
    fn faulted(&mut self, _: Instant, _: Identity) -> Vec<Action> {
        self.reached("faulted")
    }
    fn take_notices(&mut self) -> Vec<Notification> {
        self.reached("take_notices")
    }
    fn accepts_message(&self, _: Identity) -> bool {
        self.reached("accepts_message")
    }
    fn restored(&mut self, _: &[Guest]) {
        self.reached("restored")
    }
    fn tolerance(&self) -> Option<Tolerance> {
        self.reached("tolerance")
    }
    fn continuous_actor(&self, _: Identity) -> bool {
        self.reached("continuous_actor")
    }
    fn numeric_fields(&self, _: Identity, _: Site, _: &[u8]) -> Option<Numeric> {
        self.reached("numeric_fields")
    }
    fn display_series(&self, _: Identity, _: u32, _: &[u8]) -> Vec<(u8, f64)> {
        self.reached("display_series")
    }
    fn inspect(&self, _: Identity) -> Option<Vec<InspectField>> {
        self.reached("inspect")
    }
    fn faulted_policy(&self) -> FaultPolicy {
        self.reached("faulted_policy")
    }
    fn undelivered(&mut self, _: &DomainEvent) -> Vec<Action> {
        self.reached("undelivered")
    }
    fn answer(&mut self, _: Identity, _: &str, _: &[Val]) -> Option<Val> {
        None
    }
    fn builtin(&mut self, _: Identity, _: &str, _: &BuiltinEvent<'_>, _: &mut Sink) {
        self.reached("builtin")
    }
    fn decode(&self, _: &str, _: &[u8]) -> Option<Vec<(String, String)>> {
        self.reached("decode")
    }
    fn telemetry(&self) -> Vec<(&'static str, Vec<(&'static str, &'static str)>)> {
        self.reached("telemetry")
    }
    fn export(&self) -> Vec<u8> {
        self.reached("export")
    }
    fn restore(&mut self, _: &[u8]) -> bool {
        self.reached("restore")
    }
}

#[cfg(test)]
mod tests;
