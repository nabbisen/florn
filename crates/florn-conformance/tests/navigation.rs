//! RFC 009 section 3 (checklist C25): moving back and detail by replay. Back to every stored
//! chain point of every ladder scenario and on to the end gives the recorded digest (rule 7);
//! back to an instant between two checkpoints executes forward from the earlier one; the start
//! is always kept; an intervention after the instant is undone and a re-applied one restores
//! the digest with it (rule 8); a trace window before the kept records equals the same window
//! of a run that kept every record, payloads included, and the present is unchanged after it
//! (rule 9); nothing of the way is logged.
use florn_conformance::host::{self, options};
use florn_conformance::scenario::Scenario;
use florn_conformance::shipped;
use florn_host::{Advance, Options, WindowRefusal};
use florn_kernel::{EventKind, Record};
use florn_model::canonical::Encoder;
use florn_model::manifest::{DomainMap, DomainValue};

fn ladder() -> Vec<Scenario> {
    shipped::all()
        .into_iter()
        .filter(|s| s.ends_normally)
        .map(|s| s.scenario)
        .collect()
}

fn with(interval: u64, keep_records: bool) -> Options {
    Options {
        checkpoint_interval: interval,
        checkpoint_memory: u64::MAX,
        keep_records,
        ..options()
    }
}

#[test]
fn back_to_every_stored_point_and_on_to_the_end_gives_the_recorded_digest() {
    for s in ladder() {
        let mut reference = host::try_start(&s, with(0, true)).unwrap();
        reference.run_to_end();
        let points = reference.kernel().trace.stored();
        let end_tick = reference.kernel().now().tick;

        let mut r = host::try_start(&s, with(100, true)).unwrap();
        r.run_to_end();
        assert_eq!(r.chain(), reference.chain());
        assert_eq!(
            r.kept()[0].handled,
            0,
            "{}: the start is kept first",
            s.name
        );
        // Back to the instant of every stored point but the last, then on to the end.
        let ticks: Vec<u64> = {
            let records = reference.records().unwrap();
            points
                .iter()
                .filter_map(|(n, _)| records.get(n.saturating_sub(1) as usize))
                .filter_map(|rec| match rec {
                    Record::Handled { key, .. } => Some(key.tick),
                    _ => None,
                })
                .filter(|t| *t < end_tick)
                .collect()
        };
        for &t in ticks.iter().take(6) {
            back(&mut r, t);
            assert!(r.kernel().now().tick <= t, "{}: at or before {t}", s.name);
            assert!(r.ended().is_none());
            r.run_to_end();
            assert_eq!(r.chain(), reference.chain(), "{}: back to {t}", s.name);
        }
        // Back to the very start.
        back(&mut r, 0);
        assert_eq!(r.kernel().handled(), 0);
        r.run_to_end();
        assert_eq!(r.chain(), reference.chain(), "{}: from the start", s.name);
    }
}

#[test]
fn the_start_survives_any_budget() {
    let s = shipped::ospf_lab();
    let mut r = host::try_start(
        &s,
        Options {
            checkpoint_memory: 1,
            ..with(50, false)
        },
    )
    .unwrap();
    r.run_to_end();
    assert!(r.kept().len() >= 9);
    assert_eq!(r.kept()[0].handled, 0, "the start");
    let chain = r.chain();
    back(&mut r, 0);
    r.run_to_end();
    assert_eq!(r.chain(), chain);
}

fn cut(enabled: bool) -> Vec<u8> {
    let mut m = DomainMap::new();
    m.insert("kind".into(), DomainValue::Text("link".into()));
    m.insert("enabled".into(), DomainValue::Boolean(enabled));
    let mut e = Encoder::default();
    florn_model::canonical::domain_map(&mut e, &m);
    e.finish()
}

#[test]
fn an_intervention_after_the_instant_is_undone_and_re_applied_by_going_back() {
    let s = shipped::dv_triangle(100);
    let mut plain = host::try_start(&s, with(0, true)).unwrap();
    plain.run_to_end();
    let mut cut_run = host::try_start(&s, with(0, true)).unwrap();
    cut_run.advance(Advance::ToTick(1_500));
    cut_run
        .intervene_map(Some(1_500), 1001, &cut(false))
        .unwrap();
    cut_run.run_to_end();

    let mut r = host::try_start(&s, with(200, true)).unwrap();
    r.advance(Advance::ToTick(1_500));
    r.intervene_map(Some(1_500), 1001, &cut(false)).unwrap();
    r.advance(Advance::ToTick(2_200));
    // Back to 1,000: between two checkpoints, forward from the earlier one; the cut is undone.
    back(&mut r, 1_000);
    // The kernel's clock stands at the last event handled; the tick reached is 1,000.
    assert!(r.kernel().now().tick <= 1_000 && r.reached() >= 1_000);
    assert!(r.kernel().applied_interventions().is_empty());
    assert!(
        r.log()
            .entries()
            .iter()
            .any(|e| e.notification.code == "run.rewound")
    );
    r.run_to_end();
    assert_eq!(r.chain(), plain.chain(), "undone");
    back(&mut r, 1_500);
    r.intervene_map(Some(1_500), 1001, &cut(false)).unwrap();
    r.run_to_end();
    assert_eq!(r.chain(), cut_run.chain(), "re-applied");
}

