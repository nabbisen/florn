//! The timeline (external design §3.7; OBS-004, NET-009): the ordered record of the run,
//! from the trace and the Host's notifications, never a source of truth of its own. Entries
//! hold codes, names and numbers; the shell's catalogue renders them.
use florn_control::message::{ChangeSummary, SendSummary, TraceEntry};
use florn_control::{At, Notification, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// An activation of an actor: a handled event of the core's classes or a domain's.
    Activation,
    /// A fault that ended an activation.
    Fault,
    /// An intervention applied at an instant boundary.
    Intervention,
    /// A scheduled change of the scenario (before and during the run).
    Change,
    /// A domain's event (`domain.event`): link state, a drop, a node change.
    Event,
    /// A report on a named channel the view reads (RFC 008 §7): neighbours, routes.
    Report,
    /// A notification of another kind, with its code.
    Notice,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub at: At,
    pub kind: Kind,
    /// The event's class for an activation or a fault (0 control, 1 timer, 2 message, a
    /// domain's beyond); 0 otherwise.
    pub class: u8,
    pub origin: u32,
    pub target: u32,
    /// A fault's code, an event's name, a report's channel name, a notice's code.
    pub code: String,
    /// The metered work of an activation or fault.
    pub metered: u64,
    /// An event's or report's detail as `key=value` pairs; a notice's parameters likewise.
    pub detail: String,
    /// A notice's parameters as the Host gave them, from which the shell writes its sentence in
    /// the person's language; empty for every other kind.
    pub params: Vec<(String, Value)>,
    /// The committed sends of an activation, for the message inspector.
    pub sends: Vec<SendSummary>,
    /// The trace record's index, for entries of the trace.
    pub record: Option<u64>,
    /// The message this activation was the arrival of, for one that a message caused and whose
    /// send this history holds: the send its sender made under the sequence number the event
    /// carries (RFC 001 rule 17: every effect of an actor takes a number of its own, so no
    /// timer's is a send's).
    pub delivered: Option<Sent>,
}

/// A send, and the instant it was made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sent {
    pub send: SendSummary,
    pub at: At,
}

/// The classes of an activation that an actor's send caused: the core's messages, the network's
/// frames and the market's arrivals and reports. By the names the Host says them under.
pub const DELIVERIES: [&str; 4] = ["message", "frame", "arrival", "report"];
/// Every other class: an event no actor's send is delivered by. A domain's new class is named
/// here or in [`DELIVERIES`]; a test holds the two lists to the domains.
pub const NOT_DELIVERIES: [&str; 8] = [
    "control",
    "timer",
    "link-state",
    "frame-dropped",
    "advance",
    "sample",
    "condition",
    "notice",
];

/// What a filter leaves out by code: the entries of one code whose detail holds every one of the
/// pairs (`key=value`, whole words). A domain's default view uses it for a row that is a code and
/// not a kind (the market's cancel of an order that is already gone).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hide {
    pub code: String,
    pub pairs: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    pub actor: Option<u32>,
    /// Empty: every kind.
    pub kinds: Vec<Kind>,
    pub from: Option<u64>,
    pub to: Option<u64>,
    /// Entries left out whatever their kind.
    pub hide: Vec<Hide>,
}

