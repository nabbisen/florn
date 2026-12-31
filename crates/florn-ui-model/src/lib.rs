//! The view model (RFC 005 rule 37; external design §3): what is shown, over the control
//! interface's types only. A shell feeds it every message the Host sends and every display
//! batch, asks it for the messages it wants sent (the outbox), and draws the scene from it.
//! It holds selection, the visible area, the time window and filters, the fields of the
//! inspectors and the draft, and nothing a language decides: every text a person reads comes
//! from the shell's catalogue, keyed by the codes and names kept here. It compiles and tests
//! natively, with no framework, `web-sys`, `js-sys` or `wasm-bindgen` (checked in CI).
//!
//! The 60 Hz path (rule 39) is `display`: a batch of records goes to the topology and the
//! scene reads it; nothing reactive runs per record.
#![forbid(unsafe_code)]

pub mod amount;
pub mod draft;
mod engine;
pub mod fields;
pub mod gap;
pub mod goto;
/// The control interface, for a scene or a shell to name its types through the view model.
pub use florn_control;
pub mod inspector;
pub mod market;
pub mod plot;
pub mod series;
pub mod stream;
pub mod time;
pub mod timeline;
pub mod topology;
pub mod workspace;

use std::collections::{BTreeMap, VecDeque};

use florn_control::message::{
    ActorInfo, CapacityInfo, CheckpointSummary, ExportPreview, Inspection, ModuleSummary,
    RunStateInfo, ScenarioSummary, SupportInfo, TelemetryRecord,
};
use florn_control::{
    Answer, At, Command, Ends, ExportKind, FieldValue, FileKind, Message, Notification, Pacing,
    Progress, Query, Residency, RunState, Scope, SeedChoice, Severity, Subscription, TraceLeftOut,
    Unit, Value, intervention_content,
};

pub use draft::Draft;
pub use fields::Field;
pub use inspector::Inspector;
pub use plot::Plots;
pub use series::SeriesSet;
pub use timeline::Timeline;
pub use topology::{Point, Topology, Viewport};
pub use workspace::Workspace;

/// What is selected (external design §3.6).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Selection {
    #[default]
    None,
    Actor(u32),
    Connection(u32),
    /// A message of a timeline entry. `send` `None` is the entry's own message: the one it is the
    /// arrival of, or else the first its activation sent. `Some(i)` is its activation's send `i`.
    Message {
        entry: usize,
        send: Option<usize>,
    },
    World,
}

/// The run as the status line shows it (§3.3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunView {
    pub state: RunState,
    pub now: Option<At>,
    pub handled: u64,
    pub records: u64,
    pub chain: Option<String>,
    pub seed: Option<u64>,
    pub pacing: Pacing,
    pub ended: Option<String>,
    pub reproducible: bool,
    pub run_id: Option<String>,
    /// The run was found ended by a progress message or the `run.ended` notification and the
    /// state answer that carries its digest, its end and its reproducibility has not come: until
    /// it does, `chain` and (after a progress message) `ended` are `None` and `reproducible` is
    /// not known, never the values of an earlier answer.
    pub answer_pending: bool,
    /// A branch's parent (RFC 009 rule 12): the instant branched at and the parent's run id.
    pub parent: Option<(u64, String)>,
}

impl Default for RunView {
    fn default() -> Self {
        Self {
            state: RunState::NoScenario,
            now: None,
            handled: 0,
            records: 0,
            chain: None,
            seed: None,
            pacing: Pacing::Fastest,
            ended: None,
            reproducible: true,
            run_id: None,
            answer_pending: false,
            parent: None,
        }
    }
}

/// What the status area says beyond the instant (§3.13; §3.8 "nothing silent").
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// `shared` or `messages`, from `telemetry.transport`.
    pub transport: Option<String>,
    /// Records the display path dropped in this run, from `telemetry.dropped`.
    pub dropped: u64,
    /// `enum(limiting-factor)` from `host.limited-by`.
    pub limited_by: Option<String>,
    /// The replay's outcome code, when a replay ran.
    pub replay: Option<String>,
    /// The resident count and the actor count of a swapping run (RFC 009 rule 14).
    pub swapping: Option<(u64, u64)>,
}

/// What is offered after a run record was refused as too large: the record without its trace
/// and payloads, which the page can assemble.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExportOffer {
    pub size: u64,
    pub maximum: u64,
    pub without_trace: u64,
}

/// The events and the timeline's lines from notifications, as they stood when the run moved
/// back.
#[derive(Clone, Debug, Default, PartialEq)]
struct Aside {
    events: Vec<(At, u32, String, String)>,
    entries: Vec<timeline::Entry>,
}

/// What stands after a move back: what was set aside and the run has passed, less what has been
/// said again, then what has been said.
fn merged<T: PartialEq>(before: Vec<T>, heard: Vec<T>, passed: impl Fn(&T) -> bool) -> Vec<T> {
    let mut again: Vec<&T> = heard.iter().collect();
    let mut out: Vec<T> = before
        .into_iter()
        .filter(|b| passed(b))
        .filter(|b| match again.iter().position(|h| *h == b) {
            Some(i) => {
                again.swap_remove(i);
                false
            }
            None => true,
        })
        .collect();
    drop(again);
    out.extend(heard);
    out
}

/// A backward move waiting for the person's word (RFC 009 rule 19): the tick, and every
/// intervention the move would undo (rule 8): those applied after it and those asked and not yet
/// applied. The list follows the view while the question stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GoBack {
    pub tick: u64,
    pub undone: Vec<InterventionView>,
}

/// A file in origin storage (RFC 009 rule 16), as the loader lists it: a cache of what the
/// person opened, saved or imported, each by its hash with the name they gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredFile {
    /// `enum(file-kind)`.
    pub kind: String,
    pub name: String,
    /// The file's hash, hex: the key.
    pub key: String,
    pub bytes: u64,
}

/// A file the Host built: for the person's disk, or kept in origin storage only (a branch's
/// parent record, RFC 009 rule 11).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exported {
    pub kind: FileKind,
    pub name: String,
    pub bytes: Vec<u8>,
    pub keep_only: bool,
}

/// An intervention of this run (§3.5): asked, then applied at an instant the Host reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InterventionView {
    pub target: u32,
    pub kind: String,
    pub content: Vec<(String, String)>,
    /// The fields as they were asked, each with its type: what asking again sends.
    fields: Vec<(String, FieldValue)>,
    pub requested_at: Option<u64>,
    pub applied_at: Option<At>,
    /// This view's name for the request, which the Host's answer carries back; none for one it
    /// did not ask for.
    reference: u64,
    /// The Host has taken the request: only then can an instant it reports be this one's.
    accepted: bool,
    /// Applied, and the run moved back since: the Host says it again if the way forward passes
    /// it, and that is this one.
    awaits_again: bool,
}

/// Why an intervention cannot become a scheduled change of the scenario (§3.5 item 5; RFC 004
/// rule 20: a change is applied or refused, never ignored). Every kind of intervention can, since
/// a change carries its `kind` (RFC 015 finding C-1): what is left is what this view does not have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotKept {
    /// It was never applied, so it has no instant.
    Pending,
    /// This view does not know what it changed: a replay applied it, and its record names the
    /// kind and the instant but not the content.
    Content,
    /// Its target (or, for a `message`, its port) is not in the scenario's draft.
    Target,
}

/// The core's own intervention kind, a frame sent to an actor's port (RFC 001 rule 33); this crate
/// depends on `florn-control` only, so it spells the name the model's `KIND_MESSAGE` has.
const KIND_MESSAGE: &str = "message";
/// The circuit domain's kind that sets a source's value, whose content names an actor.
const KIND_SOURCE: &str = "source";

impl InterventionView {
    /// Whether it can be kept as a scheduled change of `draft`, or why not.
    pub fn keep(&self, draft: &draft::Draft) -> Result<(), NotKept> {
        if self.applied_at.is_none() {
            return Err(NotKept::Pending);
        }
        if self.content.is_empty() {
            return Err(NotKept::Content);
        }
        if draft.target_name(self.target).is_none() {
            return Err(NotKept::Target);
        }
        if self.kind == KIND_SOURCE && self.source_actor(draft).is_none() {
            return Err(NotKept::Target);
        }
        if self.kind == KIND_MESSAGE && self.message_port(draft).is_none() {
            return Err(NotKept::Target);
        }
        Ok(())
    }

