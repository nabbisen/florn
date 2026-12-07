//! The comparison of two run records (PR-70; checklist B-70), hand-worked before the code: the
//! same run in two Hosts differs only where a record names its Host or its run, and anything
//! else that differs is named, with its place.

use florn_control::{Ends, Notification, Scope, Severity, Value};
use florn_host::identity::{Environment, RunInputs, RunToml};
use florn_host::log::DiagnosticLog;
use florn_host::record::{self, Contents};
use florn_kernel::trace::Record;
use florn_kernel::{Digest, EventKey};

use super::{Class, Comparison, compare};

/// What a record of the cases holds: the Host that wrote it, the run, its trace and its log.
struct Made {
    host: &'static str,
    engine: &'static str,
    engine_version: &'static str,
    arch: &'static str,
    florn: &'static str,
    seed: u64,
    run_id: &'static str,
    created_ms: u64,
    chain: Digest,
    /// An intervention applied at tick 5, which a record without one does not have.
    intervened: bool,
    trace: Option<Vec<Record>>,
    payloads: Option<Vec<(Digest, Vec<u8>)>>,
    log: Vec<Notification>,
    /// A readme of its own, else the one the record writes from the run.
    readme: Option<&'static str>,
}

fn tie() -> Notification {
    Notification::new(
        "market.tie-by-identity",
        Severity::Warning,
        Scope::run(),
        Ends::Nothing,
    )
}

fn capacity(instances: u64, memory: u64) -> Notification {
    Notification::new("host.capacity", Severity::Info, Scope::run(), Ends::Nothing)
        .with("instances", Value::Count(instances))
        .with("memory", Value::Bytes(memory))
}

fn ended() -> Notification {
    Notification::new("run.ended", Severity::Info, Scope::run(), Ends::Run)
}

fn intervention(n: u8) -> Record {
    Record::Intervention {
        key: EventKey {
            tick: u64::from(n),
            microstep: 0,
            class: 0,
            tie: 0,
            origin: 0,
            seq: 0,
        },
        content_digest: [n; 32],
        content_len: u32::from(n),
    }
}

fn native() -> Made {
    Made {
        host: "native",
        engine: "wasmtime",
        engine_version: "48.0.11",
        arch: "x86_64",
        florn: "0.5.0",
        seed: 1,
        run_id: "run-a",
        created_ms: 1_000,
        chain: [7; 32],
        intervened: false,
        trace: Some(vec![intervention(1), intervention(2), intervention(3)]),
        payloads: Some(vec![([9; 32], vec![1, 2, 3])]),
        log: vec![capacity(100_000, 4 << 30), tie(), ended()],
        readme: None,
    }
}

/// The same run as `native()` as a browser writes it: its own Host, engine, capacity, run id and
/// clock, and nothing else.
fn browser() -> Made {
    Made {
        host: "browser",
        engine: "chromium",
        engine_version: "156.0",
        arch: "wasm32",
        run_id: "run-b",
        created_ms: 2_000,
        log: vec![capacity(120, 1 << 30), tie(), ended()],
        ..native()
    }
}

fn write(m: &Made) -> Vec<u8> {
    let mut log = DiagnosticLog::default();
    for n in &m.log {
        log.push(m.created_ms, m.run_id, n.clone());
    }
    let run = RunToml {
        environment: Environment {
            florn_version: m.florn.into(),
            host_build: m.host.into(),
            engine: m.engine.into(),
            engine_version: m.engine_version.into(),
            arch: m.arch.into(),
        },
        inputs: RunInputs {
            scenario_sha256: [5; 32],
            modules: Vec::new(),
            admission_version: 1,
            cost_model_version: 2,
            cost_table: "cost-model = 2\n".into(),
            contracts: Vec::new(),
            root_seed: m.seed,
            interventions: if m.intervened {
                vec![florn_kernel::AppliedIntervention {
                    instant: florn_kernel::Instant {
                        tick: 5,
                        microstep: 0,
                    },
                    content: vec![1, 2],
                }]
            } else {
                Vec::new()
            },
            generator: "chacha8".into(),
            derivation: "blake3-derive-key".into(),
            digest: "blake3".into(),
        },
        parent: None,
        chain: vec![(3, m.chain)],
        chain_interval: 1000,
        records: 3,
        ended: Some(florn_host::EndReason::EndReached),
        reproducible: true,
        run_id: m.run_id.into(),
        created_ms: m.created_ms,
    };
    record::write(&Contents {
        run: Some(run),
        trace: m.trace.clone(),
        payloads: m.payloads.clone().map(|p| p.into_iter().collect()),
        log,
        readme: m.readme.map(String::from),
    })
    .unwrap()
}

