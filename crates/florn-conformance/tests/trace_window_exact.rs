//! A `trace-window` answer is exactly the records asked for, or a refusal that says why (RFC 009
//! rule 9, amended 2026-12-30; PR-77e): never another range, and empty only where the trace has
//! no record at or after `from`. Mid-instant, a window before the kept records is refused as not
//! now; before a branch's point or a resumed checkpoint, as out of range.
use florn_admission::Admission;
use florn_conformance::host::{self, Host, options};
use florn_conformance::scenario::Scenario;
use florn_conformance::shipped;
use florn_control::{
    Answer, Command, Envelope, Message, Notification, Query, SeedChoice, Unit, Value,
};
use florn_host::{Advance, Controller, Options, Run, WindowRefusal};
use florn_kernel::Record;
use florn_platform::FixedPlatform;

/// As the browser's Host keeps them (DATA-008): the records since the last checkpoint only.
fn since_checkpoint() -> Options {
    Options {
        checkpoint_interval: 100,
        checkpoint_memory: u64::MAX,
        records_since_checkpoint: true,
        ..options()
    }
}

/// The same checkpoints, every record kept: what each window is held to.
fn every_record() -> Options {
    Options {
        records_since_checkpoint: false,
        ..since_checkpoint()
    }
}

fn scenario(name: &str) -> Scenario {
    shipped::all()
        .into_iter()
        .map(|s| s.scenario)
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("the shipped scenario {name}"))
}

/// The first record the Host holds in memory.
fn first_held(r: &Host) -> u64 {
    r.kernel().trace.records() - r.records().map_or(0, |k| k.len() as u64)
}

fn mid_instant(r: &mut Host) {
    while r.kernel().at_boundary() {
        assert!(r.advance(Advance::OneEvent) > 0, "no instant of two events");
    }
}

/// The records of `all` the range holds.
fn range(all: &[Record], from: u64, count: u32) -> &[Record] {
    let lo = (from as usize).min(all.len());
    &all[lo..lo.saturating_add(count as usize).min(all.len())]
}

/// Every window of a spread of them is the range asked for of `all`, or refused as the rule says:
/// `floor` is the run's first record.
fn check_windows(r: &mut Host, all: &[Record], floor: u64, what: &str) {
    let total = r.kernel().trace.records();
    assert_eq!(total as usize, all.len(), "{what}: the same run");
    let held = first_held(r);
    let boundary = r.kernel().at_boundary();
    let mut froms: Vec<u64> = (0..total).step_by((total as usize / 23).max(1)).collect();
    for at in [floor, held, total] {
        froms.extend([at.saturating_sub(1), at, at + 1]);
    }
    for from in froms {
        for count in [1u32, 7, 100, 10_000] {
            let got = r.trace_window(from, count);
            let expected = if from >= total {
                Ok(Vec::new())
            } else if from < floor {
                Err(WindowRefusal::OutOfRange)
            } else if from < held && !boundary {
                Err(WindowRefusal::NotNow)
            } else {
                Ok(range(all, from, count).to_vec())
            };
            assert!(
                got == expected,
                "{what}: window {from}+{count} of {total}, held from {held}: {:?} records",
                got.as_ref().map(Vec::len)
            );
        }
    }
}

fn start(s: &Scenario, options: Options) -> Host {
    host::try_start(s, options).unwrap()
}

#[test]
fn every_window_is_exactly_the_records_asked_for_or_refused() {
    for name in ["ospf-lab", "dv-triangle", "market-latency", "diode-clip"] {
        let s = scenario(name);
        let mut full = start(&s, every_record());
        let mut r = start(&s, since_checkpoint());
        let mut at = |act: &mut dyn FnMut(&mut Host), what: &str| {
            act(&mut full);
            act(&mut r);
            let all = full.records().unwrap().to_vec();
            check_windows(&mut r, &all, 0, &format!("{name}, {what}"));
        };
        at(
            &mut |h| {
                let half = s.end / 2;
                h.advance(Advance::ToTick(half));
            },
            "paused at a boundary",
        );
        at(
            &mut |h| {
                h.advance(Advance::OneEvent);
            },
            "one event on",
        );
        at(
            &mut |h| {
                h.run_to_end();
            },
            "ended",
        );
    }
}

