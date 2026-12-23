//! The order and the numbers of interventions (RFC 001 rules 35, 36 and 40; PR-62a): by instant,
//! and at one instant by the order requested; the number is the place in that order, whatever
//! order they were asked in, so that a run record replays and a move back leaves the numbers of
//! what it keeps.
use florn_conformance::host::{self, options};
use florn_conformance::scenario::Scenario;
use florn_conformance::shipped;
use florn_host::identity::RunToml;
use florn_host::run::sha256_hex;
use florn_host::{Advance, Checkpoint, Options, Run};
use florn_kernel::trace::Comparison;
use florn_kernel::{EventKind, Record};
use florn_model::canonical::{Encoder, hex};
use florn_model::manifest::{DomainMap, DomainValue};
use florn_platform::FixedPlatform;

type Host = florn_conformance::host::Host;

fn kept() -> Options {
    Options {
        checkpoint_interval: 0,
        keep_records: true,
        ..options()
    }
}

fn scenario() -> Scenario {
    shipped::dv_triangle(100)
}

fn start_at(tick: u64) -> Host {
    let mut r = host::try_start(&scenario(), kept()).unwrap();
    r.advance(Advance::ToTick(tick));
    r
}

/// Ask for link 1001 up or down, at a later tick or at once.
fn link(r: &mut Host, at: Option<u64>, enabled: bool) {
    let mut m = DomainMap::new();
    m.insert("kind".into(), DomainValue::Text("link".into()));
    m.insert("enabled".into(), DomainValue::Boolean(enabled));
    let mut e = Encoder::default();
    florn_model::canonical::domain_map(&mut e, &m);
    r.intervene_map(at, 1001, &e.finish()).unwrap();
}

fn ticks(r: &Host) -> Vec<u64> {
    r.kernel()
        .applied_interventions()
        .iter()
        .map(|i| i.instant.tick)
        .collect()
}

/// The numbers and ticks of the intervention records of the trace, in handling order.
fn handled(records: &[Record]) -> Vec<(u64, u64)> {
    records
        .iter()
        .filter_map(|r| match r {
            Record::Intervention { key, .. } => Some((key.seq, key.tick)),
            _ => None,
        })
        .collect()
}

fn numbers(r: &Host) -> Vec<(u64, u64)> {
    handled(r.records().expect("records kept"))
}

fn replay(record: &RunToml) -> Comparison {
    replay_over(&scenario(), record)
}

fn replay_over(s: &Scenario, record: &RunToml) -> Comparison {
    let mut r = Run::replay(
        host::engine(),
        host::admission(),
        &mut FixedPlatform::default(),
        &host::domains(),
        s.manifest(),
        &s.modules(),
        record,
        kept(),
    )
    .unwrap();
    r.run_to_end();
    r.comparison().unwrap()
}

fn matches(record: &RunToml) {
    // Through its text, as an exported record travels.
    let read = RunToml::parse(&record.to_toml()).expect("the record's text");
    let c = replay(&read);
    assert!(matches!(c, Comparison::Matched { .. }), "{c:?}");
}

/// Link up asked for tick 1,500 from tick 100, then link down at once from tick 500.
fn later_then_sooner() -> Host {
    let mut r = start_at(100);
    link(&mut r, Some(1_500), true);
    r.advance(Advance::ToTick(500));
    link(&mut r, None, false);
    r
}

#[test]
fn a_record_whose_requests_were_not_in_the_order_of_their_instants_replays() {
    let mut r = later_then_sooner();
    r.run_to_end();
    let t = ticks(&r);
    assert!(t.len() == 2 && t[0] < 600 && t[1] == 1_500, "{t:?}");
    assert_eq!(numbers(&r), [(1, t[0]), (2, 1_500)]);
    matches(&r.run_toml());
}

#[test]
fn a_move_back_that_drops_the_one_requested_first_leaves_the_kept_one_its_number() {
    let mut only = start_at(500);
    link(&mut only, None, false);
    only.run_to_end();
    let mut r = later_then_sooner();
    r.advance(Advance::ToTick(2_200));
    r.go_back(1_000).unwrap();
    assert_eq!(ticks(&r).len(), 1);
    r.run_to_end();
    assert_eq!(numbers(&r), numbers(&only));
    assert_eq!(r.chain_hex(), only.chain_hex(), "as if never asked");
    matches(&r.run_toml());
}

#[test]
fn a_third_request_between_two_pending_ones_takes_its_place() {
    let mut r = start_at(100);
    link(&mut r, Some(1_500), false);
    link(&mut r, Some(1_700), false);
    r.advance(Advance::ToTick(300));
    link(&mut r, Some(1_600), true);
    r.run_to_end();
    assert_eq!(ticks(&r), [1_500, 1_600, 1_700]);
    assert_eq!(numbers(&r), [(1, 1_500), (2, 1_600), (3, 1_700)]);
    matches(&r.run_toml());
}