fn of(l: &Made, r: &Made) -> Comparison {
    compare(&write(l), &write(r)).unwrap()
}

/// The fields of a class, by name.
fn named(c: &Comparison, class: Class) -> Vec<&str> {
    c.rows
        .iter()
        .filter(|r| r.class == class)
        .map(|r| r.field.as_str())
        .collect()
}

#[test]
fn one_run_in_two_hosts_differs_only_where_a_record_names_its_host_or_its_run() {
    let c = of(&native(), &browser());
    assert!(c.agrees(), "{}", c.table());
    assert!(named(&c, Class::Differs).is_empty());
    // The Host's name, its engine, the engine's version, the machine; and its capacity.
    assert_eq!(
        named(&c, Class::NamesHost),
        [
            "identity.arch",
            "identity.engine",
            "identity.engine-version",
            "identity.host",
            "diagnostic.log[0]"
        ]
    );
    // The run's identifier and the wall clock: metadata (RFC 001 rule 42), in the file and in the log.
    assert_eq!(
        named(&c, Class::NamesRun),
        [
            "metadata.created-ms",
            "metadata.run-id",
            "diagnostic.log (clock and run id)"
        ]
    );
    // Everything else is the same, the trace and the chain among it.
    let same = named(&c, Class::Same);
    for field in [
        "inputs.seed",
        "inputs.scenario",
        "inputs.digest",
        "chain.stored[0].digest",
        "chain.records",
        "metadata.ended",
        "trace",
        "payloads",
        "entries",
        "diagnostic.log[1]",
        "diagnostic.log[2]",
    ] {
        assert!(same.contains(&field), "{field} is the same: {same:?}");
    }
}

#[test]
fn the_same_record_twice_has_every_field_identical() {
    let c = of(&native(), &native());
    assert!(c.agrees());
    assert!(c.rows.iter().all(|r| r.class == Class::Same));
}

#[test]
fn a_different_seed_is_a_difference_and_names_the_field() {
    let c = of(
        &native(),
        &Made {
            seed: 2,
            ..browser()
        },
    );
    assert!(!c.agrees());
    // The readme the record writes says the seed too, and is read as text: the seed shows twice.
    assert_eq!(named(&c, Class::Differs), ["inputs.seed", "README.md"]);
    let row = c.rows.iter().find(|r| r.field == "inputs.seed").unwrap();
    assert_eq!((row.left.as_str(), row.right.as_str()), ("1", "2"));
}

#[test]
fn a_different_release_and_a_different_chain_value_are_differences() {
    let c = of(
        &native(),
        &Made {
            florn: "0.4.1",
            chain: [8; 32],
            ..browser()
        },
    );
    assert_eq!(
        named(&c, Class::Differs),
        ["chain.stored[0].digest", "identity.florn"]
    );
}

