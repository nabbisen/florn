//! Two run records of one run, compared field by field (PR-70; the roadmap's exit criterion;
//! RFC 015 section 10, Checkpoint; RFC 016 section 10, the second round).
//!
//! A run record (RFC 005 rule 29) holds `run.toml`, the trace, the payloads, the diagnostic log
//! and a readme. The same run in the native Host and in the browser Host gives records that are
//! the same in every field but those that name the Host that wrote them or the run itself:
//!
//! - **names the Host:** `identity.host`, `identity.engine`, `identity.engine-version` and
//!   `identity.arch`; and, in the diagnostic log's first line, when it reports the Host's
//!   capacity (`host.capacity`), the two values the Hosts differ in, `instances` and `memory`;
//!   the line's code, severity, scope, end and every other parameter are compared like any
//!   line's;
//! - **names the run:** `metadata.run-id` and `metadata.created-ms` (RFC 001 rule 42), and the
//!   wall clock and run id that begin every line of the diagnostic log.
//!
//! Every other field must be equal, the trace record by record. A field that differs is named
//! with its place, so that a difference is found by reading the table, not by a digest.
//!
//! What is read is `run.toml`, the trace, the payloads, the log's lines and the readme (as text).
//! `diagnostic.bin` is the log's canonical encoding, of the same entries the log's lines give
//! (the record writes both from one log), and the zip container's own bytes are the archiver's;
//! neither is compared, and the table says so in its last line (`NOT_COMPARED`).

use std::collections::BTreeMap;

use florn_host::record;

#[cfg(test)]
mod tests;

/// What a field's difference means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// The two records hold the same value.
    Same,
    /// The value names the Host that wrote the record: it is expected to differ.
    NamesHost,
    /// The value names the run (its identifier, the wall clock): it differs between any two runs.
    NamesRun,
    /// A difference that is neither: the two Hosts disagree.
    Differs,
}

impl Class {
    fn label(self) -> &'static str {
        match self {
            Self::Same => "",
            Self::NamesHost => "names the Host",
            Self::NamesRun => "names the run",
            Self::Differs => "DIFFERS",
        }
    }
}

/// One field of the two records, with the value of each and what a difference would mean.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub field: String,
    pub left: String,
    pub right: String,
    pub class: Class,
}

/// Every field of two records, in the order the table lists them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comparison {
    pub rows: Vec<Row>,
}

/// The fields of `run.toml` that name the Host.
const NAMES_HOST: [&str; 4] = [
    "identity.arch",
    "identity.engine",
    "identity.engine-version",
    "identity.host",
];
/// The fields of `run.toml` that name the run.
const NAMES_RUN: [&str; 2] = ["metadata.created-ms", "metadata.run-id"];
/// What the table does not read, said in its last line.
const NOT_COMPARED: &str =
    "not compared: `diagnostic.bin` (the log's encoding), the zip container\n";

impl Comparison {
    /// Whether the records are the same but for the Host and the run they name.
    pub fn agrees(&self) -> bool {
        !self.rows.iter().any(|r| r.class == Class::Differs)
    }

    fn count(&self, class: Class) -> usize {
        self.rows.iter().filter(|r| r.class == class).count()
    }

    /// A table of the fields that are not identical, and a last line that counts the others.
    pub fn table(&self) -> String {
        let mut s = String::from("| field | left | right | |\n|---|---|---|---|\n");
        for r in self.rows.iter().filter(|r| r.class != Class::Same) {
            // A difference is printed whole; what names the Host or the run is shortened.
            let (l, rt) = if r.class == Class::Differs {
                (one_line(&r.left), one_line(&r.right))
            } else {
                (shortened(&r.left), shortened(&r.right))
            };
            s.push_str(&format!(
                "| {} | {l} | {rt} | {} |\n",
                r.field,
                r.class.label()
            ));
        }
        s.push_str(&format!(
            "{} fields identical, {} name the Host, {} name the run, {} differ: the records {}\n",
            self.count(Class::Same),
            self.count(Class::NamesHost),
            self.count(Class::NamesRun),
            self.count(Class::Differs),
            if self.agrees() { "agree" } else { "disagree" },
        ));
        s.push_str(NOT_COMPARED);
        s
    }
}

