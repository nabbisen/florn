//! The run loop (RFC 001 §2.1; RFC 005 rule 15) and the end of a run, a replay and the comparison with
//! the record (RFC 001 rules 49 and 50; RFC 005 rule 26), the `run.toml` of a run (RFC 005 rule 29).

use std::collections::BTreeMap;

use florn_admission::{ADMISSION_VERSION, Admission};
use florn_control::{Code, Ends, Notification, Scope, Severity, Value};
use florn_engine::Engine;
use florn_kernel::trace::Comparison;
use florn_kernel::{Advance, Identity, Instant};
use florn_model::Manifest;
use florn_platform::Platform;

use crate::compare::Reading;
use crate::domain::Domains;
use crate::identity::{EndReason, RunToml};

use super::condition::MachineCondition;
use super::{HostError, Options, Run, at, cost_table};

impl<E: Engine> Run<E> {
    /// Advance by one unit (RFC 001 §2.1; RFC 005 rule 15). Returns the events handled. Pacing is
    /// the caller's: this computes, it never waits.
    pub fn advance(&mut self, unit: Advance) -> u64 {
        self.advance_timed(unit, &mut || 0).0
    }

    /// [`advance`](Self::advance), measuring what a domain's `advance` events cost (RFC 014 rule 10:
    /// the solver's share of a slice): `clock` is the platform's monotonic microseconds, read twice
    /// around each event of a class a domain calls `advance`, and only then. Returns the events
    /// handled and the microseconds those events took. The clock is a measurement of the Host's
    /// own and never an input of the run.
    pub fn advance_timed(&mut self, unit: Advance, clock: &mut dyn FnMut() -> u64) -> (u64, u64) {
        if self.ended.is_some() {
            return (0, 0);
        }
        let advance_classes: Vec<u8> = self
            .world
            .domains()
            .iter()
            .flat_map(|d| d.classes())
            .filter(|(_, name)| *name == "advance")
            .map(|(class, _)| class)
            .collect();
        let mut advance_us = 0u64;
        let start = self.kernel.now();
        let mut handled = 0u64;
        loop {
            if self.ended.is_some() {
                break;
            }
            self.checkpoint_if_due();
            let ev = self
                .kernel
                .next_event_if(|i| unit.includes(start, i, handled));
            let Some(ev) = ev else {
                if let Some(f) = self.kernel.run_fault().cloned() {
                    let (what, limit, origins, instant) = match f {
                        florn_kernel::RunFault::MicrostepLimit {
                            tick,
                            limit,
                            origins,
                        } => (
                            "microsteps-per-tick",
                            limit as u64,
                            origins,
                            Instant::new(tick, limit),
                        ),
                        florn_kernel::RunFault::EventsPerInstantLimit {
                            instant,
                            limit,
                            origins,
                        } => ("events-per-instant", limit, origins, instant),
                    };
                    let n = limit_exceeded(what, limit, &origins, instant);
                    self.notify(n);
                    self.end(EndReason::HostFault);
                } else if !self.kernel.has_next() {
                    self.end(EndReason::EndReached);
                }
                break;
            };
            handled += 1;
            if advance_classes.contains(&ev.key.class)
                && matches!(ev.kind, florn_kernel::EventKind::Domain { .. })
            {
                let t0 = clock();
                self.handle(ev);
                advance_us = advance_us.saturating_add(clock().saturating_sub(t0));
            } else {
                self.handle(ev);
            }
            self.poll_end_requests();
        }
        let now = self.kernel.now().tick;
        let end = self.scenario.time.end;
        self.reached = match (self.ended, unit) {
            (Some(EndReason::EndReached), _) => end,
            (Some(_), _) => now,
            (None, Advance::ToTick(t)) => t.min(end).max(now),
            (None, Advance::OneTick) => now.saturating_add(1).min(end),
            (None, _) => now,
        }
        .max(self.reached);
        (handled, advance_us)
    }

    /// Run to the end (`end` reached, the queue empty, or a fault that stops the run).
    pub fn run_to_end(&mut self) -> EndReason {
        while self.ended.is_none() {
            self.advance(Advance::ToTick(u64::MAX));
        }
        self.ended.expect("ended")
    }

