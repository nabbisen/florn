//! A run record the Host could not hold is refused before any of it is assembled (RFC 017's
//! workspace row, PR-72): `export.too-large` says what it would weigh, what the Host assembles
//! at most and what the record without its trace and payloads would weigh; that one is then
//! exported. The estimate is the trace's records at their mean weight and the payloads exactly.
mod support;

use florn_admission::Admission;
use florn_control::*;
use florn_host::controller::Controller;
use florn_host::{Domains, Options};
use florn_platform::FixedPlatform;
use support::{Guest, ScenarioSpec, actor, engine};

type C = Controller<florn_engine_wasmtime::WasmtimeEngine>;

fn finished(limit: u64) -> C {
    finished_with(limit, false)
}

fn finished_with(limit: u64, since_checkpoint: bool) -> C {
    let mut c = Controller::new(
        engine(),
        Admission::default(),
        Box::new(FixedPlatform::default()),
        Domains::core(),
        Options {
            keep_records: true,
            keep_payloads: true,
            export_limit: limit,
            records_since_checkpoint: since_checkpoint,
            checkpoint_interval: if since_checkpoint {
                200
            } else {
                Options::DEFAULT_CHECKPOINT_INTERVAL
            },
            ..Options::default()
        },
    );
    let s = ScenarioSpec {
        end: 2_000,
        tie: "by-identity",
        actors: vec![actor(1, Guest::Pinger, 1), actor(2, Guest::Echo, 1)],
        connections: vec![vec![(1, 0), (2, 0)]],
        seed: 42,
    };
    let go = |c: &mut C, cmd| c.handle(Envelope::new(Message::Command(cmd)));
    go(
        &mut c,
        Command::LoadScenario {
            bytes: s.text().into_bytes(),
        },
    );
    for m in s.modules().values() {
        go(&mut c, Command::LoadModule { bytes: m.clone() });
    }
    go(
        &mut c,
        Command::NewRun {
            seed: SeedChoice::Given(1),
            residency: Residency::Resident,
        },
    );
    go(
        &mut c,
        Command::Advance {
            unit: Unit::ToTick(u64::MAX),
        },
    );
    c
}

fn export(c: &mut C, trace: bool, payloads: bool, confirmed: bool) -> Vec<Message> {
    c.handle(Envelope::new(Message::Command(Command::Export {
        kind: ExportKind::RunRecord { trace, payloads },
        confirmed,
    })))
}

fn refusal(replies: &[Message]) -> Option<(u64, u64, u64)> {
    replies.iter().find_map(|m| match m {
        Message::Notification(n) if n.code == "export.too-large" => {
            let bytes = |i: usize| match &n.params[i].1 {
                Value::Bytes(b) => *b,
                other => panic!("{other:?}"),
            };
            Some((bytes(1), bytes(2), bytes(3)))
        }
        _ => None,
    })
}

fn previewed(replies: &[Message]) -> Option<u64> {
    replies.iter().find_map(|m| match m {
        Message::Answer(Answer::Preview(p)) => Some(p.bytes),
        _ => None,
    })
}

#[test]
fn a_record_above_the_limit_is_refused_with_its_size_and_the_lean_one_is_offered() {
    // With no limit: the record's true size.
    let mut open = finished(u64::MAX);
    let whole = previewed(&export(&mut open, true, true, false)).expect("a preview");
    let lean = previewed(&export(&mut open, false, false, false)).expect("a preview");
    assert!(lean < whole);
    // A limit between the two: the whole is refused, nothing is assembled (no preview, no file),
    // and the numbers are the estimate's, near the true size and the limit as set.
    let limit = (whole + lean) / 2;
    let mut c = finished(limit);
    let replies = export(&mut c, true, true, true);
    let (size, maximum, offered) = refusal(&replies).expect("export.too-large");
    assert!(previewed(&replies).is_none());
    assert!(
        !replies
            .iter()
            .any(|m| matches!(m, Message::Answer(Answer::Exported { .. })))
    );
    assert_eq!(maximum, limit);
    assert!(
        size > limit && size.abs_diff(whole) * 5 < whole,
        "the estimate {size} is within a fifth of the true {whole}"
    );
    assert!(
        offered <= limit && offered.abs_diff(lean) * 2 < lean + 8192,
        "the lean record {offered} is near {lean}"
    );
    // The same refusal for a preview, which assembles the file first as well.
    assert!(refusal(&export(&mut c, true, true, false)).is_some());
    // The lean record, which the refusal offers, is exported.
    let file = export(&mut c, false, false, true);
    assert!(refusal(&file).is_none());
    assert!(
        file.iter()
            .any(|m| matches!(m, Message::Answer(Answer::Exported { .. })))
    );
    // The estimate is up to a fifth under the true size, so a record is refused on the safe side:
    // a limit just above the estimate still refuses it, and one a fifth above it does not.
    let mut tight = finished(size + 1);
    assert!(
        refusal(&export(&mut tight, true, true, false)).is_some(),
        "a limit just above the estimate refuses, for the record may be a fifth larger"
    );
    let mut fits = finished(size + size / 5 + 1);
    assert!(refusal(&export(&mut fits, true, true, false)).is_none());
    // And a limit above the whole refuses nothing.
    let mut roomy = finished(whole * 2);
    assert!(refusal(&export(&mut roomy, true, true, false)).is_none());
}

#[test]
fn reading_an_earlier_window_of_the_trace_does_not_change_the_estimate() {
    // The browser keeps the records since the last checkpoint only; a window before it is made by
    // replay, which restores the run's present afterwards. What the records weigh must survive that:
    // the size the refusal names is the same before and after (a limit of one byte refuses all).
    let mut c = finished_with(1, true);
    let before = refusal(&export(&mut c, true, false, false)).expect("refused");
    let window = c.handle(Envelope::new(Message::Query(Query::TraceWindow {
        from: 0,
        count: 50,
    })));
    assert!(
        window
            .iter()
            .any(|m| matches!(m, Message::Answer(Answer::TraceWindow(w)) if !w.is_empty())),
        "a window before the last checkpoint is made by replay"
    );
    let after = refusal(&export(&mut c, true, false, false)).expect("refused");
    assert_eq!(before.0, after.0, "the same estimate after the window");
}