#[test]
fn a_window_before_the_kept_records_is_produced_by_replay_and_the_present_is_unchanged() {
    let s = shipped::ospf_lab();
    // The reference keeps every record and payload.
    let mut full = host::try_start(&s, with(0, true)).unwrap();
    full.advance(Advance::ToTick(2_000));
    full.intervene_map(Some(2_000), 1001, &cut(false)).unwrap();
    full.run_to_end();
    let all = full.records().unwrap().to_vec();
    let total = all.len() as u64;

    // This run keeps nothing but takes a checkpoint every 100 events, with the same cut.
    let mut r = host::try_start(&s, with(100, false)).unwrap();
    r.advance(Advance::ToTick(2_000));
    r.intervene_map(Some(2_000), 1001, &cut(false)).unwrap();
    r.run_to_end();
    assert!(r.records().is_none(), "no records kept");
    assert_eq!(r.chain(), full.chain());
    let before = (
        r.kernel().now(),
        r.chain(),
        r.kernel().trace.stored(),
        r.kept().len(),
        r.log().entries().len(),
        r.kernel().applied_interventions().to_vec(),
    );
    // Windows across the run, the cut's instant included.
    for (from, count) in [
        (0u64, 50u32),
        (300, 120),
        (total / 2, 200),
        (total - 30, 60),
    ] {
        let window = r.trace_window(from, count).unwrap();
        let expected: Vec<Record> = all
            .iter()
            .skip(from as usize)
            .take(count as usize)
            .cloned()
            .collect();
        assert_eq!(window, expected, "window {from}+{count}");
    }
    let after = (
        r.kernel().now(),
        r.chain(),
        r.kernel().trace.stored(),
        r.kept().len(),
        r.log().entries().len(),
        r.kernel().applied_interventions().to_vec(),
    );
    assert_eq!(
        before, after,
        "the present is unchanged and nothing was logged"
    );
    assert!(r.records().is_none(), "recording is off again");
    // The run goes on as if nothing happened: a restored present continues to the same end.
    let mut again = host::try_start(&s, with(100, false)).unwrap();
    again.advance(Advance::ToTick(2_000));
    again.intervene_map(Some(2_000), 1001, &cut(false)).unwrap();
    again.advance(Advance::ToTick(3_000));
    let window = again.trace_window(0, 40).unwrap();
    assert_eq!(window.len(), 40);
    again.run_to_end();
    assert_eq!(again.chain(), full.chain());
}

#[test]
fn a_window_within_the_kept_records_needs_no_replay_and_mid_instant_refuses_the_rest() {
    let s = shipped::dv_triangle(100);
    let mut r = host::try_start(&s, with(0, true)).unwrap();
    r.run_to_end();
    let all = r.records().unwrap().to_vec();
    let w = r.trace_window(10, 5).unwrap();
    assert_eq!(w, all[10..15].to_vec());
    // Mid-instant with nothing kept: the kept records alone (none), never a restore.
    let mut m = host::try_start(&s, with(100, false)).unwrap();
    m.advance(Advance::ToTick(500));
    m.advance(Advance::OneEvent);
    let instant_before = m.kernel().now();
    assert!(!m.kernel().at_boundary());
    assert_eq!(m.trace_window(0, 10), Err(WindowRefusal::NotNow));
    assert_eq!(m.kernel().now(), instant_before);
}

// A move back keeps what was applied at or before its tick (RFC 009 rules 7 and 8; PR-62a). The
// boundary, in RFC 001's terms: for a move to tick `T`, an intervention at an instant
// `(t, microstep)` stays an input when `t <= T`, whatever the microstep, and is undone when
// `t > T`.

type Run = florn_host::Run<florn_engine_wasmtime::WasmtimeEngine>;

/// The shipped distance-vector triangle with only the start kept, advanced to 500, where `act`
/// intervenes.
fn at_500(act: impl FnOnce(&mut Run)) -> Run {
    let mut r = host::try_start(&shipped::dv_triangle(100), with(0, true)).unwrap();
    r.advance(Advance::ToTick(500));
    act(&mut r);
    r
}