#[test]
fn mid_instant_a_window_before_the_kept_records_is_refused_and_not_answered_with_another() {
    let s = shipped::ospf_lab();
    let mut full = start(&s, every_record());
    let mut r = start(&s, since_checkpoint());
    for h in [&mut full, &mut r] {
        h.advance(Advance::ToTick(2_000));
        h.advance(Advance::OneEvent);
        mid_instant(h);
    }
    let all = full.records().unwrap().to_vec();
    let held = first_held(&r);
    assert!(held > 40, "records before the kept ones: {held}");
    // Across the start of the kept records: not the kept ones from their first.
    assert_eq!(r.trace_window(held - 20, 40), Err(WindowRefusal::NotNow));
    assert_eq!(r.trace_window(0, 10), Err(WindowRefusal::NotNow));
    assert_eq!(
        r.trace_window_payloads(held - 20, 40).map(|(w, _)| w.len()),
        Err(WindowRefusal::NotNow)
    );
    assert_eq!(r.trace_window(held, 40), Ok(range(&all, held, 40).to_vec()));
    check_windows(&mut r, &all, 0, "mid-instant");
    // At the next boundary it is answered.
    r.advance(Advance::OneInstant);
    full.advance(Advance::OneInstant);
    assert_eq!(
        r.trace_window(held - 20, 40),
        Ok(range(full.records().unwrap(), held - 20, 40).to_vec())
    );
}

#[test]
fn before_a_branchs_point_a_window_is_out_of_range_and_from_it_on_exact() {
    let s = shipped::ospf_lab();
    let mut full = start(&s, every_record());
    let mut r = start(&s, since_checkpoint());
    let mut point = 0;
    for h in [&mut full, &mut r] {
        h.advance(Advance::ToTick(2_000));
        point = h.kernel().trace.records();
        h.branch(&mut FixedPlatform::default()).unwrap();
    }
    for (from, count) in [(0, 50), (point - 1, 1), (point - 10, 100)] {
        assert_eq!(
            r.trace_window(from, count),
            Err(WindowRefusal::OutOfRange),
            "{from}+{count}"
        );
        assert_eq!(
            full.trace_window(from, count),
            Err(WindowRefusal::OutOfRange)
        );
    }
    assert_eq!(r.trace_window(point, 10), Ok(Vec::new()), "none yet");
    // Past a checkpoint of the branch, so that its first records are read by replay.
    for h in [&mut full, &mut r] {
        h.advance(Advance::ToTick(4_000));
    }
    assert!(first_held(&r) > point, "the Host let the first go");
    let all = full.records().unwrap().to_vec();
    check_windows(&mut r, &all, point, "a branch");
    // Mid-instant, what is before the point stays out of range and not "not now".
    mid_instant(&mut r);
    assert_eq!(r.trace_window(0, 10), Err(WindowRefusal::OutOfRange));
    assert_eq!(r.trace_window(point, 10), Err(WindowRefusal::NotNow));
}

#[test]
fn before_a_resumed_checkpoint_a_window_is_out_of_range() {
    let s = shipped::ospf_lab();
    let mut a = start(&s, since_checkpoint());
    a.advance(Advance::ToTick(2_000));
    assert!(a.request_checkpoint() || a.advance(Advance::OneInstant) > 0);
    let kept = a.kept().last().unwrap().checkpoint().clone();
    let at = kept.kernel.trace.records;
    let mut b = Run::from_checkpoint(
        host::engine(),
        host::admission(),
        &mut FixedPlatform::default(),
        &host::domains(),
        s.manifest(),
        &s.modules(),
        &kept,
        since_checkpoint(),
    )
    .unwrap();
    assert_eq!(b.trace_window(0, 10), Err(WindowRefusal::OutOfRange));
    assert_eq!(b.trace_window(at - 1, 10), Err(WindowRefusal::OutOfRange));
    assert_eq!(b.trace_window(at, 10), Ok(Vec::new()), "none yet");
    b.advance(Advance::ToTick(3_000));
    let w = b.trace_window(at, 10).unwrap();
    assert_eq!(w.len(), 10);
}

/// A resumed run keeps its resume point as its start (RFC 009, amended 2026-12-31; PR-77f): its
/// own records are read back by replay from there, before its first checkpoint of its own and
/// after it, and what lies before is out of range at every moment, never "not now".
#[test]
fn a_resumed_run_reads_its_own_records_back_from_its_resume_point() {
    let s = shipped::ospf_lab();
    let mut a = start(&s, every_record());
    a.advance(Advance::ToTick(2_000));
    assert!(a.request_checkpoint() || a.advance(Advance::OneInstant) > 0);
    let kept = a.kept().last().unwrap().checkpoint().clone();
    let at = kept.kernel.trace.records;
    a.run_to_end();
    // The interval is counted from the run's beginning: the resumed run takes its first
    // checkpoint some way past the resume point.
    let options = Options {
        checkpoint_interval: kept.kernel.handled + 200,
        ..since_checkpoint()
    };
    let mut b = Run::from_checkpoint(
        host::engine(),
        host::admission(),
        &mut FixedPlatform::default(),
        &host::domains(),
        s.manifest(),
        &s.modules(),
        &kept,
        options,
    )
    .unwrap();
    for (what, until) in [("no checkpoint of its own", 100), ("past its first", 400)] {
        while b.kernel().handled() < kept.kernel.handled + until {
            assert!(b.advance(Advance::OneInstant) > 0);
        }
        while !b.kernel().at_boundary() {
            b.advance(Advance::OneEvent);
        }
        let so_far = b.kernel().trace.records() as usize;
        let all = a.records().unwrap()[..so_far].to_vec();
        if until == 400 {
            assert!(first_held(&b) > at, "the Host let the first go");
        }
        check_windows(&mut b, &all, at, what);
        mid_instant(&mut b);
        let so_far = b.kernel().trace.records() as usize;
        let all = a.records().unwrap()[..so_far].to_vec();
        check_windows(&mut b, &all, at, &format!("{what}, mid-instant"));
    }
}