    /// Read the domains' end requests, in the scenario's order (RFC 012 finding F-7): what a
    /// `deliver` found while a commit was made, which no action carried. The first ends the run.
    pub(super) fn poll_end_requests(&mut self) {
        // A limit of a domain's own (RFC 012 rule 9): `run.limit-exceeded`, then `host-fault`.
        let mut limit = None;
        let mut asked = None;
        // What the domains found and could not say from a delivery or a built-in (RFC 015 finding
        // C-5 (b)): written first, in the scenario's order, so that the notice of a defect is in the
        // log before the end it asks for.
        let now = self.kernel.now();
        let notices: Vec<Notification> = self
            .world
            .domains_mut()
            .iter_mut()
            .flat_map(|d| d.take_notices())
            .collect();
        for n in notices {
            self.notify(n.at(at(now)));
        }
        for d in self.world.domains_mut() {
            if let Some(l) = d.limit_reached() {
                limit.get_or_insert(l);
            }
            if let Some(r) = d.end_requested() {
                asked.get_or_insert(r);
            }
        }
        if self.ended.is_some() {
            return;
        }
        if let Some(l) = limit {
            let instant = self.kernel.now();
            self.notify(limit_exceeded(l.what, l.limit, &l.origins, instant));
            self.end(EndReason::HostFault);
        } else if let Some(r) = asked {
            self.end(r.reason());
        }
    }

    /// A re-execution that could not give the present back (RFC 009 rule 9; RFC 001 rule 65).
    /// A domain accepts what it exported, so this is a defect: the run does not go on from the
    /// window's end as if that were the present. It ends with `host-fault` and says why.
    pub(super) fn present_not_restored(&mut self, error: &HostError) {
        self.reproducible = false;
        let n = Notification::new(
            "host.not-reproducible",
            Severity::Error,
            Scope::run(),
            Ends::Run,
        )
        .with(
            "reason",
            Value::Enum(MachineCondition::HostDefect.as_str().into()),
        )
        .with(
            "text",
            Value::Text(format!(
                "trace window: the present could not be restored: {error}"
            )),
        )
        .at(at(self.kernel.now()));
        self.present_lost = Some(Box::new(n.clone()));
        self.notify(n);
        self.end(EndReason::HostFault);
    }

    pub(super) fn end(&mut self, reason: EndReason) {
        if self.ended.is_some() {
            return;
        }
        self.ended = Some(reason);
        self.inputs.interventions = self.kernel.applied_interventions().to_vec();
        let n = Notification::new("run.ended", Severity::Info, Scope::run(), Ends::Run)
            .with("reason", Value::Enum(reason.as_str().into()))
            .at(at(self.kernel.now()));
        self.notify(n);
        // A checkpoint asked for within an instant waits for the next boundary (RFC 009 rule 2);
        // a run that stops before it reaches one refuses it now. A re-execution leaves it be.
        if !self.detail
            && self.checkpoint_requested
            && let Some((instant, reason)) = self.stopped()
        {
            self.checkpoint_requested = false;
            let n = run_stopped(instant, reason).at(at(self.kernel.now()));
            self.notify(n);
        }
        if let Some(replayed) = self.replayed() {
            for n in replayed.notifications() {
                self.notify(n);
            }
        }
    }

    /// End the run on the user's word.
    pub fn end_run(&mut self) {
        self.end(EndReason::User);
    }

