//! The comparison of two run records over real ones (PR-70; checklist B-70): a market scenario's
//! record, assembled as the Host's export assembles it, against another of the same run and of
//! another seed. That the native and the browser records differ only where they name their Host is
//! the browser kit's check (`ci/browser/run.js`), which puts them side by side.

use florn_conformance::host::{self, options};
use florn_conformance::records::{Class, compare};
use florn_conformance::scenario::Scenario;
use florn_conformance::shipped;
use florn_host::record::{self, Contents};
use florn_host::{Options, Run};

fn scenario(name: &str) -> Scenario {
    shipped::all()
        .into_iter()
        .find(|s| s.scenario.name == name)
        .unwrap_or_else(|| panic!("shipped scenario {name}"))
        .scenario
}

/// The run record of a run to its end, with its trace, as the Host's export writes it.
fn record_of(s: &Scenario) -> Vec<u8> {
    let mut run: Run<_> = host::try_start(
        s,
        Options {
            keep_records: true,
            ..options()
        },
    )
    .unwrap();
    run.run_to_end();
    let trace = run.full_trace();
    assert!(trace.is_some(), "{}: the trace was kept", s.name);
    record::write(&Contents {
        run: Some(run.run_toml()),
        trace,
        payloads: None,
        log: run.log().clone(),
        readme: None,
    })
    .unwrap()
}

#[test]
fn a_market_run_twice_gives_records_of_which_every_field_is_identical() {
    let s = scenario("market-quiet");
    let (a, b) = (record_of(&s), record_of(&s));
    let c = compare(&a, &b).unwrap();
    assert!(c.agrees(), "{}", c.table());
    assert!(
        c.rows.iter().all(|r| r.class == Class::Same),
        "{}",
        c.table()
    );
    // The trace is among them: 1,548 records of the recorded run.
    let trace = c.rows.iter().find(|r| r.field == "trace").unwrap();
    assert_eq!(trace.left, "1845 records");
}

#[test]
fn another_seed_is_named_in_the_inputs_the_trace_and_the_chain() {
    let s = scenario("market-quiet");
    let mut other = s.clone();
    other.seed = s.seed + 1;
    let c = compare(&record_of(&s), &record_of(&other)).unwrap();
    assert!(!c.agrees());
    let differing: Vec<&str> = c
        .rows
        .iter()
        .filter(|r| r.class == Class::Differs)
        .map(|r| r.field.as_str())
        .collect();
    for field in ["inputs.seed", "trace"] {
        assert!(differing.contains(&field), "{field} differs: {differing:?}");
    }
    assert!(
        differing.iter().any(|f| f.starts_with("chain.stored[")),
        "the chain differs: {differing:?}"
    );
}