#[test]
fn at_one_instant_the_order_requested_decides() {
    let mut r = start_at(100);
    link(&mut r, Some(1_500), true);
    r.advance(Advance::ToTick(300));
    link(&mut r, Some(1_500), false);
    // And one before both, which moves both along.
    link(&mut r, Some(1_200), true);
    r.run_to_end();
    assert_eq!(ticks(&r), [1_200, 1_500, 1_500]);
    assert_eq!(numbers(&r), [(1, 1_200), (2, 1_500), (3, 1_500)]);
    let last = r.kernel().applied_interventions()[2].content.clone();
    let up = r.kernel().applied_interventions()[1].content.clone();
    assert_ne!(last, up, "down was asked after up, and stays after it");
    matches(&r.run_toml());
}

/// A checkpoint that holds the later one as pending, taken before the sooner one was asked.
fn with_checkpoint_between() -> Host {
    let mut r = start_at(100);
    link(&mut r, Some(1_500), true);
    r.advance(Advance::ToTick(300));
    assert!(r.request_checkpoint());
    r.advance(Advance::ToTick(500));
    link(&mut r, None, false);
    r
}

#[test]
fn a_move_back_to_a_checkpoint_that_held_the_later_one_keeps_both_in_their_places() {
    let mut never = with_checkpoint_between();
    never.run_to_end();
    let mut r = with_checkpoint_between();
    r.advance(Advance::ToTick(2_200));
    r.go_back(1_600).unwrap();
    assert_eq!(ticks(&r), ticks(&never));
    r.run_to_end();
    assert_eq!(numbers(&r), numbers(&never));
    assert_eq!(r.chain_hex(), never.chain_hex());
    matches(&r.run_toml());
}

#[test]
fn restoring_that_checkpoint_alone_undoes_both() {
    let mut r = with_checkpoint_between();
    r.advance(Advance::ToTick(2_200));
    let index = r.kept().len() - 1;
    assert!(index > 0, "the one asked for");
    r.restore_kept(index).unwrap();
    assert_eq!(ticks(&r), [] as [u64; 0], "both are after its instant");
}

#[test]
fn a_record_replays_through_a_move_back_inside_the_replay() {
    let mut r = later_then_sooner();
    r.run_to_end();
    let record = r.run_toml();
    let s = scenario();
    let mut again = Run::replay(
        host::engine(),
        host::admission(),
        &mut FixedPlatform::default(),
        &host::domains(),
        s.manifest(),
        &s.modules(),
        &record,
        kept(),
    )
    .unwrap();
    // Past the sooner one and before the later one, which is still to come.
    again.advance(Advance::ToTick(900));
    again.go_back(200).unwrap();
    again.run_to_end();
    assert!(matches!(
        again.comparison().unwrap(),
        Comparison::Matched { .. }
    ));
}

/// RFC 009 rule 8: what was undone has left the inputs; no checkpoint taken while it was pending
/// brings it back.
#[test]
fn what_a_move_back_undid_does_not_come_back_from_a_checkpoint() {
    let mut plain = start_at(500);
    plain.run_to_end();
    let mut r = start_at(100);
    link(&mut r, Some(1_500), false);
    r.advance(Advance::ToTick(300));
    assert!(r.request_checkpoint());
    r.advance(Advance::ToTick(2_200));
    r.go_back(1_000).unwrap();
    assert_eq!(ticks(&r), [] as [u64; 0], "undone");
    r.advance(Advance::ToTick(2_200));
    r.go_back(1_800).unwrap();
    assert_eq!(ticks(&r), [] as [u64; 0], "and it stays undone");
    r.run_to_end();
    assert_eq!(r.chain_hex(), plain.chain_hex());
}

/// A record 0.4.1 wrote, its two requests in the order of their instants: the records that
/// replayed before the rule keep their numbers and their digests. It names its module by its
/// bytes, so it is replayed over the module it was made with, kept beside the record
/// (`records/dv-triangle-0.4.1.distance_vector.wasm`, the bytes 0.4.1 shipped; release 0.5.0
/// regenerated the shipped modules, so the committed ones are no longer those): a guest built
/// from source need not have the same bytes on another machine (RFC 002 rule 1).
#[test]
fn a_record_of_0_4_1_replays() {
    let record = RunToml::parse(include_str!("records/dv-triangle-0.4.1.toml")).expect("0.4.1's");
    assert_eq!(record.environment.florn_version, "0.4.1");
    assert_eq!(record.inputs.interventions.len(), 2);
    let s = scenario().shipped().module(
        "distance_vector",
        include_bytes!("records/dv-triangle-0.4.1.distance_vector.wasm").to_vec(),
    );
    let modules = s.modules();
    for m in &record.inputs.modules {
        assert_eq!(
            sha256_hex(&modules[&m.name]),
            hex(&m.source_sha256),
            "scenarios/modules/{}.wasm is not the module the record was made with",
            m.name
        );
    }
    let c = replay_over(&s, &record);
    assert!(matches!(c, Comparison::Matched { .. }), "{c:?}");
}