#[test]
fn a_trace_record_that_differs_is_named_by_its_place() {
    let mut other = vec![intervention(1), intervention(2), intervention(3)];
    other[1] = intervention(9);
    let c = of(
        &native(),
        &Made {
            trace: Some(other),
            ..browser()
        },
    );
    assert!(!c.agrees());
    let row = c.rows.iter().find(|r| r.field == "trace").unwrap();
    assert_eq!(row.class, Class::Differs);
    assert!(row.right.contains("record 1"), "{}", row.right);
    // A shorter trace is a difference too, with both counts.
    let c = of(
        &native(),
        &Made {
            trace: Some(vec![intervention(1), intervention(2)]),
            ..browser()
        },
    );
    let row = c.rows.iter().find(|r| r.field == "trace").unwrap();
    assert_eq!(
        (row.class, row.left.as_str(), row.right.as_str()),
        (Class::Differs, "3 records", "2 records")
    );
}

#[test]
fn a_record_without_a_trace_against_one_with_is_a_difference() {
    let c = of(
        &native(),
        &Made {
            trace: None,
            ..browser()
        },
    );
    assert!(!c.agrees());
    let row = c.rows.iter().find(|r| r.field == "trace").unwrap();
    assert_eq!(
        (row.class, row.left.as_str(), row.right.as_str()),
        (Class::Differs, "3 records", "none")
    );
}

#[test]
fn a_field_that_one_record_has_and_the_other_has_not_is_a_difference() {
    let c = of(
        &native(),
        &Made {
            intervened: true,
            ..browser()
        },
    );
    assert!(!c.agrees());
    let row = c
        .rows
        .iter()
        .find(|r| r.field == "inputs.interventions[0].content")
        .expect("the field is listed");
    assert_eq!((row.class, row.left.as_str()), (Class::Differs, "(absent)"));
}

#[test]
fn a_payload_that_differs_is_a_difference() {
    let c = of(
        &native(),
        &Made {
            payloads: Some(vec![([9; 32], vec![1, 2, 4])]),
            ..browser()
        },
    );
    assert_eq!(named(&c, Class::Differs), ["payloads"]);
}

#[test]
fn a_log_line_other_than_the_capacity_must_be_equal() {
    let mut log = browser().log;
    log[1] = Notification::new(
        "market.agent-faulted",
        Severity::Error,
        Scope::run(),
        Ends::Nothing,
    );
    let c = of(&native(), &Made { log, ..browser() });
    assert!(!c.agrees());
    assert_eq!(named(&c, Class::Differs), ["diagnostic.log[1]"]);
    // A line more on one side is a difference in the count, and the lines both have are compared.
    let mut log = browser().log;
    log.push(tie());
    let c = of(&native(), &Made { log, ..browser() });
    assert_eq!(named(&c, Class::Differs), ["diagnostic.log (lines)"]);
}

#[test]
fn the_capacity_line_is_the_hosts_only_when_it_is_the_capacity() {
    // A first line that is another notification entirely is not excused by its place.
    let mut log = browser().log;
    log[0] = tie();
    let c = of(&native(), &Made { log, ..browser() });
    assert_eq!(named(&c, Class::Differs), ["diagnostic.log[0]"]);
}

#[test]
fn the_table_lists_what_is_not_identical_and_counts_the_rest() {
    let c = of(&native(), &browser());
    let text = c.table();
    // One row for each field that is not identical, with both values and what it names.
    assert!(
        text.contains("| identity.host | native | browser | names the Host |"),
        "{text}"
    );
    assert!(
        text.contains("| metadata.run-id | run-a | run-b | names the run |"),
        "{text}"
    );
    // The identical fields are counted, not listed.
    assert!(!text.contains("| inputs.seed |"), "{text}");
    let same = c.rows.iter().filter(|r| r.class == Class::Same).count();
    assert!(
        text.contains(&format!(
            "{same} fields identical, 5 name the Host, 3 name the run, 0 differ: the records agree\n"
        )),
        "{text}"
    );
}

#[test]
fn a_difference_ends_the_table_with_the_word_disagree() {
    let c = of(
        &native(),
        &Made {
            seed: 2,
            ..browser()
        },
    );
    assert!(
        c.table().contains("2 differ: the records disagree\n"),
        "{}",
        c.table()
    );
}