fn one_line(s: &str) -> String {
    s.replace('\n', "\\n")
}

fn shortened(s: &str) -> String {
    let s = one_line(s);
    if s.chars().count() > 96 {
        let head: String = s.chars().take(93).collect();
        format!("{head}...")
    } else {
        s
    }
}

/// The fields of a TOML table by their dotted names; an array of tables by index.
fn flatten(prefix: &str, v: &toml::Value, out: &mut BTreeMap<String, String>) {
    match v {
        toml::Value::Table(t) => {
            for (k, v) in t {
                let name = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}.{k}")
                };
                flatten(&name, v, out);
            }
        }
        toml::Value::Array(a) if !a.is_empty() && a.iter().all(toml::Value::is_table) => {
            for (i, e) in a.iter().enumerate() {
                flatten(&format!("{prefix}[{i}]"), e, out);
            }
        }
        toml::Value::String(s) => {
            out.insert(prefix.to_string(), s.clone());
        }
        other => {
            out.insert(prefix.to_string(), other.to_string());
        }
    }
}

fn row(field: &str, left: String, right: String, class_if_different: Class) -> Row {
    let class = if left == right {
        Class::Same
    } else {
        class_if_different
    };
    Row {
        field: field.to_string(),
        left,
        right,
        class,
    }
}

fn records_text(n: usize) -> String {
    format!("{n} records")
}