/// Nor from an older checkpoint than the one the move restored, which a move can start from once
/// the budget has dropped that one (rule 3).
#[test]
fn nor_from_an_older_checkpoint_once_the_budget_has_dropped_the_one_restored() {
    let mut plain = start_at(500);
    plain.run_to_end();
    let tight = Options {
        checkpoint_memory: 1,
        ..kept()
    };
    let mut r = host::try_start(&scenario(), tight).unwrap();
    r.advance(Advance::ToTick(100));
    link(&mut r, Some(1_500), false);
    for tick in [200, 300] {
        r.advance(Advance::ToTick(tick));
        assert!(r.request_checkpoint());
    }
    r.advance(Advance::ToTick(2_200));
    r.go_back(1_000).unwrap();
    // Eight more, all after the tick the next move asks for.
    for n in 0..8 {
        r.advance(Advance::ToTick(2_000 + n * 100));
        assert!(r.request_checkpoint());
    }
    let instants: Vec<u64> = r.kept().iter().map(|k| k.instant.tick).collect();
    assert!(instants[1] < 250 && instants[2] > 1_800, "{instants:?}");
    r.go_back(1_800).unwrap();
    assert_eq!(ticks(&r), [] as [u64; 0]);
    r.run_to_end();
    assert_eq!(r.chain_hex(), plain.chain_hex());
}

/// A replay's recorded interventions are its inputs from the start, so they were requested
/// before any asked of the replay: a new one at a recorded one's instant goes after it.
#[test]
fn a_request_during_a_replay_goes_after_the_recorded_one_at_its_instant() {
    let mut r = start_at(100);
    link(&mut r, Some(1_500), true);
    r.run_to_end();
    let record = r.run_toml();
    let s = scenario();
    let mut again = Run::replay(
        host::engine(),
        host::admission(),
        &mut FixedPlatform::default(),
        &host::domains(),
        s.manifest(),
        &s.modules(),
        &record,
        kept(),
    )
    .unwrap();
    again.advance(Advance::ToTick(300));
    link(&mut again, Some(1_500), false);
    again.run_to_end();
    let applied = again.kernel().applied_interventions();
    assert_eq!(ticks(&again), [1_500, 1_500]);
    assert_eq!(
        applied[0], record.inputs.interventions[0],
        "the record's first"
    );
    assert_ne!(applied[1].content, applied[0].content);
    matches(&again.run_toml());
}

/// What 0.4.x could export: pending interventions held, and numbered, in the order requested.
/// Here one is already handled, then one asked for tick 1,700, then two for tick 1,500.
#[test]
fn a_checkpoint_of_0_4_x_holding_a_later_request_first_restores_in_the_order_of_the_instants() {
    let mut r = start_at(100);
    link(&mut r, None, true);
    link(&mut r, Some(1_700), true);
    link(&mut r, Some(1_500), false);
    link(&mut r, Some(1_500), true);
    r.advance(Advance::ToTick(300));
    let mut c = r.checkpoint().unwrap();
    let in_order = c.kernel.applied_interventions.clone();
    // As 0.4.x held and numbered them: by request.
    c.kernel.applied_interventions[1..].rotate_right(1);
    for e in &mut c.kernel.queue {
        if matches!(e.kind, EventKind::Intervention { .. }) {
            e.key.seq = if e.key.seq == 4 { 2 } else { e.key.seq + 1 };
        }
    }
    let c = Checkpoint::decode_file(&c.encode(), u64::MAX).expect("the same format");
    assert_eq!(c.kernel.applied_interventions[1].instant.tick, 1_700);
    let s = scenario();
    let mut restored = Run::from_checkpoint(
        host::engine(),
        host::admission(),
        &mut FixedPlatform::default(),
        &host::domains(),
        s.manifest(),
        &s.modules(),
        &c,
        kept(),
    )
    .unwrap();
    assert_eq!(restored.kernel().applied_interventions(), &in_order[..]);
    restored.run_to_end();
    // The records from the checkpoint on: the three that were pending.
    assert_eq!(numbers(&restored), [(2, 1_500), (3, 1_500), (4, 1_700)]);
    matches(&restored.run_toml());
}