    /// Whether keeping it moves it: an intervention applied at once landed at the next microstep
    /// of its instant, and a change acts at the start of its tick, before that tick's arrivals
    /// (RFC 015 finding C-1). One placed at a later tick is at microstep 0 there already
    /// (RFC 001 rule 34), so keeping it changes nothing. It is told by where it landed: a request
    /// that named the current tick was applied at once too.
    pub fn moves_when_kept(&self) -> bool {
        self.applied_at.is_some_and(|a| a.microstep > 0)
    }

    /// Whether the instant `at` the Host reports can be this request's: at microstep 0 only one
    /// that named that tick when it was later than now; at a later microstep only one applied at
    /// once, which named no tick or one that had come (RFC 001 rule 34).
    fn may_have_landed(&self, at: At) -> bool {
        if at.microstep == 0 {
            self.requested_at == Some(at.tick)
        } else {
            self.requested_at.is_none_or(|t| t <= at.tick)
        }
    }

    /// The content of the change that keeps it, with names where the request had identities, since
    /// a scenario is read by people (RFC 004 rule 11): a `message`'s port and a `source`'s actor by
    /// name. The identity a `node` or a `signal` request may carry beside its target is the target
    /// again, which the change names already.
    fn change_payload(&self, draft: &draft::Draft) -> Vec<(String, String)> {
        let field = |k: &str| {
            self.content
                .iter()
                .find(|(n, _)| n == k)
                .map(|(_, v)| v.clone())
        };
        match self.kind.as_str() {
            KIND_MESSAGE => vec![
                ("port".into(), self.message_port(draft).unwrap_or_default()),
                ("payload".into(), field("payload").unwrap_or_default()),
            ],
            kind => self
                .content
                .iter()
                .filter(|(k, _)| {
                    !(kind == "node" && k == "actor" || kind == "signal" && k == "connection")
                })
                .map(|(k, v)| match self.source_actor(draft) {
                    Some(name) if kind == KIND_SOURCE && k == "actor" => (k.clone(), name),
                    _ => (k.clone(), v.clone()),
                })
                .collect(),
        }
    }

    /// The name, in `draft`, of the actor a `source` sets: the request carries its identity, or its
    /// name already.
    fn source_actor(&self, draft: &draft::Draft) -> Option<String> {
        let actor = &self.content.iter().find(|(k, _)| k == "actor")?.1;
        match actor.parse::<u32>() {
            Ok(id) => draft.actor_name(id),
            Err(_) => Some(actor.clone()),
        }
    }

    /// The name of the port a `message` was sent to, in `draft`.
    fn message_port(&self, draft: &draft::Draft) -> Option<String> {
        let port: u32 = self
            .content
            .iter()
            .find(|(k, _)| k == "port")?
            .1
            .parse()
            .ok()?;
        draft
            .actors
            .iter()
            .find(|a| a.id == self.target)?
            .ports
            .iter()
            .find(|(id, _, _)| *id == port)
            .map(|(_, name, _)| name.clone())
    }
}

/// The state of a plant that stopped converging (RFC 013 rule 17; RFC 014 rule 9): the cause, with
/// the device named; the next steps are the catalogue's words for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NonConvergence {
    pub actor: String,
    pub tick: u64,
    pub iterations: u64,
}

/// A notification shown as a state (§3.8), until dismissed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub notification: Notification,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ViewModel {
    pub scenario: Option<ScenarioSummary>,
    pub run: RunView,
    pub capacity: Option<CapacityInfo>,
    pub support: Option<SupportInfo>,
    pub status: Status,
    pub topology: Topology,
    pub timeline: Timeline,
    /// The series of the scenario's reports, with retention (RFC 014 rules 3 to 5).
    pub series: SeriesSet,
    /// The plots' window, toggles and cursor (rule 7): what a person looks at, not the run's.
    pub plots: Plots,
    /// The scene and the panels the scenario's domains call for (rule 15, item 2).
    pub workspace: Workspace,
    pub interventions: Vec<InterventionView>,
    /// The ended run's interventions, kept so that a person can turn them into scheduled
    /// changes or discard them (§3.3, Reset).
    pub kept: Vec<InterventionView>,
    pub notices: Vec<Notice>,
    pub selection: Selection,
    pub inspector: Inspector,
    pub draft: Draft,
    /// The modules admitted from files or the palette (§3.9): shown before they can be
    /// placed, and placeable in the draft.
    pub admitted: Vec<ModuleSummary>,
    /// The last export's preview (§3.9: explicit and previewed), until confirmed or dismissed.
    pub preview: Option<ExportPreview>,
    /// The record of the run branched from is kept without its trace, and why: the Host kept it
    /// for the person unasked, so it is said here (RFC 009, amended 2026-12-31).
    pub parent_left_out: Option<TraceLeftOut>,
    /// The run's kept checkpoints (RFC 009 rule 3), as the Host last listed them.
    pub checkpoints: Vec<CheckpointSummary>,
    /// The last confirmed export: the file to hand to the person, taken by the shell.
    pub exported: Option<Exported>,
    /// The export being previewed, for the confirmation to name the same kind.
    pub pending_export: Option<ExportKind>,
    /// A run record the Host refused as too large for the page (`export.too-large`), with what
    /// the record without its trace and payloads would weigh when that is within the maximum:
    /// the one thing offered then. Cleared by the next export asked for.
    pub export_offer: Option<ExportOffer>,
    /// Interventions undone by a move backward (RFC 009 rule 8), to re-apply or discard.
    pub undone: Vec<InterventionView>,
    /// A backward move that would undo interventions, waiting for the person's word (rule 19).
    pub go_back: Option<GoBack>,
    /// Where new runs' actors live (RFC 009 rule 14): the person's choice.
    pub residency: Residency,
    /// Origin storage's files (rule 16), as the loader lists them, and its size.
    pub files: Vec<StoredFile>,
    pub storage_bytes: u64,
    /// The admitted hash of each module admitted from a file, by its source hash (rule 17).
    pub admitted_hashes: BTreeMap<String, String>,
    /// The latest report on each actor's channels: (at, payload).
    reports: BTreeMap<u32, BTreeMap<u32, (At, Vec<u8>)>>,
    /// The world's events so far: (at, target, event, detail).
    events: Vec<(At, u32, String, String)>,
    outbox: Vec<Message>,
    /// What the engine said when it stopped the Host's module (`engine.rs`): the first time only.
    engine_trap: Option<String>,
    /// The reference of the latest `intervene` this view asked, counted over its whole life, so
    /// that a late answer never meets another request.
    last_reference: u64,
    /// Trace records fetched so far, and whether a window is on its way.
    trace_seen: u64,
    window_pending: bool,
    /// How many records the timeline's window on its way was asked for.
    window_asked: u64,
    /// The name of the parent's record asked for at a branch, until it arrives.
    parent_record: Option<String>,
    /// The samples the display dropped, and the fill that makes them good (RFC 017 rule 3).
    gap: gap::Gap,
    stream: stream::Stream,
    /// The `payload` and `decode` queries on their way, oldest first, each as the message it was
    /// asked for (its timeline entry and its payload's digest). The Host answers in the order it
    /// is asked, so each answer is matched to its own query and dropped when another message is
    /// shown by then.
    payload_asked: VecDeque<(usize, String)>,
    decode_asked: VecDeque<(usize, String)>,
    /// A `load-scenario` on its way: its refusals go to the draft's fields.
    loading_draft: bool,
    /// A scenario a person opened (a lab or a file) is on its way: its answer sets the pace. It holds
    /// the hash of the scenario that was loaded before (empty for none): an answer that still
    /// describes that one, as the Host may send while it loads the next, is not the one awaited.
    opening: Option<String>,
    /// The pace the scenario just opened asks for (its domains', `Workspace::pace`), once, for the
    /// shell to apply; a lab may name its own.
    opened_pace: Option<u64>,
    /// Trace records of the run the Host holds, from the last progress or state.
    records_available: u64,
    /// What the domains say of the elements the view shows, the latest answer of each `inspect`
    /// query by identity (RFC 014 rule 9; RFC 012 finding F-12): the selected built-in, net or
    /// signal and the circuit's world, asked again at each progress. Reads of the last accepted
    /// state: asking changes no digest (RFC 001 rule 39).
    pub inspections: BTreeMap<u32, Inspection>,
    inspect_asked: VecDeque<u32>,
    /// The plant stopped converging, from `circuit.non-convergence` (RFC 013 rule 17): the device
    /// with the largest residual, the tick and the iterations, until the next run.
    pub non_convergence: Option<NonConvergence>,
    /// A branch started: the next run identity is this run gone on, not a new run.
    branching: Option<String>,
    /// A checkpoint file was given to the Host: the run it starts has its records from the
    /// checkpoint's count on, not from the first, until its state says how many that is.
    from_checkpoint: bool,
    /// The first record of the trace the Host has: not 0 in a run from a checkpoint file.
    trace_start: u64,
    /// The series never had what lies before this instant: 0, but for a run from a checkpoint
    /// file, where a span before it is one the chart does not hold.
    unread_before: u64,
    /// The last tick whose records may be before `trace_start`, when the run has not all of its
    /// own: from a checkpoint file, or a branch.
    unreadable_to: Option<u64>,
    /// The ticks whose samples were lost and cannot be read again ([`unheld`](Self::unheld)).
    unheld: Vec<(u64, u64)>,
    /// The series had let samples go when the run moved back: they are filled from the trace.
    rewound_lost: bool,
    /// The instant a move backward reached, said by `run.rewound`, until the state follows.
    rewound_to: Option<u64>,
    /// What the views had from notifications when the run moved back, until the state follows.
    aside: Option<Aside>,
}