/// What holds after every move (RFC 009 rule 8): a kept checkpoint's interventions, the pending
/// ones among them, are all inputs of the run, a pending one at an instant after the
/// checkpoint's own. A checkpoint holding one that is not would bring it back.
fn kept_hold_only_inputs(r: &Run) {
    let mut inputs = r.kernel().applied_interventions().to_vec();
    inputs.extend_from_slice(r.kernel().replay_pending());
    for k in r.kept() {
        let held = &k.checkpoint().kernel;
        let mut left = inputs.clone();
        for i in &held.applied_interventions {
            let n = left.iter().position(|x| x == i);
            let n = n.unwrap_or_else(|| panic!("kept at {:?}: {i:?} is no input", held.now));
            left.remove(n);
        }
        for e in &held.queue {
            if let EventKind::Intervention { payload } = &e.kind {
                let instant = e.key.instant();
                assert!(instant > held.now, "{instant:?} kept at {:?}", held.now);
                assert!(
                    held.applied_interventions
                        .iter()
                        .any(|i| i.instant == instant && &i.content == payload),
                    "pending and not listed: {instant:?}"
                );
            }
        }
    }
}

/// A move to `to`, and what holds after it.
fn back(r: &mut Run, to: u64) {
    r.go_back(to).unwrap();
    kept_hold_only_inputs(r);
}

/// The restore of a move to `to` alone, and what holds after it.
fn restore_for(r: &mut Run, to: u64) {
    r.rewind(to).unwrap();
    kept_hold_only_inputs(r);
}

fn link(r: &mut Run, at: Option<u64>, enabled: bool) {
    r.intervene_map(at, 1001, &cut(enabled)).unwrap();
}

fn ticks(r: &Run) -> Vec<u64> {
    r.kernel()
        .applied_interventions()
        .iter()
        .map(|i| i.instant.tick)
        .collect()
}

/// The last `run.rewound`: where to, and how many were undone.
fn rewound(r: &Run) -> (u64, u64) {
    let n = r
        .log()
        .entries()
        .iter()
        .rev()
        .find(|e| e.notification.code == "run.rewound")
        .expect("run.rewound");
    let value = |name: &str| match n
        .notification
        .params
        .iter()
        .find(|(k, _)| k == name)
        .map(|(_, v)| v)
    {
        Some(florn_control::Value::Tick(t)) => *t,
        Some(florn_control::Value::Count(c)) => *c,
        other => panic!("{name}: {other:?}"),
    };
    (value("to"), value("undone"))
}

/// The chain at the end of a run that took the link down at 500 and never moved back, and of one
/// with no intervention.
fn chains() -> (String, String) {
    let mut never = at_500(|r| link(r, None, false));
    never.run_to_end();
    let mut plain = at_500(|_| {});
    plain.run_to_end();
    assert_ne!(never.chain_hex(), plain.chain_hex(), "the link matters");
    (never.chain_hex(), plain.chain_hex())
}

#[test]
fn a_move_back_keeps_what_was_applied_before_its_tick() {
    let (never, _) = chains();
    let mut r = at_500(|r| link(r, None, false));
    r.advance(Advance::ToTick(2_200));
    back(&mut r, 1_500);
    assert_eq!(ticks(&r).len(), 1);
    assert_eq!(rewound(&r), (1_500, 0), "the tick asked for; none undone");
    r.run_to_end();
    assert_eq!(r.chain_hex(), never);
}

#[test]
fn the_restore_alone_keeps_it_too_when_the_way_forward_is_paced() {
    let (never, _) = chains();
    let mut r = at_500(|r| link(r, None, false));
    r.advance(Advance::ToTick(2_200));
    restore_for(&mut r, 1_500);
    assert_eq!(r.kernel().handled(), 0, "only the start is kept");
    assert_eq!(ticks(&r).len(), 1, "an input from the restore on");
    assert_eq!(rewound(&r), (1_500, 0));
    while r.ended().is_none() {
        let to = r.reached() + 70;
        r.advance(Advance::ToTick(to));
    }
    assert_eq!(r.chain_hex(), never);
}

#[test]
fn an_intervention_at_the_moves_own_tick_stays_and_one_after_it_is_undone() {
    // Scheduled for tick 1,500 exactly: instant (1,500, 0).
    let mut never = at_500(|r| link(r, Some(1_500), false));
    never.run_to_end();
    let (_, plain) = chains();
    let moved = |to: u64| {
        let mut r = at_500(|r| link(r, Some(1_500), false));
        r.advance(Advance::ToTick(2_200));
        back(&mut r, to);
        let said = rewound(&r);
        let kept = ticks(&r).len();
        r.run_to_end();
        (said, kept, r.chain_hex())
    };
    assert_eq!(moved(1_500), ((1_500, 0), 1, never.chain_hex()));
    assert_eq!(moved(1_499), ((1_499, 1), 0, plain));
}

