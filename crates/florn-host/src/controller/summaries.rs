//! What the queries and the commands summarise for a front end: an actor, a module, a limit, a trace
//! entry, an instant, and the file kinds a Host writes.

use super::*;

pub(super) fn at(i: florn_kernel::Instant) -> At {
    At {
        tick: i.tick,
        microstep: i.microstep,
    }
}

pub(super) fn actor_summary(a: &florn_model::Actor) -> ActorSummary {
    ActorSummary {
        id: a.id,
        name: a.name.clone(),
        module: match &a.kind {
            florn_model::ActorKind::Module(m) => Some(m.clone()),
            _ => None,
        },
        class: a.class.clone(),
        ports: a
            .ports
            .iter()
            .map(|p| PortSummary {
                id: p.id,
                name: p.name.clone(),
                ty: p.r#type.clone(),
            })
            .collect(),
        config: domain_map_text(&a.config),
        builtin: match &a.kind {
            florn_model::ActorKind::Builtin(name) => Some(name.clone()),
            _ => None,
        },
    }
}

pub(super) fn module_summary(name: &str, m: &ModuleManifest, source: &[u8; 32]) -> ModuleSummary {
    let needs = [
        ("budget", m.resources.budget),
        ("stack", m.resources.stack),
        ("memory", m.resources.memory_bytes),
        ("effects-per-activation", m.resources.effects_per_activation),
        ("payload", m.resources.payload_bytes),
        ("pending-timers", m.resources.pending_timers),
        (
            "telemetry-per-activation",
            m.resources.telemetry_per_activation_bytes,
        ),
    ]
    .into_iter()
    .filter_map(|(n, v)| v.map(|v| (n.to_string(), v)))
    .collect();
    ModuleSummary {
        name: name.to_string(),
        source_sha256: hex(source),
        contract: m.world.clone(),
        kind: m.kind.clone(),
        description: m.description.clone(),
        port_kinds: m
            .ports
            .iter()
            .map(|p| (p.kind.clone(), p.ty.clone(), p.min, p.max))
            .collect(),
        params: m
            .params
            .iter()
            .map(|p| ParamSummary {
                name: p.name.clone(),
                ty: p.ty.name().to_string(),
                required: p.required,
                default: p.default.as_ref().map(domain_value_text),
                unit: p.unit.clone(),
            })
            .collect(),
        channels: m
            .telemetry
            .iter()
            .map(|c| ChannelSummary {
                channel: c.channel,
                name: c.name.clone(),
                fields: c
                    .fields
                    .iter()
                    .map(|(n, t)| (n.clone(), t.name().to_string()))
                    .collect(),
            })
            .collect(),
        needs,
        tables: m
            .domain_tables
            .iter()
            .map(|(n, t)| (n.clone(), domain_map_text(t)))
            .collect(),
    }
}

/// A 64-hex digest's bytes.
pub(super) fn hex_digest(text: &str) -> Option<[u8; 32]> {
    crate::world::unhex(text)?.try_into().ok()
}

/// `[limits.<class>]` as text: counts bare, bytes with the unit `B`.
pub(super) fn limit_fields(l: &florn_model::manifest::Limits) -> Vec<(String, String)> {
    let mut f = Vec::new();
    let count = |f: &mut Vec<(String, String)>, k: &str, v: Option<u64>| {
        if let Some(v) = v {
            f.push((k.to_string(), v.to_string()));
        }
    };
    let bytes = |f: &mut Vec<(String, String)>, k: &str, v: Option<u64>| {
        if let Some(v) = v {
            f.push((k.to_string(), format!("{v}B")));
        }
    };
    count(&mut f, "budget", l.budget);
    count(&mut f, "stack", l.stack);
    bytes(&mut f, "memory", l.memory_bytes);
    count(&mut f, "effects-per-activation", l.effects_per_activation);
    bytes(&mut f, "payload", l.payload_bytes);
    count(&mut f, "pending-timers", l.pending_timers);
    bytes(
        &mut f,
        "telemetry-per-activation",
        l.telemetry_per_activation_bytes,
    );
    f
}

pub(super) fn domain_map_text(m: &florn_model::manifest::DomainMap) -> Vec<(String, String)> {
    m.iter()
        .map(|(k, v)| (k.clone(), domain_value_text(v)))
        .collect()
}

fn domain_value_text(v: &florn_model::DomainValue) -> String {
    match v {
        florn_model::DomainValue::Integer(i) => i.to_string(),
        florn_model::DomainValue::Decimal(d) | florn_model::DomainValue::Text(d) => d.clone(),
        florn_model::DomainValue::Boolean(b) => b.to_string(),
        // A nested value is inline TOML (`{ input = "rad/s" }`), the form a manifest writes it in
        // and a front end can read (RFC 012 finding F-19), and not Rust's debug text.
        other => toml_value(other),
    }
}