/// An export's trace is the whole run's or none: a branch whose Host no longer holds the parent's
/// records cannot make them again.
#[test]
fn a_branch_that_cannot_read_its_first_records_exports_no_trace() {
    let s = shipped::ospf_lab();
    let mut r = start(&s, since_checkpoint());
    r.advance(Advance::ToTick(2_000));
    r.branch(&mut FixedPlatform::default()).unwrap();
    r.advance(Advance::ToTick(4_000));
    assert!(first_held(&r) > 0);
    assert_eq!(r.full_trace(), None);
}

type C = Controller<florn_engine_wasmtime::WasmtimeEngine>;

fn send(c: &mut C, m: Message) -> Vec<Message> {
    c.handle(Envelope::new(m))
}

fn refusals(replies: &[Message]) -> Vec<&Notification> {
    assert!(
        !replies
            .iter()
            .any(|m| matches!(m, Message::Answer(Answer::TraceWindow(_)))),
        "a refusal stands in the answer's place: {replies:?}"
    );
    replies
        .iter()
        .filter_map(|m| match m {
            Message::Notification(n) if n.code.starts_with("control.") => Some(n),
            _ => None,
        })
        .collect()
}

#[test]
fn over_the_control_interface_a_refusal_says_why_in_the_catalogues_codes() {
    let s = shipped::ospf_lab();
    let mut c = Controller::new(
        host::engine(),
        Admission::default(),
        Box::new(FixedPlatform::default()),
        host::domains(),
        since_checkpoint(),
    );
    send(
        &mut c,
        Message::Command(Command::LoadScenario {
            bytes: s.text(&s.hashes()).into_bytes(),
        }),
    );
    for bytes in s.modules().into_values() {
        send(&mut c, Message::Command(Command::LoadModule { bytes }));
    }
    send(
        &mut c,
        Message::Command(Command::NewRun {
            seed: SeedChoice::Given(s.seed),
            residency: florn_control::Residency::Resident,
        }),
    );
    let advance = |c: &mut C, unit| send(c, Message::Command(Command::Advance { unit }));
    let ask = |c: &mut C| send(c, Message::Query(Query::TraceWindow { from: 0, count: 10 }));
    advance(&mut c, Unit::ToTick(2_000));
    let answered = ask(&mut c);
    assert!(
        matches!(&answered[..], [Message::Answer(Answer::TraceWindow(w))] if w.len() == 10),
        "{answered:?}"
    );
    // One event at a time until the Host stands within an instant.
    let said = (0..50)
        .find_map(|_| {
            advance(&mut c, Unit::OneEvent);
            let replies = ask(&mut c);
            refusals(&replies_or_empty(&replies))
                .first()
                .map(|n| (*n).clone())
        })
        .expect("a step stops within an instant");
    said.check().unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(said.code, "control.not-now");
    assert_eq!(
        said.params,
        [
            ("command".to_string(), Value::Name("trace-window".into())),
            ("state".to_string(), Value::Enum("paused".into())),
        ]
    );
    advance(&mut c, Unit::OneInstant);
    send(&mut c, Message::Command(Command::Branch));
    let replies = ask(&mut c);
    let said = refusals(&replies);
    assert_eq!(said.len(), 1, "{replies:?}");
    said[0].check().unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(said[0].code, "control.invalid");
    assert_eq!(
        said[0].params,
        [
            ("command".to_string(), Value::Name("trace-window".into())),
            ("reason".to_string(), Value::Enum("out-of-range".into())),
            ("field".to_string(), Value::Text("from".into())),
        ]
    );
}

/// The replies when they are not an answer, else none.
fn replies_or_empty(replies: &[Message]) -> Vec<Message> {
    if replies
        .iter()
        .any(|m| matches!(m, Message::Answer(Answer::TraceWindow(_))))
    {
        Vec::new()
    } else {
        replies.to_vec()
    }
}