impl Filter {
    pub fn admits(&self, e: &Entry) -> bool {
        if let Some(a) = self.actor
            && e.origin != a
            && e.target != a
        {
            return false;
        }
        if !self.kinds.is_empty() && !self.kinds.contains(&e.kind) {
            return false;
        }
        if self.hide.iter().any(|h| {
            e.code == h.code
                && h.pairs
                    .iter()
                    .all(|p| e.detail.split(' ').any(|word| word == p))
        }) {
            return false;
        }
        if self.from.is_some_and(|t| e.at.tick < t) {
            return false;
        }
        if self.to.is_some_and(|t| e.at.tick > t) {
            return false;
        }
        true
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Timeline {
    pub entries: Vec<Entry>,
    pub filter: Filter,
    pub selected: Option<usize>,
    /// The classes' names, from the scenario.
    pub class_names: Vec<(u8, String)>,
    /// The sends heard of, by sender and number: what an arrival is matched with.
    pub(crate) sent: std::collections::BTreeMap<(u32, u64), Sent>,
}

impl Timeline {
    pub fn class_name(&self, class: u8) -> Option<&str> {
        self.class_names
            .iter()
            .find(|(c, _)| *c == class)
            .map(|(_, n)| n.as_str())
    }

    /// Whether the entry is a message's arrival, its send known to this history or not.
    pub fn is_arrival(&self, e: &Entry) -> bool {
        e.delivered.is_some()
            || (e.kind == Kind::Activation
                && self
                    .class_name(e.class)
                    .is_some_and(|n| DELIVERIES.contains(&n)))
    }

    /// The person shows or leaves out the rows of a kind. Their first change to the filter
    /// replaces a domain's default whole (RFC 017 section 3): the kinds are then what the
    /// controls say, and nothing is left out by code.
    pub fn toggle_kind(&mut self, kind: Kind) {
        if let Some(i) = self.filter.kinds.iter().position(|k| *k == kind) {
            self.filter.kinds.remove(i);
        } else {
            self.filter.kinds.push(kind);
        }
        self.filter.hide.clear();
    }

    /// The person asks for one actor's rows, or every actor's: a change of the filter, as
    /// [`Timeline::toggle_kind`].
    pub fn choose_actor(&mut self, actor: Option<u32>) {
        self.filter.actor = actor;
        self.filter.hide.clear();
    }

    /// The entries the filter admits, by instant then by arrival.
    pub fn visible(&self) -> Vec<usize> {
        let mut v: Vec<usize> = (0..self.entries.len())
            .filter(|&i| self.filter.admits(&self.entries[i]))
            .collect();
        v.sort_by_key(|&i| (self.entries[i].at.tick, self.entries[i].at.microstep, i));
        v
    }

    pub fn push_trace(&mut self, from: u64, window: &[TraceEntry]) {
        for (i, t) in window.iter().enumerate() {
            let record = Some(from + i as u64);
            let e = match t {
                TraceEntry::Handled {
                    at,
                    class,
                    origin,
                    seq,
                    target,
                    metered,
                    draws: _,
                    effects: _,
                    sends,
                    reports: _,
                } => Entry {
                    at: *at,
                    kind: Kind::Activation,
                    class: *class,
                    origin: *origin,
                    target: *target,
                    code: String::new(),
                    metered: *metered,
                    detail: String::new(),
                    params: Vec::new(),
                    sends: sends.clone(),
                    record,
                    delivered: self.sent.get(&(*origin, *seq)).cloned(),
                },
                TraceEntry::Fault {
                    at,
                    class,
                    origin,
                    seq: _,
                    actor,
                    code,
                    parameter,
                    metered,
                } => Entry {
                    at: *at,
                    kind: Kind::Fault,
                    class: *class,
                    origin: *origin,
                    target: *actor,
                    code: code.clone(),
                    metered: *metered,
                    detail: format!("parameter={parameter}"),
                    params: Vec::new(),
                    sends: Vec::new(),
                    record,
                    delivered: None,
                },
                TraceEntry::Intervention { at, seq, len } => Entry {
                    at: *at,
                    kind: Kind::Intervention,
                    class: 0,
                    origin: 0,
                    target: 0,
                    code: String::new(),
                    metered: 0,
                    detail: format!("seq={seq} len={len}"),
                    params: Vec::new(),
                    sends: Vec::new(),
                    record,
                    delivered: None,
                },
            };
            self.remember(&e);
            self.entries.push(e);
        }
    }

    /// The scenario's scheduled changes, listed before the run starts, each with its kind as its
    /// code: the one it names, or the one it is read as without (a `link` of a connection, else a
    /// `source` of a domain's world; RFC 015 finding C-1).
    pub fn push_changes(&mut self, changes: &[ChangeSummary], is_connection: impl Fn(u32) -> bool) {
        for c in changes {
            let kind = c.kind.clone().unwrap_or_else(|| {
                if is_connection(c.target) {
                    "link".into()
                } else {
                    "source".into()
                }
            });
            self.entries.push(Entry {
                at: At {
                    tick: c.at,
                    microstep: 0,
                },
                kind: Kind::Change,
                class: 0,
                origin: 0,
                target: c.target,
                code: kind,
                metered: 0,
                detail: pairs(&c.payload),
                params: Vec::new(),
                sends: Vec::new(),
                record: None,
                delivered: None,
            });
        }
    }

    /// A notification that belongs in the timeline: a domain's event; `intervention.applied`
    /// and `actor.faulted` are in the trace already and are not repeated.
    pub fn push_notification(&mut self, n: &Notification) {
        let at = n.at.unwrap_or_default();
        let get = |name: &str| n.params.iter().find(|(k, _)| k == name).map(|(_, v)| v);
        match n.code.as_str() {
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
                self.entries.push(Entry {
                    at,
                    kind: Kind::Event,
                    class: 0,
                    origin: target,
                    target,
                    code: event,
                    metered: 0,
                    detail,
                    params: Vec::new(),
                    sends: Vec::new(),
                    record: None,
                    delivered: None,
                });
            }
            "intervention.applied" | "actor.faulted" | "actor.text" => {}
            _ => {
                if n.scope.run || n.scope.actor.is_some() {
                    let detail = n
                        .params
                        .iter()
                        .map(|(k, v)| format!("{k}={}", value_text(v)))
                        .collect::<Vec<_>>()
                        .join(" ");
                    self.entries.push(Entry {
                        at,
                        kind: Kind::Notice,
                        class: 0,
                        origin: n.scope.actor.unwrap_or(0),
                        target: n.scope.actor.unwrap_or(0),
                        code: n.code.clone(),
                        metered: 0,
                        detail,
                        params: n.params.clone(),
                        sends: Vec::new(),
                        record: None,
                        delivered: None,
                    });
                }
            }
        }
    }

    /// A report on a channel the view reads, decoded (NET-009: neighbours and routes).
    pub fn push_report(&mut self, at: At, actor: u32, channel: &str, fields: &[(String, String)]) {
        self.entries.push(Entry {
            at,
            kind: Kind::Report,
            class: 0,
            origin: actor,
            target: actor,
            code: channel.into(),
            metered: 0,
            detail: pairs(fields),
            params: Vec::new(),
            sends: Vec::new(),
            record: None,
            delivered: None,
        });
    }

    fn remember(&mut self, e: &Entry) {
        if e.kind == Kind::Activation {
            for s in &e.sends {
                let sent = Sent {
                    send: s.clone(),
                    at: e.at,
                };
                self.sent.insert((e.target, s.seq), sent);
            }
        }
    }

    /// The run moved back: the entries of records from `records` on are gone, and what they sent
    /// with them, so that a number the new history gives another effect matches nothing old.
    pub fn retain_records(&mut self, records: u64) {
        self.entries
            .retain(|e| e.record.is_none_or(|r| r < records));
        self.sent.clear();
        for e in std::mem::take(&mut self.entries) {
            self.remember(&e);
            self.entries.push(e);
        }
    }

    pub fn clear_run(&mut self) {
        self.entries.retain(|e| e.kind == Kind::Change);
        self.selected = None;
        self.sent.clear();
    }
}

pub fn pairs(fields: &[(String, String)]) -> String {
    fields
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// A parameter's value as text, for a detail: the number, the name, the text as is.
pub fn value_text(v: &Value) -> String {
    match v {
        Value::Identity(i) => i.to_string(),
        Value::Name(n) | Value::Code(n) | Value::Text(n) | Value::Enum(n) => n.clone(),
        Value::Count(c) | Value::Bytes(c) | Value::Tick(c) => c.to_string(),
        Value::Quantity(n, u) => format!("{n}{u}"),
        Value::Instant(at) => format!("{}:{}", at.tick, at.microstep),
    }
}

#[cfg(test)]
mod tests;