/// The Host's own figures of a slice that overran its share of the second (NFR-004; RFC 009
/// rule 21; RFC 014 rule 10).
pub(super) struct SliceFigures {
    pub handled: u64,
    pub swaps: u64,
    pub memory: u64,
    pub capacity: u64,
    pub dropped: u64,
    /// The microseconds the domains' `advance` events took.
    pub solver_us: u64,
    /// The microseconds the whole slice took.
    pub elapsed: u64,
}

/// What limited the slice, from its figures: swapping when the swaps keep up with the activations,
/// memory near the capacity, the display when records were dropped, the solver when its `advance`
/// events were more than half of the slice, else the actors.
pub(super) fn limiting_factor(f: &SliceFigures) -> &'static str {
    if f.swaps > 0 && f.swaps.saturating_mul(2) >= f.handled {
        "swapping"
    } else if f.memory.saturating_mul(10) >= f.capacity.saturating_mul(9) {
        "memory"
    } else if f.dropped > 0 {
        "display"
    } else if f.solver_us.saturating_mul(2) > f.elapsed {
        "solver"
    } else {
        "actors"
    }
}

/// A key as TOML writes it: bare when it can be, else quoted.
fn toml_key(k: &str) -> String {
    if !k.is_empty()
        && k.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        k.to_string()
    } else {
        toml_string(k)
    }
}

/// A string as a TOML basic string.
fn toml_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                out.push_str(&format!("\\u{:04X}", c as u32));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A domain value as one TOML value: a number bare (a decimal keeps its point, so that it is read
/// back as a decimal and the scenario has the same hash), text quoted, a list in brackets and a
/// table inline.
pub(super) fn toml_value(v: &florn_model::DomainValue) -> String {
    use florn_model::DomainValue as V;
    match v {
        V::Integer(i) => i.to_string(),
        V::Decimal(d) => {
            if d.contains(['.', 'e', 'E']) || d.contains("inf") || d.contains("nan") {
                d.clone()
            } else {
                format!("{d}.0")
            }
        }
        V::Text(t) => toml_string(t),
        V::Boolean(b) => b.to_string(),
        V::List(items) => format!(
            "[{}]",
            items.iter().map(toml_value).collect::<Vec<_>>().join(", ")
        ),
        V::Map(m) => {
            if m.is_empty() {
                "{}".to_string()
            } else {
                format!(
                    "{{ {} }}",
                    m.iter()
                        .map(|(k, v)| format!("{} = {}", toml_key(k), toml_value(v)))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
        }
    }
}

/// A domain's table as the lines of its body (RFC 012 finding F-19): `key = value`, in key order,
/// each line ended by a newline; an empty table is the empty text.
pub(super) fn table_body(m: &florn_model::manifest::DomainMap) -> String {
    m.iter()
        .map(|(k, v)| format!("{} = {}\n", toml_key(k), toml_value(v)))
        .collect()
}

pub(super) fn trace_entry(r: &Record, payloads: &BTreeMap<Digest, Vec<u8>>) -> TraceEntry {
    match r {
        Record::Handled {
            key,
            target,
            metered,
            draws,
            effects,
        } => TraceEntry::Handled {
            at: at(key.instant()),
            class: key.class,
            origin: key.origin,
            seq: key.seq,
            target: *target,
            metered: *metered,
            draws: *draws,
            effects: effects.len() as u32,
            sends: effects
                .iter()
                .filter_map(|e| match e {
                    florn_kernel::trace::CommittedEffect::Send {
                        seq,
                        port,
                        len,
                        digest,
                    } => Some(SendSummary {
                        seq: *seq,
                        port: *port,
                        len: *len,
                        digest: hex(digest),
                    }),
                    _ => None,
                })
                .collect(),
            // The reports with their bytes, when the Host holds them (RFC 014 rule 2).
            reports: effects
                .iter()
                .filter_map(|e| match e {
                    florn_kernel::trace::CommittedEffect::Report {
                        seq,
                        channel,
                        len,
                        digest,
                    } => Some(ReportEntry {
                        seq: *seq,
                        channel: *channel,
                        len: *len,
                        payload: payloads.get(digest).cloned(),
                    }),
                    _ => None,
                })
                .collect(),
        },
        Record::Fault {
            key,
            actor,
            kind,
            parameter,
            metered,
        } => TraceEntry::Fault {
            at: at(key.instant()),
            class: key.class,
            origin: key.origin,
            seq: key.seq,
            actor: *actor,
            code: crate::run::fault_code(*kind).to_string(),
            parameter: *parameter,
            metered: *metered,
        },
        Record::Intervention {
            key, content_len, ..
        } => TraceEntry::Intervention {
            at: at(key.instant()),
            seq: key.seq,
            len: *content_len,
        },
    }
}

/// The file kinds a Host writes, for the front end's file dialogs.
pub fn export_kinds() -> [FileKind; 4] {
    [
        FileKind::RunRecord,
        FileKind::DiagnosticLog,
        FileKind::Package,
        FileKind::Checkpoint,
    ]
}

#[cfg(test)]
mod tests;