impl ViewModel {
    pub fn new() -> Self {
        Self {
            draft: Draft::new("scenario"),
            ..Self::default()
        }
    }

    /// The messages the shell should send now, in order (they are gone from here).
    pub fn take_outbox(&mut self) -> Vec<Message> {
        std::mem::take(&mut self.outbox)
    }
    // Once the engine has stopped the Host's module nothing is sent: it would be a call into an
    // instance that stopped halfway (`engine.rs`).
    fn send(&mut self, m: Message) {
        if self.engine_trap.is_none() {
            self.outbox.push(m);
        }
    }
    fn command(&mut self, c: Command) {
        self.send(Message::Command(c));
    }
    fn query(&mut self, q: Query) {
        self.send(Message::Query(q));
    }

    /// The shell is connected to a Host: subscribe to everything a view reads and ask what
    /// the Host is.
    pub fn connect(&mut self) {
        self.send(Message::Subscribe(Subscription::Events));
        self.send(Message::Subscribe(Subscription::Progress));
        self.send(Message::Subscribe(Subscription::Telemetry {
            channels: Vec::new(),
            keep_one_in: 1,
        }));
        self.send(Message::Subscribe(Subscription::Display));
        self.query(Query::Support);
        self.query(Query::Capacity);
        self.query(Query::Scenario);
        self.query(Query::RunState);
    }

    // ---- what a person does (§3.3 to §3.5, §3.9, §3.10) ----

    /// Open a manifest or a package.
    pub fn open_scenario(&mut self, bytes: Vec<u8>) {
        self.loading_draft = false;
        self.opening = Some(
            self.scenario
                .as_ref()
                .map_or(String::new(), |s| s.sha256.clone()),
        );
        self.command(Command::LoadScenario { bytes });
        self.query(Query::Scenario);
        self.query(Query::RunState);
    }
    /// Load the draft as the scenario: the Host's refusals come back to the fields. A draft that
    /// dropped an actor of its scenario is not loaded (`Draft::can_apply`): nothing is sent, and
    /// the scenario that is loaded stays as it is.
    pub fn load_draft(&mut self) {
        if !self.draft.can_apply() {
            return;
        }
        self.opening = None;
        self.draft.commit_all();
        self.draft.apply_errors(&[]);
        let text = self.draft.to_toml();
        self.loading_draft = true;
        self.command(Command::LoadScenario {
            bytes: text.into_bytes(),
        });
        self.query(Query::Scenario);
        self.query(Query::RunState);
    }
    /// Supply a module the scenario references by hash.
    pub fn load_module(&mut self, bytes: Vec<u8>) {
        self.command(Command::LoadModule { bytes });
        self.query(Query::Scenario);
        self.query(Query::RunState);
    }
    /// Admit a module from a file, to show its manifest before it can be placed (§3.9).
    pub fn admit(&mut self, bytes: Vec<u8>) {
        self.command(Command::Admit { bytes });
    }
    /// The seed the open scenario declares (`[seed] root`, which every scenario has): the seed
    /// `Run`, `Step` and "Go to…" start a new run at, so that one file is one run in every session
    /// and in both Hosts, as `florn run` without `--seed` is. `None` only while no scenario is open.
    pub fn scenario_seed(&self) -> Option<u64> {
        self.scenario.as_ref().map(|s| s.seed)
    }
    /// The new run `Run`, `Step` and "Go to…" start from a ready or ended state: at the seed the
    /// open scenario declares.
    pub fn new_run_of_scenario(&mut self) {
        self.new_run(self.scenario_seed());
    }
    pub fn new_run(&mut self, seed: Option<u64>) {
        // Said by the new run's first entries, which arrive before its state does.
        self.status.swapping = None;
        self.from_checkpoint = false;
        self.command(Command::NewRun {
            seed: seed.map_or(SeedChoice::Choose, SeedChoice::Given),
            residency: self.residency,
        });
        self.query(Query::RunState);
        self.query(Query::Checkpoints);
    }
    /// Where the next runs' actors live (RFC 009 rule 14): asked for, never silent.
    pub fn set_residency(&mut self, residency: Residency) {
        self.residency = residency;
    }
    /// A run from a checkpoint file (RFC 009 rule 6).
    pub fn load_checkpoint(&mut self, bytes: Vec<u8>) {
        self.status.swapping = None;
        self.from_checkpoint = true;
        self.command(Command::LoadCheckpoint { bytes });
        self.query(Query::RunState);
        self.query(Query::Checkpoints);
    }
    /// "Go to…" (RFC 009 rule 19): forward, run to there; backward, say what would be undone
    /// first when the move undoes an intervention (`go_back`), else move at once. Returns
    /// whether the move was sent.
    pub fn goto(&mut self, tick: u64) -> bool {
        let now = self.run.now.map_or(0, |a| a.tick);
        if tick < now {
            let undone = self.undone_by_a_move_to(tick);
            if !undone.is_empty() {
                self.go_back = Some(GoBack { tick, undone });
                return false;
            }
        }
        self.step(Unit::ToTick(tick));
        true
    }
    /// The person's word on a backward move: it happens.
    pub fn confirm_go_back(&mut self) {
        if let Some(g) = self.go_back.take() {
            self.step(Unit::ToTick(g.tick));
        }
    }
    pub fn cancel_go_back(&mut self) {
        self.go_back = None;
    }
    /// An undone intervention asked for again at its instant (rule 8): a new request.
    pub fn reapply(&mut self, index: usize) {
        if index >= self.undone.len() {
            return;
        }
        let u = self.undone.remove(index);
        let at = u.applied_at.map(|a| a.tick).or(u.requested_at);
        self.intervene(u.target, &u.kind, u.fields, at);
    }
    pub fn discard_undone(&mut self, index: usize) {
        if index < self.undone.len() {
            self.undone.remove(index);
        }
    }
    /// "Take a checkpoint now" (RFC 009 rule 19).
    pub fn take_checkpoint(&mut self) {
        self.command(Command::Checkpoint);
        self.query(Query::Checkpoints);
    }
    /// "Branch from here" (rules 10 to 12): the parent's record is kept in origin storage.
    pub fn branch(&mut self) {
        self.command(Command::Branch);
        self.query(Query::RunState);
        self.query(Query::Checkpoints);
    }
    /// The files of origin storage, as the loader lists them (rule 16), and the cache's size.
    pub fn set_files(&mut self, files: Vec<StoredFile>, bytes: u64) {
        self.files = files;
        self.storage_bytes = bytes;
    }
    /// An eviction the browser made (rule 16): a plain fact, shown as a notice.
    pub fn evicted(&mut self, kind: &str, name: &str) {
        let n = Notification::new(
            "storage.evicted",
            Severity::Warning,
            Scope::file(name),
            Ends::Nothing,
        )
        .with("kind", Value::Enum(kind.into()))
        .with("name", Value::Text(name.into()));
        self.notices.push(Notice { notification: n });
    }
    /// The admitted hash of a module admitted from a file (rule 17), by its source hash.
    pub fn admitted_hash_of(&self, source_sha256: &str) -> Option<&str> {
        self.admitted_hashes.get(source_sha256).map(String::as_str)
    }
    /// Run at the chosen speed until paused or until `end`.
    pub fn run(&mut self) {
        let end = self.scenario.as_ref().map_or(u64::MAX, |s| s.end);
        self.command(Command::Advance {
            unit: Unit::ToTick(end),
        });
        self.query(Query::RunState);
    }
    pub fn pause(&mut self) {
        self.command(Command::Pause);
        self.query(Query::RunState);
    }
    /// Step by the unit shown on the control.
    pub fn step(&mut self, unit: Unit) {
        self.command(Command::Advance { unit });
        self.query(Query::RunState);
    }
    pub fn set_speed(&mut self, pacing: Pacing) {
        self.command(Command::SetPacing { pacing });
        self.query(Query::RunState);
    }
    /// End the run and return to tick 0 with the same inputs: the last run's seed, and before any
    /// run (the Host names none while the scenario is only ready) the one the scenario declares,
    /// never one the platform draws.
    pub fn reset(&mut self) {
        if matches!(self.run.state, RunState::Running | RunState::Paused) {
            self.command(Command::EndRun);
        }
        let seed = self.run.seed.or(self.scenario_seed());
        self.new_run(seed);
    }
    /// Advance so that the events of the selected timeline entry's instant are handled;
    /// backward (RFC 009 rule 19), as "Go to…" does, with the same word asked first.
    pub fn step_to(&mut self, entry: usize) {
        if let Some(e) = self.timeline.entries.get(entry) {
            let tick = e.at.tick.saturating_add(1);
            self.timeline.selected = Some(entry);
            self.goto(tick);
        }
    }
    /// An intervention of a domain's kind on a target (§3.5): the control that causes it says
    /// so; the Host applies it at the next instant boundary and reports where.
    pub fn intervene(
        &mut self,
        target: u32,
        kind: &str,
        fields: Vec<(String, FieldValue)>,
        at: Option<u64>,
    ) {
        let content = intervention_content(kind, &fields);
        self.last_reference += 1;
        let reference = self.last_reference;
        self.interventions.push(InterventionView {
            fields: fields.clone(),
            reference,
            accepted: false,
            awaits_again: false,
            target,
            kind: kind.into(),
            content: fields
                .iter()
                .map(|(k, v)| {
                    (
                        k.clone(),
                        match v {
                            FieldValue::Boolean(b) => b.to_string(),
                            FieldValue::Integer(i) => i.to_string(),
                            FieldValue::Text(t) => t.clone(),
                        },
                    )
                })
                .collect(),
            requested_at: at,
            applied_at: None,
        });
        self.command(Command::Intervene {
            target,
            content,
            at,
            reference: Some(reference),
        });
        self.follow_go_back();
    }
    /// Turn the ended run's interventions into scheduled changes of the draft (§3.5 item 5): each
    /// (`InterventionView::keep`) becomes a change that carries its `kind`, at its instant, and
    /// leaves the list; the others stay in it, and the shell says why. Nothing is saved as a change
    /// that would do nothing (RFC 004 rule 20).
    pub fn keep_as_changes(&mut self) {
        let unit = self
            .scenario
            .as_ref()
            .map(|x| draft::unit_of(&x.tick).to_string())
            .unwrap_or_default();
        let mut stay = Vec::new();
        for k in std::mem::take(&mut self.kept) {
            match (k.keep(&self.draft), k.applied_at) {
                (Ok(()), Some(at)) => {
                    let at = format!("{}{unit}", at.tick);
                    let content = k.change_payload(&self.draft);
                    let payload: Vec<(&str, &str)> = content
                        .iter()
                        .map(|(a, b)| (a.as_str(), b.as_str()))
                        .collect();
                    self.draft
                        .schedule_kind(&at, k.target, Some(&k.kind), &payload);
                }
                _ => stay.push(k),
            }
        }
        self.kept = stay;
    }
    /// Take a link down or bring it up (RFC 008 rule 13, the `link` kind).
    pub fn set_link(&mut self, connection: u32, up: bool) {
        self.intervene(
            connection,
            "link",
            vec![("enabled".into(), FieldValue::Boolean(up))],
            None,
        );
    }
    /// Take an actor down or bring it up (the `node` kind).
    pub fn set_node(&mut self, actor: u32, up: bool) {
        self.intervene(
            actor,
            "node",
            vec![("up".into(), FieldValue::Boolean(up))],
            None,
        );
    }
    /// Preview an export (§3.9: explicit and previewed), then write it with `confirm_export`.
    pub fn preview_export(&mut self, kind: ExportKind) {
        self.export_offer = None;
        self.pending_export = Some(kind);
        self.command(Command::Export {
            kind,
            confirmed: false,
        });
    }
    pub fn confirm_export(&mut self, kind: ExportKind) {
        self.export_offer = None;
        self.pending_export = Some(kind);
        self.command(Command::Export {
            kind,
            confirmed: true,
        });
    }
    /// The previewed export, written.
    pub fn confirm_pending_export(&mut self) {
        if let Some(kind) = self.pending_export {
            self.confirm_export(kind);
        }
    }
    /// Replay a run record (§3.10): the interface says the recorded interventions apply. A run
    /// in progress ends first; its interventions are kept (§3.3).
    pub fn replay(&mut self, record: Vec<u8>) {
        if matches!(self.run.state, RunState::Running | RunState::Paused) {
            self.command(Command::EndRun);
        }
        self.status.swapping = None;
        self.from_checkpoint = false;
        self.command(Command::Replay { record });
        self.query(Query::RunState);
    }
    /// The pace the scenario just opened asks for, once (see `opened_pace`).
    pub fn take_opened_pace(&mut self) -> Option<u64> {
        self.opened_pace.take()
    }
    /// The exported file, once; the shell writes it out, or keeps it in origin storage only.
    pub fn take_exported(&mut self) -> Option<Exported> {
        self.exported.take()
    }
    /// The record the Host refused as too large, without its trace and payloads: previewed.
    pub fn export_without_trace(&mut self) {
        if self.export_offer.is_some() {
            self.preview_export(ExportKind::RunRecord {
                trace: false,
                payloads: false,
            });
        }
    }
    pub fn dismiss_preview(&mut self) {
        self.export_offer = None;
        self.preview = None;
        self.pending_export = None;
    }
    pub fn dismiss(&mut self, notice: usize) {
        if notice < self.notices.len() {
            self.notices.remove(notice);
        }
    }