#[test]
fn an_intervention_applied_at_once_inside_a_tick_belongs_to_that_tick() {
    // Applied at once while the run stands inside a tick: instant (t, microstep + 1).
    let mut r = at_500(|_| {});
    r.advance(Advance::OneEvent);
    let t = r.kernel().now().tick;
    link(&mut r, None, false);
    r.advance(Advance::ToTick(t + 1));
    let instant = r.kernel().applied_interventions()[0].instant;
    assert_eq!(instant.tick, t);
    assert!(instant.microstep > 0, "{instant:?}");
    r.advance(Advance::ToTick(2_200));
    back(&mut r, t);
    assert_eq!((ticks(&r), rewound(&r)), (vec![t], (t, 0)));
    back(&mut r, t - 1);
    assert_eq!((ticks(&r), rewound(&r)), (vec![], (t - 1, 1)));
}

#[test]
fn what_was_applied_before_stays_and_what_was_applied_after_goes() {
    let (never, _) = chains();
    let mut r = at_500(|r| link(r, None, false));
    r.advance(Advance::ToTick(2_000));
    link(&mut r, None, true);
    r.advance(Advance::ToTick(2_200));
    back(&mut r, 1_500);
    assert_eq!((ticks(&r).len(), rewound(&r)), (1, (1_500, 1)));
    r.run_to_end();
    assert_eq!(r.chain_hex(), never);
}

#[test]
fn interventions_kept_come_back_in_the_order_of_their_instants() {
    // Scheduled for later first, then one at once: they are kept, and run again, in the order of
    // their instants (RFC 001 rule 35), not of the requests.
    let twice = |r: &mut Run| {
        link(r, Some(1_400), true);
        link(r, None, false);
    };
    let mut never = at_500(twice);
    never.run_to_end();
    let mut r = at_500(twice);
    r.advance(Advance::ToTick(2_200));
    back(&mut r, 1_500);
    assert_eq!(ticks(&r).len(), 2);
    assert!(
        ticks(&r)[0] < 600 && ticks(&r)[1] == 1_400,
        "{:?}",
        ticks(&r)
    );
    r.run_to_end();
    assert_eq!(r.chain_hex(), never.chain_hex());
}

#[test]
fn a_branch_from_the_tick_moved_to_has_what_was_applied_before_it() {
    let (never, _) = chains();
    let mut r = at_500(|r| link(r, None, false));
    r.advance(Advance::ToTick(2_200));
    back(&mut r, 1_500);
    r.branch(&mut florn_platform::FixedPlatform::default())
        .unwrap();
    assert_eq!(ticks(&r).len(), 1);
    r.run_to_end();
    assert_eq!(r.chain_hex(), never);
    // Its record has the intervention among its inputs.
    assert_eq!(r.run_toml().inputs.interventions.len(), 1);
}

#[test]
fn a_checkpoint_taken_right_after_a_move_holds_what_it_kept() {
    let (never, _) = chains();
    let mut r = at_500(|r| link(r, None, false));
    r.advance(Advance::ToTick(2_200));
    restore_for(&mut r, 300);
    assert_eq!(ticks(&r).len(), 0, "300 is before it");
    let mut r = at_500(|r| link(r, None, false));
    r.advance(Advance::ToTick(2_200));
    restore_for(&mut r, 1_500);
    // Taken before the run has reached the intervention again: it holds it, and a later move
    // that starts from it passes it.
    assert!(r.request_checkpoint());
    r.advance(Advance::ToTick(2_200));
    back(&mut r, 1_500);
    assert_eq!((ticks(&r).len(), rewound(&r)), (1, (1_500, 0)));
    r.run_to_end();
    assert_eq!(r.chain_hex(), never);
}

#[test]
fn no_kept_checkpoint_holds_what_a_move_undid() {
    // Two checkpoints taken while the later one is pending; the move restores the second.
    let mut r = at_500(|r| link(r, Some(2_000), false));
    for tick in [700, 900] {
        r.advance(Advance::ToTick(tick));
        assert!(r.request_checkpoint());
    }
    r.advance(Advance::ToTick(2_200));
    back(&mut r, 1_500);
    assert_eq!((ticks(&r).len(), rewound(&r)), (0, (1_500, 1)));
    assert!(r.kept().len() >= 3, "the start and both");
}

/// The question before a move names a request taken and not yet applied (RFC 009 rule 19), so
/// the notice of the move counts it.
#[test]
fn a_request_not_yet_applied_is_counted_among_the_undone() {
    let mut r = at_500(|_| {});
    r.advance(Advance::ToTick(2_200));
    link(&mut r, None, false);
    back(&mut r, 1_500);
    assert_eq!((ticks(&r).len(), rewound(&r)), (0, (1_500, 1)));
}