    /// A replay (RFC 001 rules 49 and 50; RFC 005 rule 26): a new run from the record's inputs,
    /// the recorded interventions applied at their instants, compared at the end with the stored
    /// chain. The scenario and modules must be the record's (`checkpoint.mismatch` otherwise).
    // The Host's parts and the run's inputs, each named: a struct would only move the list.
    #[allow(clippy::too_many_arguments)]
    pub fn replay(
        engine: E,
        admission: Admission,
        platform: &mut dyn Platform,
        domains: &Domains,
        scenario: Manifest,
        modules: &BTreeMap<String, Vec<u8>>,
        record: &RunToml,
        mut options: Options,
    ) -> Result<Self, HostError> {
        options.chain_interval = record.chain_interval;
        let seed = record.inputs.root_seed;
        let wanted = record.inputs.cost_model_version;
        let known = cost_table(wanted).is_some();
        if known {
            options.cost_model = wanted;
        }
        let mut run = Self::prepare(
            engine, admission, platform, domains, scenario, modules, seed, options,
        )
        .map_err(|parts| parts.0)?;
        if !known {
            return Err(run.mismatch("cost-model", wanted.to_string(), "none".to_string()));
        }
        let hex = florn_model::canonical::hex;
        let i = &record.inputs;
        if i.scenario_sha256 != run.inputs.scenario_sha256 {
            return Err(run.mismatch(
                "scenario-hash",
                hex(&i.scenario_sha256),
                hex(&run.inputs.scenario_sha256),
            ));
        }
        for m in &i.modules {
            let found = run.inputs.modules.iter().find(|x| x.name == m.name);
            match found {
                Some(x) if x.source_sha256 == m.source_sha256 => {}
                Some(x) => {
                    return Err(run.mismatch(
                        "module-hash",
                        hex(&m.source_sha256),
                        hex(&x.source_sha256),
                    ));
                }
                None => {
                    return Err(run.mismatch("module-hash", hex(&m.source_sha256), String::new()));
                }
            }
        }
        if i.admission_version != ADMISSION_VERSION {
            return Err(run.mismatch(
                "admission-version",
                i.admission_version.to_string(),
                ADMISSION_VERSION.to_string(),
            ));
        }
        if i.cost_model_version != run.inputs.cost_model_version {
            return Err(run.mismatch(
                "cost-model",
                i.cost_model_version.to_string(),
                run.inputs.cost_model_version.to_string(),
            ));
        }
        run.kernel.set_replay(i.interventions.clone());
        // The record's points are stored by this run too, so that a record exported before
        // its run ended compares at every point it holds (RFC 001 rule 50).
        run.kernel
            .trace
            .watch(record.chain.iter().map(|(n, _)| *n).collect());
        run.replay_against = Some(super::replayed::Reference {
            chain: record.chain.clone(),
            environment: record.environment.clone(),
            ended: record.ended.is_some(),
            trace: None,
            payloads: BTreeMap::new(),
        });
        // A continuous domain compares its trace within a tolerance across Hosts (RFC 013 rule 20),
        // which needs this run's records and payloads as well as the record's (`florn replay`
        // keeps them for such a scenario whatever was asked).
        if run.reading().tolerance().is_some() {
            run.options.keep_payloads = true;
            run.kernel.trace.start_recording();
        }
        // A branch's provenance travels with its replay (RFC 009 rule 12: compared by nothing).
        run.parent = record.parent.clone();
        run.instantiate_all()?;
        run.say_swapping(platform)?;
        run.keep_start();
        run.init_and_start()?;
        Ok(run)
    }

    /// The comparison of a replay with its record, once the run has ended: at every point the
    /// record holds (RFC 001 rule 50; a record exported before its run ended, or a branch's
    /// parent, holds fewer than the scenario's end), as `replay.matched` says it.
    pub fn comparison(&self) -> Option<Comparison> {
        let reference = self.replay_against.as_ref()?;
        self.ended?;
        Some(florn_kernel::trace::compare_reference(
            &self.kernel.trace.stored(),
            &reference.chain,
        ))
    }

    /// `run.toml` of the run record (RFC 005 rule 29).
    pub fn run_toml(&self) -> RunToml {
        let mut inputs = self.inputs.clone();
        inputs.interventions = self.kernel.applied_interventions().to_vec();
        RunToml {
            environment: self.environment.clone(),
            inputs,
            parent: self.parent.clone(),
            chain: self.kernel.trace.stored(),
            chain_interval: self.kernel.trace.interval(),
            records: self.kernel.trace.records(),
            ended: self.ended,
            reproducible: self.reproducible,
            run_id: self.run_id.clone(),
            created_ms: self.created_ms,
        }
    }
}

/// The notification of a limit the run met (RFC 007: `run.limit-exceeded`).
fn limit_exceeded(what: &str, limit: u64, origins: &[Identity], instant: Instant) -> Notification {
    Notification::new(
        "run.limit-exceeded",
        Severity::Error,
        Scope::run(),
        Ends::Run,
    )
    .with("what", Value::Enum(what.into()))
    .with("limit", Value::Count(limit))
    .with(
        "origins",
        Value::Text(
            origins
                .iter()
                .map(|o| o.to_string())
                .collect::<Vec<_>>()
                .join(","),
        ),
    )
    .at(at(instant))
}

/// `checkpoint.run-stopped` (RFC 009 rule 2): the instant the run stopped at, and why.
pub(crate) fn run_stopped(instant: u64, reason: EndReason) -> Notification {
    Code::CheckpointRunStopped.notification(
        Scope::run(),
        vec![Value::Tick(instant), Value::Enum(reason.as_str().into())],
    )
}