    // ---- selection and inspectors (§3.6) ----

    /// Select; the inspector's fields are set from the model now and not while a person
    /// types into them (rule 39).
    pub fn select(&mut self, s: Selection) {
        self.selection = s;
        self.inspector = match s {
            Selection::None => Inspector::None,
            Selection::Actor(id) => self.actor_inspector(id),
            Selection::Connection(id) => self.connection_inspector(id),
            Selection::Message { entry, send } => self.message_inspector(entry, send),
            Selection::World => Inspector::World(inspector::WorldInspector {
                domains: self
                    .scenario
                    .as_ref()
                    .map(|s| s.domains.clone())
                    .unwrap_or_default(),
                classes: self.timeline.class_names.clone(),
                events: self.events.clone(),
            }),
        };
        if let Selection::Actor(id) = s {
            self.query(Query::Actor { id });
        }
        self.refresh_inspections();
    }

    /// The identity of the circuit's world, where the scenario declares the domain (RFC 004 rule 8:
    /// the place among the declared domains).
    pub fn circuit_world(&self) -> Option<u32> {
        self.world_of("circuit")
    }

    /// The identity of a domain's world, where the scenario declares the domain.
    pub fn world_of(&self, domain: &str) -> Option<u32> {
        let n = self
            .scenario
            .as_ref()?
            .domains
            .iter()
            .position(|d| d == domain)?;
        Some(draft::WORLD_IDENTITY_BASE + n as u32)
    }

    /// The identities whose inspection the view shows now: the selected built-in, net or signal of
    /// a circuit, and the circuit's world (the status line's step and the world's inspector).
    fn inspected(&self) -> Vec<u32> {
        // A market's views read the venue's inspection (RFC 017 rule 2): its book, its sessions
        // and the bar in progress.
        if let Some(venue) = self.venue() {
            return self.market_inspected(venue);
        }
        let Some(world) = self.circuit_world() else {
            return Vec::new();
        };
        let mut ids = vec![world];
        let Some(s) = &self.scenario else {
            return ids;
        };
        match self.selection {
            Selection::Actor(id) if s.actors.iter().any(|a| a.id == id && a.module.is_none()) => {
                ids.push(id);
            }
            Selection::Connection(id)
                if s.connections.iter().any(|c| {
                    c.id == id && c.ty.as_deref().is_some_and(|t| t.starts_with("circuit/"))
                }) =>
            {
                ids.push(id);
            }
            _ => {}
        }
        ids
    }

    /// Ask again for what the domains say of the elements shown, unless an answer is on its way.
    fn refresh_inspections(&mut self) {
        for id in self.inspected() {
            if !self.inspect_asked.contains(&id) {
                self.inspect_asked.push_back(id);
                self.query(Query::Inspect { id });
            }
        }
    }