/// The code of a notification's JSON text.
fn code_of(notification: &str) -> &str {
    notification
        .split("\"code\":\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap_or("")
}

/// The parameters of a notification's JSON text, as the Host wrote them.
fn params_of(notification: &str) -> &str {
    notification
        .split("\"params\":")
        .nth(1)
        .and_then(|rest| rest.split(",\"ends\"").next())
        .unwrap_or(notification)
}

/// The capacity notification with the values of its two parameters taken out: what the Hosts
/// differ in. A parameter of another type, another parameter, or any other part is left in.
fn without_capacity_values(notification: &str) -> String {
    let mut s = notification.to_string();
    for (name, kind) in [("instances", "count"), ("memory", "bytes")] {
        let head = format!("\"{name}\":{{\"type\":\"{kind}\",\"value\":");
        if let Some(at) = s.find(&head) {
            let from = at + head.len();
            if let Some(len) = s[from..].find('}')
                && len > 0
                && s[from..from + len].bytes().all(|b| b.is_ascii_digit())
            {
                s.replace_range(from..from + len, "*");
            }
        }
    }
    s
}

/// Compare two run records field by field. An error names the side that is no record.
pub fn compare(left: &[u8], right: &[u8]) -> Result<Comparison, String> {
    let l = record::read(left).map_err(|e| format!("left: {e}"))?;
    let r = record::read(right).map_err(|e| format!("right: {e}"))?;
    let mut rows = Vec::new();

    let names = |x: &record::Read_| {
        let mut n = x.entries.clone();
        n.sort();
        n.join(", ")
    };
    rows.push(row("entries", names(&l), names(&r), Class::Differs));

    // run.toml, field by field, as the reader gives it.
    let (mut lf, mut rf) = (BTreeMap::new(), BTreeMap::new());
    for (run, out) in [(&l.run, &mut lf), (&r.run, &mut rf)] {
        let table: toml::Table = run
            .to_toml()
            .parse()
            .map_err(|e| format!("run.toml: {e}"))?;
        flatten("", &toml::Value::Table(table), out);
    }
    let mut keys: Vec<&String> = lf.keys().chain(rf.keys()).collect();
    keys.sort();
    keys.dedup();
    for k in keys {
        let class = if NAMES_HOST.contains(&k.as_str()) {
            Class::NamesHost
        } else if NAMES_RUN.contains(&k.as_str()) {
            Class::NamesRun
        } else {
            Class::Differs
        };
        let absent = || "(absent)".to_string();
        rows.push(row(
            k,
            lf.get(k).cloned().unwrap_or_else(absent),
            rf.get(k).cloned().unwrap_or_else(absent),
            class,
        ));
    }

    // The trace, record by record.
    rows.push(match (&l.trace, &r.trace) {
        // The same, or not the same length: the counts say which.
        (Some(a), Some(b)) if a == b || a.len() != b.len() => row(
            "trace",
            records_text(a.len()),
            records_text(b.len()),
            Class::Differs,
        ),
        (Some(a), Some(b)) => {
            let at = a.iter().zip(b).position(|(x, y)| x != y).unwrap_or(0);
            row(
                "trace",
                records_text(a.len()),
                format!("{}, differing from record {at}", records_text(b.len())),
                Class::Differs,
            )
        }
        (None, None) => row("trace", "none".into(), "none".into(), Class::Differs),
        (a, b) => row(
            "trace",
            a.as_ref().map_or("none".into(), |t| records_text(t.len())),
            b.as_ref().map_or("none".into(), |t| records_text(t.len())),
            Class::Differs,
        ),
    });

    // The payloads, by digest.
    let payloads = |n: usize| format!("{n} payloads");
    rows.push(
        if l.payloads == r.payloads || l.payloads.len() != r.payloads.len() {
            row(
                "payloads",
                payloads(l.payloads.len()),
                payloads(r.payloads.len()),
                Class::Differs,
            )
        } else {
            row(
                "payloads",
                payloads(l.payloads.len()),
                format!("{}, not the same bytes", payloads(r.payloads.len())),
                Class::Differs,
            )
        },
    );

    // The readme, as text.
    let readme = |x: &record::Read_| x.readme.clone().unwrap_or_else(|| "(absent)".to_string());
    rows.push(row("README.md", readme(&l), readme(&r), Class::Differs));

    // The diagnostic log, a line at a time: the clock and the run id that begin a line name the
    // run; the notification after them is the same, but for the capacity line, which names the Host.
    let split = |text: &str| -> Vec<(String, String)> {
        text.lines()
            .map(|line| match line.split_once(",\"notification\":") {
                Some((head, tail)) => (head.to_string(), tail.to_string()),
                None => (String::new(), line.to_string()),
            })
            .collect()
    };
    let (ll, rl) = (split(&l.log_jsonl), split(&r.log_jsonl));
    let lines = |n: usize| format!("{n} lines");
    rows.push(row(
        "diagnostic.log (lines)",
        lines(ll.len()),
        lines(rl.len()),
        Class::Differs,
    ));
    let common = ll.len().min(rl.len());
    // The clock and run id of every line, compared whole; the first line's are shown.
    let heads = |x: &[(String, String)]| {
        x.iter()
            .take(common)
            .map(|(h, _)| h.clone())
            .collect::<Vec<_>>()
    };
    let (hl, hr) = (heads(&ll), heads(&rl));
    rows.push(Row {
        field: "diagnostic.log (clock and run id)".into(),
        left: hl.first().cloned().unwrap_or_default(),
        right: hr.first().cloned().unwrap_or_default(),
        class: if hl == hr {
            Class::Same
        } else {
            Class::NamesRun
        },
    });
    for (i, ((_, a), (_, b))) in ll.iter().zip(&rl).enumerate() {
        // Only the first line, only when both are the capacity, and only its two values.
        let capacity = i == 0
            && code_of(a) == "host.capacity"
            && code_of(b) == "host.capacity"
            && without_capacity_values(a) == without_capacity_values(b);
        // A line that is the same shows its code; the capacity line its parameters; any other
        // line that differs, whole.
        let (shown_a, shown_b) = if a == b {
            (code_of(a).to_string(), code_of(b).to_string())
        } else if capacity {
            (params_of(a).to_string(), params_of(b).to_string())
        } else {
            (a.clone(), b.clone())
        };
        rows.push(Row {
            field: format!("diagnostic.log[{i}]"),
            left: shown_a,
            right: shown_b,
            class: if a == b {
                Class::Same
            } else if capacity {
                Class::NamesHost
            } else {
                Class::Differs
            },
        });
    }
    Ok(Comparison { rows })
}