#[test]
fn what_is_no_record_is_refused_with_the_side_that_is_not() {
    let good = write(&native());
    let err = compare(&good, b"not a zip").unwrap_err();
    assert!(err.starts_with("right: "), "{err}");
    let err = compare(b"", &good).unwrap_err();
    assert!(err.starts_with("left: "), "{err}");
}

/// The capacity line of a log whose severity, scope or end is not the usual one.
fn capacity_as(severity: Severity, ends: Ends) -> Notification {
    Notification::new("host.capacity", severity, Scope::run(), ends)
        .with("instances", Value::Count(120))
        .with("memory", Value::Bytes(1 << 30))
}

/// The ruling on the verifier's report (A4): the first line is excused, and in it only the two
/// values the Hosts differ in; its code, severity, scope and end are compared like any line's.
#[test]
fn the_capacity_lines_severity_is_compared() {
    let mut log = browser().log;
    log[0] = capacity_as(Severity::Error, Ends::Nothing);
    let c = of(&native(), &Made { log, ..browser() });
    assert!(!c.agrees(), "{}", c.table());
    assert_eq!(named(&c, Class::Differs), ["diagnostic.log[0]"]);
}

#[test]
fn the_capacity_lines_end_is_compared() {
    let mut log = browser().log;
    log[0] = capacity_as(Severity::Info, Ends::Run);
    let c = of(&native(), &Made { log, ..browser() });
    assert_eq!(named(&c, Class::Differs), ["diagnostic.log[0]"]);
}

#[test]
fn a_parameter_more_on_the_capacity_line_is_a_difference() {
    let mut log = browser().log;
    log[0] = capacity(120, 1 << 30).with("sockets", Value::Count(3));
    let c = of(&native(), &Made { log, ..browser() });
    assert_eq!(named(&c, Class::Differs), ["diagnostic.log[0]"]);
}

/// A log that holds two capacity lines excuses the first only: the second names no Host.
#[test]
fn only_the_first_line_may_be_the_capacity() {
    let two = |instances: u64| vec![capacity(instances, 1 << 30), capacity(instances, 1 << 30)];
    let c = of(
        &Made {
            log: two(100_000),
            ..native()
        },
        &Made {
            log: two(120),
            ..browser()
        },
    );
    assert_eq!(named(&c, Class::NamesHost).len(), 5, "{}", c.table());
    assert!(named(&c, Class::NamesHost).contains(&"diagnostic.log[0]"));
    assert_eq!(named(&c, Class::Differs), ["diagnostic.log[1]"]);
    // The same value on both sides is the same, whatever the line's place.
    let c = of(
        &Made {
            log: two(120),
            ..native()
        },
        &Made {
            log: two(120),
            ..browser()
        },
    );
    assert!(c.agrees(), "{}", c.table());
}

/// The ruling on the verifier's report (A5): the readme is compared as text.
#[test]
fn a_readme_that_differs_is_a_difference() {
    let c = of(
        &Made {
            readme: Some("# a record\n"),
            ..native()
        },
        &Made {
            readme: Some("# a record, changed\n"),
            ..browser()
        },
    );
    assert!(!c.agrees());
    assert_eq!(named(&c, Class::Differs), ["README.md"]);
    // The readme the record writes from the run is the same in both Hosts.
    let c = of(&native(), &browser());
    assert!(named(&c, Class::Same).contains(&"README.md"));
}

/// The table says what it does not read, last.
#[test]
fn the_table_ends_with_what_is_not_compared() {
    for c in [
        of(&native(), &browser()),
        of(
            &native(),
            &Made {
                seed: 2,
                ..browser()
            },
        ),
    ] {
        let text = c.table();
        assert!(
            text.ends_with(
                "not compared: `diagnostic.bin` (the log's encoding), the zip container\n"
            ),
            "{text}"
        );
    }
}