    /// The actors that are a guest device model (RFC 012 rule 19), by name: where a plant that
    /// stops converging has one, its model is a step to check (RFC 014 rule 9). The device the
    /// solver names is the owner of the unknown with the largest residual, which for a net is the
    /// lowest-identity device on it and not always the one that is wrong.
    pub fn device_models(&self) -> Vec<String> {
        let Some(s) = &self.scenario else {
            return Vec::new();
        };
        s.actors
            .iter()
            .filter(|a| {
                a.module.as_ref().is_some_and(|m| {
                    s.modules
                        .iter()
                        .any(|x| x.name == *m && x.contract.starts_with("florn:circuit/device@"))
                })
            })
            .map(|a| a.name.clone())
            .collect()
    }

    /// The field of an actor's value a learner can set, when the actor is a built-in the workspace
    /// lists as settable (RFC 012 rule 15).
    pub fn settable_field(&self, actor: u32) -> Option<&'static str> {
        let builtin = self
            .scenario
            .as_ref()?
            .actors
            .iter()
            .find(|a| a.id == actor)?
            .builtin
            .as_deref()?;
        self.workspace
            .settable
            .iter()
            .find(|s| s.builtin == builtin)
            .map(|s| s.field)
    }

    /// Set a built-in's value as an intervention of kind `source` (RFC 012 rule 15), addressed to
    /// the circuit's world with the actor and the value as a quantity (`150rad/s`); the Host applies
    /// it at the next instant boundary and records it as a run input. `false` when the actor has no
    /// value to set or the scenario has no circuit.
    pub fn set_source(&mut self, actor: u32, value: &str) -> bool {
        let (Some(field), Some(world)) = (self.settable_field(actor), self.circuit_world()) else {
            return false;
        };
        let value = value.trim();
        if value.is_empty() {
            return false;
        }
        self.intervene(
            world,
            "source",
            vec![
                ("actor".into(), FieldValue::Integer(i64::from(actor))),
                (field.into(), FieldValue::Text(value.to_string())),
            ],
            None,
        );
        true
    }

    /// The solver's step proposal in seconds, from the circuit world's inspection (RFC 014 rule
    /// 10: beside `limited by: solver`).
    pub fn solver_step_seconds(&self) -> Option<f64> {
        let world = self.circuit_world()?;
        let i = self.inspections.get(&world)?;
        i.fields.iter().find_map(|f| match &f.value {
            florn_control::message::InspectValue::Real { value, unit }
                if f.name == "proposal" && unit == "ticks" =>
            {
                Some(*value * self.plots.seconds_per_tick)
            }
            _ => None,
        })
    }

    /// Whether "take down" and "bring up" mean anything for the element: they are the network's
    /// (`node` and `link`), so for a connection of the network's and for an actor with a port on
    /// one, and never else, where the Host refuses them.
    pub fn offers_down(&self, selection: Selection) -> bool {
        let Some(s) = &self.scenario else {
            return false;
        };
        let mut links = s
            .connections
            .iter()
            .filter(|c| c.ty.as_deref().is_some_and(|t| t.starts_with("network/")));
        match selection {
            Selection::Actor(id) => links.any(|c| c.ports.iter().any(|(a, _)| *a == id)),
            Selection::Connection(id) => links.any(|c| c.id == id),
            _ => false,
        }
    }

    /// Keyboard: the next or previous actor in list order (the list is one Tab stop).
    pub fn select_step(&mut self, step: i32) {
        let n = self.topology.nodes.len() as i32;
        if n == 0 {
            return;
        }
        let cur = match self.selection {
            Selection::Actor(id) => self.topology.node_index(id).map_or(-1, |i| i as i32),
            _ => -1,
        };
        let next = (cur + step).rem_euclid(n) as usize;
        self.select(Selection::Actor(self.topology.nodes[next].id));
    }

    fn module_of(&self, actor: u32) -> Option<&ModuleSummary> {
        let s = self.scenario.as_ref()?;
        let a = s.actors.iter().find(|a| a.id == actor)?;
        let m = a.module.as_ref()?;
        s.modules.iter().find(|x| x.name == *m)
    }

    fn actor_inspector(&self, id: u32) -> Inspector {
        let Some(s) = &self.scenario else {
            return Inspector::None;
        };
        let Some(a) = s.actors.iter().find(|a| a.id == id) else {
            return Inspector::None;
        };
        let module = self.module_of(id).cloned();
        let node = self.topology.node(id);
        Inspector::Actor(Box::new(inspector::ActorInspector {
            summary: a.clone(),
            config: inspector::config_fields(a, module.as_ref()),
            module,
            alive: node.is_some_and(|n| !n.faulted),
            down: node.is_some_and(|n| n.down),
            faults: Vec::new(),
            reports: self.reports_of(id),
        }))
    }

    /// The actor's latest report of each channel its module lays out. A report with no layout
    /// (the venue's trades and bars) has neither a name nor fields to show, and is not listed.
    fn reports_of(&self, actor: u32) -> Vec<inspector::ReportView> {
        let Some(by_channel) = self.reports.get(&actor) else {
            return Vec::new();
        };
        let module = self.module_of(actor);
        by_channel
            .iter()
            .filter_map(|(channel, (at, payload))| {
                let layout = module?.channels.iter().find(|c| c.channel == *channel)?;
                Some(inspector::ReportView {
                    channel: *channel,
                    name: layout.name.clone(),
                    at: *at,
                    fields: inspector::decode_report(&layout.fields, payload),
                })
            })
            .collect()
    }

    fn connection_inspector(&self, id: u32) -> Inspector {
        let Some(s) = &self.scenario else {
            return Inspector::None;
        };
        let Some(c) = s.connections.iter().find(|c| c.id == id) else {
            return Inspector::None;
        };
        let index = self.topology.link_index(id);
        Inspector::Connection(inspector::ConnectionInspector {
            summary: c.clone(),
            up: self.topology.link(id).is_none_or(|l| l.up),
            attrs: inspector::attr_fields(c),
            in_flight: index.map_or(0, |i| self.topology.in_flight(i)),
        })
    }

    fn message_inspector(&mut self, entry: usize, pick: Option<usize>) -> Inspector {
        let Some(e) = self.timeline.entries.get(entry) else {
            return Inspector::None;
        };
        // An entry that is a message's arrival shows that message, from the sender's activation,
        // and lists what its own activation sent; never one in the other's place. A send this
        // history does not hold is said to be so (`send` `None`).
        let arrival = self.timeline.is_arrival(e);
        let which = pick.or((!arrival).then_some(0));
        let (send, origin, at) = match which {
            Some(i) => match e.sends.get(i) {
                Some(s) => (Some(s.clone()), e.target, e.at),
                None => return Inspector::None,
            },
            None => match &e.delivered {
                Some(d) => (Some(d.send.clone()), e.origin, d.at),
                None => (None, e.origin, e.at),
            },
        };
        let sends = e.sends.clone();
        let protocol = self
            .module_of(origin)
            .and_then(|m| {
                m.tables.iter().find_map(|(_, fields)| {
                    fields
                        .iter()
                        .find(|(k, _)| k == "protocol")
                        .map(|(_, v)| v.clone())
                })
            })
            // The venue and the flows are built-ins with no module, and an agent's `[market]` table
            // names no protocol: a market run's messages are the market's (OBS-006).
            .or_else(|| {
                self.market_world()
                    .map(|_| market::decode::PROTOCOL.to_string())
            });
        let m = inspector::MessageInspector {
            entry,
            which,
            send: send.clone(),
            arrival,
            sends,
            origin,
            at,
            protocol,
            payload: None,
            decoded: None,
            pending: send.is_some(),
        };
        if let Some(s) = send {
            self.payload_asked.push_back((entry, s.digest.clone()));
            self.query(Query::Payload { digest: s.digest });
        }
        Inspector::Message(m)
    }

    /// A field of the inspector committed: an actor's configuration before a run changes the
    /// draft; during a run nothing here changes the world (interventions do, by name).
    pub fn commit_field(&mut self, field: usize) -> bool {
        match &mut self.inspector {
            Inspector::Actor(a) => a.config.get_mut(field).is_some_and(Field::commit),
            Inspector::Connection(c) => c.attrs.get_mut(field).is_some_and(Field::commit),
            _ => false,
        }
    }

    // ---- what the Host says ----

    /// Every message the Host sends: a reply, a notification, a report, a progress.
    pub fn apply(&mut self, m: &Message) {
        match m {
            Message::Answer(a) => self.answer(a),
            Message::Notification(n) => self.notification(n),
            Message::Telemetry(t) => self.telemetry(t),
            Message::Progress(p) => self.progress(p),
            Message::Command(_)
            | Message::Query(_)
            | Message::Subscribe(_)
            | Message::Unsubscribe(_) => {}
        }
        self.follow_go_back();
    }

    /// What a move back to `tick` undoes (RFC 009 rule 8): the interventions applied after it, and
    /// those not yet applied, which are all later than it.
    fn undone_by_a_move_to(&self, tick: u64) -> Vec<InterventionView> {
        self.interventions
            .iter()
            .filter(|i| i.applied_at.is_none_or(|a| a.tick > tick))
            .cloned()
            .collect()
    }

    /// The question before a move back names what the move undoes now, not when it was asked.
    fn follow_go_back(&mut self) {
        if let Some(tick) = self.go_back.as_ref().map(|g| g.tick) {
            let undone = self.undone_by_a_move_to(tick);
            if let Some(g) = &mut self.go_back {
                g.undone = undone;
            }
        }
    }

    fn answer(&mut self, a: &Answer) {
        match a {
            Answer::Scenario(s) => {
                // The scenario already held changes nothing that is on the page: the Host answers
                // with it after a load it refused. Where no run is live a load may have been
                // taken, and the draft is the file's again.
                if s.is_some() && *s == self.scenario {
                    if !self.loading_draft
                        && !matches!(self.run.state, RunState::Running | RunState::Paused)
                        && let Some(s) = s
                    {
                        self.draft = Draft::from_scenario(s);
                    }
                    self.loading_draft = false;
                    return;
                }
                self.scenario = s.clone();
                match s {
                    Some(s) => {
                        self.topology = Topology::from_scenario(s);
                        self.timeline = Timeline {
                            class_names: s.classes.clone(),
                            ..Timeline::default()
                        };
                        self.timeline.push_changes(&s.changes, |id| {
                            s.connections.iter().any(|c| c.id == id)
                        });
                        self.workspace = Workspace::of(&s.domains);
                        // A market run's timeline shows what happened to the market first (RFC 017
                        // rule 6); the orders and the venue's reports are a filter away.
                        if s.domains.iter().any(|d| d == "market") {
                            self.timeline.filter = market::filter::default_filter();
                        }
                        // The Host also answers `None` or the scenario it still holds while it loads:
                        // only another scenario ends the opening.
                        if self
                            .opening
                            .as_deref()
                            .is_some_and(|before| before != s.sha256)
                        {
                            self.opening = None;
                            self.opened_pace = Some(self.workspace.pace);
                        }
                        self.series = SeriesSet::of(s, &self.workspace.drawn);
                        // The panel keeps its size; what it showed goes.
                        let size = self.plots.viewport.size;
                        self.plots.reset(&s.tick);
                        self.plots.viewport.size = size;
                        if !self.loading_draft {
                            self.draft = Draft::from_scenario(s);
                        }
                    }
                    None => {
                        self.topology = Topology::default();
                        self.timeline = Timeline::default();
                        self.workspace = Workspace::default();
                        self.series = SeriesSet::default();
                        self.plots = Plots::default();
                    }
                }
                self.loading_draft = false;
                self.forget_run();
                self.refollow();
                self.select(self.selection);
            }
            Answer::RunState(r) => self.run_state(r),
            Answer::Actor(info) => {
                if let (Some(info), Inspector::Actor(a)) = (info, &mut self.inspector)
                    && a.summary.id == info.summary.id
                {
                    a.alive = info.alive;
                    a.faults = info.faults.clone();
                    // The declared values changed only if the scenario did; the fields keep
                    // what a person typed (rule 39).
                    for (k, v) in &info.summary.config {
                        if let Some(f) = a.config.iter_mut().find(|f| f.name == *k) {
                            f.refresh(v);
                        }
                    }
                    let _: &ActorInfo = info;
                }
            }
            Answer::TraceWindow(entries) => {
                if self.fill_from_window(entries) {
                    // The run may have gone on while the fill's window was on its way, when the
                    // timeline could not ask for its own: it asks now, or nobody would, once
                    // the run has stopped.
                    self.fetch_trace();
                    return;
                }
                self.timeline.push_trace(self.trace_seen, entries);
                self.trace_seen += entries.len() as u64;
                self.window_pending = false;
                // A window the Host has nothing for is not asked again at once: the next
                // progress asks.
                if !entries.is_empty() {
                    self.fetch_trace();
                    self.step_fill();
                }
            }
            Answer::Capacity(c) => self.capacity = Some(c.clone()),
            Answer::Support(s) => self.support = Some(s.clone()),
            Answer::Payload(bytes) => {
                let asked = self.payload_asked.pop_front();
                if let (Some(asked), Inspector::Message(m)) = (asked, &mut self.inspector)
                    && m.is(&asked)
                {
                    m.payload = bytes.clone();
                    match (&m.protocol, bytes) {
                        (Some(p), Some(b)) => {
                            let q = Query::Decode {
                                protocol: p.clone(),
                                payload: b.clone(),
                            };
                            if self.engine_trap.is_none() {
                                self.decode_asked.push_back(asked);
                                self.outbox.push(Message::Query(q));
                            }
                        }
                        _ => m.pending = false,
                    }
                }
            }
            Answer::Decoded(fields) => {
                let asked = self.decode_asked.pop_front();
                let instrument = self.market_instrument();
                if let (Some(asked), Inspector::Message(m)) = (asked, &mut self.inspector)
                    && m.is(&asked)
                {
                    m.decoded = match (&m.protocol, fields, instrument) {
                        (Some(p), Some(f), Some(i)) if p == market::decode::PROTOCOL => {
                            Some(market::decode::priced(f, &i))
                        }
                        _ => fields.clone(),
                    };
                    m.pending = false;
                }
            }
            Answer::Admitted {
                module,
                admitted_sha256,
            } => {
                self.admitted_hashes
                    .insert(module.source_sha256.clone(), admitted_sha256.clone());
                self.admitted
                    .retain(|m| m.source_sha256 != module.source_sha256);
                self.admitted.push(module.clone());
                self.draft.add_module(draft::DraftModule {
                    name: module.name.clone(),
                    sha256: module.source_sha256.clone(),
                    contract: module.contract.clone(),
                    summary: Some(module.clone()),
                });
            }
            Answer::Preview(p) => {
                // What is shown is what a confirmation writes: a record whose trace is left out
                // is asked for without it.
                if p.trace_left_out.is_some()
                    && let Some(ExportKind::RunRecord { payloads, .. }) = self.pending_export
                {
                    self.pending_export = Some(ExportKind::RunRecord {
                        trace: false,
                        payloads,
                    });
                }
                self.preview = Some(p.clone());
            }
            Answer::Exported {
                kind,
                name,
                bytes,
                trace_left_out,
            } => {
                // The parent's record of a branch is known by its name, not by what was asked
                // last: the person may ask for an export while it is on its way.
                let keep_only = self.parent_record.as_ref() == Some(name);
                if keep_only {
                    self.parent_record = None;
                    self.parent_left_out = *trace_left_out;
                } else {
                    self.preview = None;
                    self.pending_export = None;
                }
                self.exported = Some(Exported {
                    kind: *kind,
                    name: name.clone(),
                    bytes: bytes.clone(),
                    keep_only,
                });
            }
            Answer::Done => {}
            Answer::Intervened {
                reference,
                accepted,
            } => self.intervened(*reference, *accepted),
            // An inspector of a plant is drawn by the circuit workspace (RFC 014, PR-53).
            Answer::Inspection(i) => {
                let asked = self.inspect_asked.pop_front();
                match (i, asked) {
                    (Some(i), _) => {
                        self.inspections.insert(i.id, i.clone());
                    }
                    // Nothing to say of it: what was kept of it goes.
                    (None, Some(id)) => {
                        self.inspections.remove(&id);
                    }
                    (None, None) => {}
                }
            }
            Answer::Checkpoints(list) => self.checkpoints = list.clone(),
        }
    }

    fn run_state(&mut self, r: &RunStateInfo) {
        let same_id = r.run_id == self.run.run_id;
        // A branch (RFC 009 rule 10): this run gone on under another identity, its lists kept
        // and the parent named. A move backward (rule 7): the same run with fewer records.
        // Else another identity or counts started again is a new run (a replay keeps the
        // recorded run's identity).
        let parent = self.run.parent.clone();
        if r.run_id.is_some() && !same_id && self.branching.is_some() {
            self.branching = None;
            self.cut_before(r.records, r.now.map_or(0, |a| a.tick));
        } else if r.run_id.is_some() && same_id && self.rewound_to.is_some() {
            self.rewind(r.records, r.now.unwrap_or_default());
        } else if r.run_id.is_none() && self.run.run_id.is_some() {
            // The Host holds the run no more (its scenario was loaded again).
            self.forget_run();
        } else if r.run_id.is_some()
            && (!same_id || r.records < self.run.records || r.handled < self.run.handled)
        {
            self.forget_run();
            // What went before a checkpoint is not the Host's to give.
            if std::mem::take(&mut self.from_checkpoint) {
                self.trace_seen = r.records;
                let now = r.now.map_or(0, |a| a.tick);
                self.cut_before(r.records, now);
                self.unread_before = now.saturating_add(1);
                for s in self.series.list_mut() {
                    s.unread_before(self.unread_before);
                }
            }
        }
        let ends = r.state == RunState::Ended
            && (self.run.state != RunState::Ended || self.run.answer_pending);
        self.run = RunView {
            state: r.state,
            now: r.now,
            handled: r.handled,
            records: r.records,
            chain: r.chain.clone(),
            seed: r.seed,
            pacing: r.pacing,
            ended: r.ended.clone(),
            reproducible: r.reproducible,
            run_id: r.run_id.clone(),
            answer_pending: false,
            parent: if self.run.run_id.is_none() || r.run_id == self.run.run_id {
                parent
            } else {
                self.run.parent.clone()
            },
        };
        self.records_available = r.records;
        self.stream_position(r.display, r.now.map_or(0, |a| a.tick));
        if ends {
            self.fit_plots_at_end();
        }
        self.refollow();
        self.fetch_trace();
        self.step_fill();
        self.refresh_inspections();
    }

    /// What the views hold from notifications is set aside when the run moves back: the Host says
    /// again what it passes on the way forward, and each thing is listed once. Records come
    /// again from the trace and scheduled changes are the scenario's, so both stay.
    fn set_aside(&mut self) {
        let aside = self.aside.get_or_insert_with(Aside::default);
        aside.events.append(&mut self.events);
        let (notes, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.timeline.entries)
            .into_iter()
            .partition(|e| e.record.is_none() && e.kind != timeline::Kind::Change);
        aside.entries.extend(notes);
        self.timeline.entries = rest;
    }

    /// The run moved backward (RFC 009 rule 7), and stands at `now`: what the trace held after
    /// it is gone from the views; the world is shown as it stood there.
    fn rewind(&mut self, records: u64, now: At) {
        self.rewound_to = None;
        let reached = |at: At| (at.tick, at.microstep) <= (now.tick, now.microstep);
        self.timeline.retain_records(records);
        if let Some(aside) = self.aside.take() {
            self.events = merged(aside.events, std::mem::take(&mut self.events), |e| {
                reached(e.0)
            });
            let (heard, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.timeline.entries)
                .into_iter()
                .partition(|e| e.record.is_none() && e.kind != timeline::Kind::Change);
            self.timeline.entries = rest;
            self.timeline
                .entries
                .extend(merged(aside.entries, heard, |e| reached(e.at)));
        }
        self.timeline.selected = None;
        self.topology.reset_run();
        self.plots.cursor = None;
        let events = self.events.clone();
        for (_, target, event, detail) in &events {
            match event.as_str() {
                "link-changed" => self.topology.link_changed(*target, detail),
                "node-changed" => self.topology.node_changed(*target, detail),
                _ => {}
            }
        }
        let faulted: Vec<u32> = self
            .timeline
            .entries
            .iter()
            .filter(|e| e.kind == timeline::Kind::Fault)
            .map(|e| e.target)
            .collect();
        for a in faulted {
            self.topology.faulted(a);
        }
        self.reports.clear();
        // What the timeline had not read yet of what stands, it still has to read.
        self.trace_seen = self.trace_seen.min(records);
        self.records_available = records;
        self.unheld.retain_mut(|r| {
            r.1 = r.1.min(now.tick);
            r.0 < now.tick
        });
        self.reset_gap(Some(now.tick));
        self.refresh_selected();
        self.query(Query::Checkpoints);
    }

    /// The Host's answer to the request `reference`: a taken one waits for its instant, and a
    /// refused one leaves every list, its refusal being among the notices already.
    fn intervened(&mut self, reference: u64, accepted: bool) {
        for list in [&mut self.interventions, &mut self.kept, &mut self.undone] {
            if accepted {
                for i in list.iter_mut().filter(|i| i.reference == reference) {
                    i.accepted = true;
                }
            } else {
                list.retain(|i| i.reference != reference);
            }
        }
    }

    /// A new run: what the previous one told is forgotten; the scenario and the draft stay.
    fn forget_run(&mut self) {
        self.topology.reset_run();
        self.timeline.clear_run();
        self.series.clear_run();
        self.plots.new_run();
        if !self.interventions.is_empty() {
            self.kept = std::mem::take(&mut self.interventions);
        }
        self.reports.clear();
        self.events.clear();
        self.aside = None;
        self.stream.forget();
        self.trace_seen = 0;
        self.trace_start = 0;
        self.unread_before = 0;
        self.unreadable_to = None;
        self.unheld.clear();
        self.parent_left_out = None;
        self.records_available = 0;
        self.reset_gap(None);
        self.status.dropped = 0;
        self.status.replay = None;
        self.status.limited_by = None;
        self.inspections.clear();
        self.non_convergence = None;
        self.undone.clear();
        self.go_back = None;
        self.run.parent = None;
        self.checkpoints.clear();
    }

    fn fetch_trace(&mut self) {
        if self.window_pending {
            return;
        }
        // What is before the run's first record is not there to read.
        self.trace_seen = self.trace_seen.max(self.trace_start);
        if self.records_available <= self.trace_seen {
            return;
        }
        let count = (self.records_available - self.trace_seen).min(u64::from(Query::MAX_WINDOW));
        self.window_pending = true;
        self.window_asked = count;
        self.query(Query::TraceWindow {
            from: self.trace_seen,
            count: count as u32,
        });
    }

    /// "Fit": the plots' window is the whole of what the run has produced, following it again.
    pub fn fit_plots(&mut self) {
        self.fit_to(self.run.now.map_or(0, |a| a.tick));
    }

    /// The window of the whole run up to `last`: a market's from tick 0, the spans before its
    /// first trade among them (RFC 017 rule 1); the waveforms' from their first sample.
    pub(crate) fn fit_to(&mut self, last: u64) {
        let first = if self.bar_span().is_some() {
            0
        } else {
            self.series
                .list()
                .iter()
                .filter(|x| self.plots.shown(x))
                .filter_map(|x| x.oldest())
                .min()
                .unwrap_or(0)
        };
        self.plots.viewport.fit(first, last);
    }

    /// A run that ends while the plots follow it shows the whole run, not the last window of it
    /// (RFC 014 rule 7: the window follows the run until a person releases it).
    fn fit_plots_at_end(&mut self) {
        if self.plots.viewport.follow {
            self.fit_plots();
        }
    }

    fn progress(&mut self, p: &Progress) {
        if p.records < self.run.records || p.handled < self.run.handled {
            if self.rewound_to.is_some() {
                self.rewind(p.records, p.now);
            } else {
                self.forget_run();
            }
        }
        // The run ended under pacing: its digest and end are in the state answer, and until it
        // comes they are not known (never the previous answer's).
        if p.state == RunState::Ended && self.run.state != RunState::Ended {
            self.query(Query::RunState);
            self.run.ended = None;
            self.await_run_state();
        } else if p.state != RunState::Ended {
            self.run.answer_pending = false;
        }
        let ends = p.state == RunState::Ended && self.run.state != RunState::Ended;
        // A paced advance reached its tick: the run state says what the stream had written.
        if p.state == RunState::Paused && self.run.state == RunState::Running {
            self.query(Query::RunState);
        }
        self.run.state = p.state;
        self.run.now = Some(p.now);
        self.run.handled = p.handled;
        self.run.records = p.records;
        self.records_available = p.records;
        if ends {
            self.fit_plots_at_end();
        }
        self.refollow();
        self.fetch_trace();
        self.step_fill();
        self.refresh_inspections();
    }

    /// The run is known to have ended and its state answer is on the way: what only the answer
    /// carries is pending.
    fn await_run_state(&mut self) {
        self.run.chain = None;
        self.run.answer_pending = true;
    }

    fn telemetry(&mut self, t: &TelemetryRecord) {
        self.reports
            .entry(t.actor)
            .or_default()
            .insert(t.channel, (t.at, t.payload.clone()));
        // The channels the view reads are the timeline's too (NET-009).
        if let Some(c) = self
            .module_of(t.actor)
            .and_then(|m| m.channels.iter().find(|c| c.channel == t.channel))
            && self.workspace.reads.contains(&c.name.as_str())
        {
            let fields = inspector::decode_report(&c.fields, &t.payload);
            let name = c.name.clone();
            self.timeline.push_report(t.at, t.actor, &name, &fields);
        }
        if let Selection::Actor(id) = self.selection
            && id == t.actor
        {
            let reports = self.reports_of(id);
            if let Inspector::Actor(a) = &mut self.inspector {
                a.reports = reports;
            }
        }
    }

    fn notification(&mut self, n: &Notification) {
        let get = |name: &str| n.params.iter().find(|(k, _)| k == name).map(|(_, v)| v);
        match n.code.as_str() {
            // The view's own question for a window of the trace, refused: not a person's to hear.
            "control.not-now" | "control.invalid" if matches!(get("command"), Some(Value::Name(c)) if c == "trace-window") =>
            {
                let out_of_range =
                    matches!(get("reason"), Some(Value::Enum(r)) if r == "out-of-range");
                if n.code == "control.not-now" || out_of_range {
                    self.window_refused(out_of_range);
                    return;
                }
            }
            "telemetry.transport" => {
                if let Some(Value::Enum(t)) = get("transport") {
                    self.status.transport = Some(t.clone());
                }
                return;
            }
            "export.too-large" => {
                if let (
                    Some(Value::Bytes(size)),
                    Some(Value::Bytes(max)),
                    Some(Value::Bytes(lean)),
                ) = (get("size"), get("maximum"), get("without-trace"))
                {
                    self.preview = None;
                    self.export_offer = (lean <= max).then_some(ExportOffer {
                        size: *size,
                        maximum: *max,
                        without_trace: *lean,
                    });
                }
            }
            "telemetry.dropped" => {
                if let Some(Value::Count(c)) = get("records") {
                    // For the run's log and the count: a loss is known by the stream's numbers.
                    self.status.dropped += c;
                }
                return;
            }
            "host.limited-by" => {
                if let Some(Value::Enum(w)) = get("what") {
                    self.status.limited_by = Some(w.clone());
                }
                return;
            }
            "circuit.non-convergence" => {
                if let (Some(Value::Name(actor)), Some(Value::Tick(tick)), Some(Value::Count(n))) =
                    (get("actor"), get("tick"), get("iterations"))
                {
                    self.non_convergence = Some(NonConvergence {
                        actor: actor.clone(),
                        tick: *tick,
                        iterations: *n,
                    });
                }
            }
            "host.swapping" => {
                if let (Some(Value::Count(r)), Some(Value::Count(a))) =
                    (get("resident"), get("actors"))
                {
                    self.status.swapping = Some((*r, *a));
                }
            }
            "checkpoint.taken" | "checkpoint.budget" => {
                self.query(Query::Checkpoints);
            }
            "run.rewound" => {
                // The interventions after the instant are undone (rule 8): listed to re-apply
                // or discard; the state that follows truncates the views.
                if let Some(Value::Tick(to)) = get("to") {
                    let to = *to;
                    self.rewound_to = Some(to);
                    // A request taken and not yet applied is dropped by the Host with the rest, so
                    // it must not wait for an instant here; one not yet answered was asked after
                    // the move and stays.
                    let (kept, undone): (Vec<_>, Vec<_>) = std::mem::take(&mut self.interventions)
                        .into_iter()
                        .partition(|i| i.applied_at.map_or(!i.accepted, |a| a.tick <= to));
                    self.interventions = kept;
                    self.undone.extend(undone);
                    for i in &mut self.interventions {
                        i.awaits_again = i.applied_at.is_some();
                    }
                    self.set_aside();
                    // The Host replays from the nearest kept checkpoint at or before the instant
                    // and its display is written from there on (RFC 009 rule 7): no listed
                    // checkpoint is the instant itself, the safe side (a sample before it is
                    // taken as not rewritten).
                    let replay_from = self
                        .checkpoints
                        .iter()
                        .map(|c| c.instant.tick)
                        .filter(|t| *t <= to)
                        .max()
                        .unwrap_or(to);
                    self.rewound_lost = self.series.truncate_from(to, replay_from);
                }
            }
            "run.branched" => {
                if let (Some(Value::Tick(at)), Some(Value::Text(parent))) =
                    (get("instant"), get("parent"))
                {
                    self.branching = Some(parent.clone());
                    self.run.parent = Some((*at, parent.clone()));
                    // The parent's record is kept in origin storage (rule 11), not written out.
                    self.parent_left_out = None;
                    self.parent_record =
                        Some(format!("{parent}.{}", FileKind::RunRecord.extension()));
                    self.command(Command::Export {
                        kind: ExportKind::ParentRecord,
                        confirmed: true,
                    });
                }
            }
            "domain.event" => {
                let target = match get("target") {
                    Some(Value::Identity(i)) => *i,
                    _ => 0,
                };
                let event = match get("event") {
                    Some(Value::Name(e)) => e.clone(),
                    _ => String::new(),
                };
                let detail = match get("detail") {
                    Some(Value::Text(t)) => t.clone(),
                    _ => String::new(),
                };
                match event.as_str() {
                    "link-changed" => self.topology.link_changed(target, &detail),
                    "node-changed" => self.topology.node_changed(target, &detail),
                    _ => {}
                }
                self.events
                    .push((n.at.unwrap_or_default(), target, event, detail));
                self.timeline.push_notification(n);
                self.refresh_selected();
                return;
            }
            "intervention.applied" => {
                if let Some(Value::Instant(at)) = get("at") {
                    // The Host applies them in the order of their instants, not of the requests.
                    let kind = match get("kind") {
                        Some(Value::Name(k)) => Some(k.as_str()),
                        _ => None,
                    };
                    // Said again on the way forward after a move back: listed once.
                    if let Some(i) = self.interventions.iter_mut().find(|i| {
                        i.awaits_again
                            && i.applied_at == Some(*at)
                            && kind.is_none_or(|k| k == i.kind)
                    }) {
                        i.awaits_again = false;
                        return;
                    }
                    match self.interventions.iter_mut().find(|i| {
                        i.accepted
                            && i.applied_at.is_none()
                            && kind.is_none_or(|k| k == i.kind)
                            && i.may_have_landed(*at)
                    }) {
                        Some(i) => i.applied_at = Some(*at),
                        // Applied without a request of this view: a replay's (§3.10), or
                        // another front end's.
                        None => self.interventions.push(InterventionView {
                            target: n.scope.connection.or(n.scope.actor).unwrap_or(0),
                            kind: match get("kind") {
                                Some(Value::Name(k)) => k.clone(),
                                _ => String::new(),
                            },
                            content: Vec::new(),
                            fields: Vec::new(),
                            requested_at: None,
                            applied_at: Some(*at),
                            reference: 0,
                            accepted: true,
                            awaits_again: false,
                        }),
                    }
                }
                return;
            }
            "actor.faulted" => {
                if let Some(a) = n.scope.actor {
                    self.topology.faulted(a);
                    self.refresh_selected();
                }
            }
            "replay.matched"
            | "replay.within-tolerance"
            | "replay.exempt-only"
            | "replay.diverged"
            | "replay.value-differs"
            | "replay.record-differs"
            | "replay.needs-payloads" => {
                self.status.replay = Some(n.code.clone());
            }
            "run.ended" => {
                if let Some(Value::Enum(r)) = get("reason") {
                    self.run.ended = Some(r.clone());
                }
                if self.run.state != RunState::Ended {
                    self.query(Query::RunState);
                    self.await_run_state();
                }
                self.run.state = RunState::Ended;
            }
            _ => {}
        }
        if self.loading_draft && (n.scope.field.is_some() || n.scope.command.is_some()) {
            // The draft's refusals stay with the draft (and the loading ends with the answer).
            let mut errors = self.draft.errors.clone();
            errors.push(n.clone());
            self.draft.apply_errors(&errors);
        }
        self.timeline.push_notification(n);
        if matches!(
            n.severity,
            florn_control::Severity::Error | florn_control::Severity::Warning
        ) {
            self.notices.push(Notice {
                notification: n.clone(),
            });
        }
    }

    /// The selected element's state changed: refresh the inspector's facts, not its fields.
    fn refresh_selected(&mut self) {
        match (self.selection, &mut self.inspector) {
            (Selection::Actor(id), Inspector::Actor(a)) => {
                if let Some(n) = self.topology.node(id) {
                    a.alive = !n.faulted;
                    a.down = n.down;
                }
            }
            (Selection::Connection(id), Inspector::Connection(c)) => {
                c.up = self.topology.link(id).is_none_or(|l| l.up);
                c.in_flight = self
                    .topology
                    .link_index(id)
                    .map_or(0, |i| self.topology.in_flight(i));
            }
            (Selection::World, Inspector::World(w)) => w.events = self.events.clone(),
            _ => {}
        }
    }
}
