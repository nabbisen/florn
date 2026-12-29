//! The market of a run as the view model gathers it: the venue's identity, the bar span, the bar in
//! progress from the inspection, and the timeline's default when the scenario declares the market.
use super::*;
use crate::market::tests::*;
use florn_control::message::{ActorSummary, ScenarioSummary};
use florn_control::{Answer, Message};

fn actor(id: u32, name: &str, builtin: Option<&str>) -> ActorSummary {
    ActorSummary {
        id,
        name: name.into(),
        module: builtin.is_none().then(|| name.into()),
        class: "default".into(),
        ports: Vec::new(),
        config: Vec::new(),
        builtin: builtin.map(Into::into),
    }
}

fn scenario(bar_span: Option<&str>) -> ScenarioSummary {
    ScenarioSummary {
        name: "market".into(),
        sha256: String::new(),
        tick: "1ns".into(),
        end: 10_000,
        tie: "by-identity".into(),
        seed: 1,
        actors: vec![
            actor(4, "venue", Some("market/venue")),
            actor(2, "maker", None),
        ],
        connections: Vec::new(),
        modules: Vec::new(),
        missing_modules: Vec::new(),
        domains: vec!["core".into(), "market".into()],
        changes: Vec::new(),
        classes: Vec::new(),
        limits: Vec::new(),
        tables: bar_span
            .map(|s| {
                vec![(
                    "market".into(),
                    format!("instrument = \"X\"\nbar-span = \"{s}\"\n"),
                )]
            })
            .unwrap_or_default(),
        views: String::new(),
    }
}

fn loaded(bar_span: Option<&str>) -> ViewModel {
    let mut vm = ViewModel::new();
    vm.apply(&Message::Answer(Answer::Scenario(Some(scenario(bar_span)))));
    vm
}

#[test]
fn the_bar_span_is_the_market_tables_in_ticks_and_one_second_when_it_has_none() {
    // The tick is a nanosecond: 250 ns are 250 ticks, the default of 1 s is a billion.
    assert_eq!(loaded(Some("250ns")).market().unwrap().span, 250);
    assert_eq!(loaded(Some("2us")).market().unwrap().span, 2_000);
    assert_eq!(loaded(None).market().unwrap().span, 1_000_000_000);
    // A span that is not a time is the default's, never zero (the scenario would not load).
    assert_eq!(
        loaded(Some("garbage")).market().unwrap().span,
        1_000_000_000
    );
}

#[test]
fn a_scenario_without_a_venue_has_no_market() {
    let mut s = scenario(None);
    s.actors.retain(|a| a.builtin.is_none());
    let mut vm = ViewModel::new();
    vm.apply(&Message::Answer(Answer::Scenario(Some(s))));
    assert!(vm.market().is_none());
    assert_eq!(vm.venue(), None);
}

#[test]
fn before_the_venue_has_answered_the_market_is_empty_and_has_no_instrument() {
    let m = loaded(None).market().unwrap();
    assert_eq!(m.venue, 4);
    assert!(m.bars.is_empty() && m.ladder.is_empty() && m.instrument.is_none());
    assert_eq!(m.last_price, None);
}

#[test]
fn the_venues_inspection_gives_the_ladder_the_instrument_the_last_price_and_the_bar_in_progress() {
    let mut vm = loaded(Some("10ns"));
    let cols = ["price", "quantity", "orders"];
    let inspection = venue(vec![
        text_field("trading", "open"),
        amount_field("last-price", money(10_050)),
        table("bids", &cols, vec![level(10_040, 3, 1)]),
        table("asks", &cols, vec![level(10_060, 2, 1)]),
        table(
            "bar",
            &["start", "open", "high", "low", "close", "volume", "trades"],
            vec![vec![
                count(40),
                count(10_000),
                count(10_050),
                count(9_990),
                count(10_050),
                count(5),
                count(3),
            ]],
        ),
    ]);
    vm.apply(&Message::Answer(Answer::Inspection(Some(inspection))));
    let m = vm.market().unwrap();
    assert_eq!(m.last_price, Some(10_050));
    assert_eq!(
        m.instrument.as_ref().map(|i| i.currency.as_str()),
        Some("CR")
    );
    assert_eq!(m.ladder.spread, Some(20));
    assert_eq!(m.bars.len(), 1);
    assert!(m.bars[0].in_progress);
    assert_eq!((m.bars[0].start, m.bars[0].end), (40, 50));
}

#[test]
fn the_venue_is_what_a_market_run_inspects_and_the_scenarios_answer_asks_for_it() {
    use florn_control::Query;
    let mut vm = loaded(None);
    let asked: Vec<u32> = vm
        .take_outbox()
        .into_iter()
        .filter_map(|m| match m {
            Message::Query(Query::Inspect { id }) => Some(id),
            _ => None,
        })
        .collect();
    assert_eq!(asked, [4]);
    assert_eq!(vm.inspected(), [4]);
}

#[test]
fn a_market_runs_timeline_shows_what_happened_to_the_market_by_default() {
    let vm = loaded(None);
    assert_eq!(vm.timeline.filter, crate::market::filter::default_filter());
    // Another domain's run keeps the timeline's own default: every kind.
    let mut other = scenario(None);
    other.domains = vec!["core".into(), "circuit".into()];
    let mut vm = ViewModel::new();
    vm.apply(&Message::Answer(Answer::Scenario(Some(other))));
    assert!(vm.timeline.filter.kinds.is_empty());
}

/// A market run of `n` bars of 10 ticks, each reported at its end, as the display writes them: the
/// venue is the second actor in id order.
fn run_of(n: u64) -> ViewModel {
    use florn_control::display::Record;
    let mut vm = loaded(Some("10ns"));
    let mut records = Vec::new();
    for k in 1..=n {
        for index in 6..=11u8 {
            records.push(Record::Sample {
                index,
                actor: 1,
                value: 100.0 + (index as f32),
                tick: k * 10,
            });
        }
    }
    records.push(Record::Instant {
        tick: n * 10,
        run: 0,
        batch: 0,
    });
    vm.show(&records);
    ran_to(&mut vm, 2_000_000);
    vm
}

/// The run stands at `tick`, far from the scenario's end.
fn ran_to(vm: &mut ViewModel, tick: u64) {
    if let Some(s) = &mut vm.scenario {
        s.end = u64::MAX;
    }
    vm.run.state = florn_control::message::RunState::Paused;
    vm.run.now = Some(florn_control::At { tick, microstep: 0 });
}

#[test]
fn a_span_older_than_the_ring_is_not_a_span_with_no_trade() {
    // More bars than the ring holds: the oldest have gone, and a span before the oldest held
    // reads "not held", never "no trade" (RFC 017 rule 3).
    let n = crate::series::RING as u64 + 50;
    let vm = run_of(n);
    let m = vm.market().expect("a market");
    assert_eq!(
        m.bars.iter().filter(|b| !b.in_progress).count(),
        crate::series::RING
    );
    let oldest = m.bars[0].end;
    // The bars were reported at 10, 20, ...: the ring let go the first 50, the newest at 500.
    assert_eq!(m.held_from, Some(oldest - 10));
    let gone = m.reading(5).expect("a reading");
    assert!(
        gone.bar.is_none() && gone.not_held,
        "before what is held: {gone:?}"
    );
    let held = m.reading(oldest - 5).expect("a reading");
    assert!(
        held.bar.is_some() && !held.not_held,
        "the oldest held is a bar"
    );
    // A span with no trade among the held ones is what it says: there is none to find here, so a
    // run whose bars all fit the ring never says it does not hold one.
    let small = run_of(20).market().unwrap();
    assert_eq!(small.held_from, None);
    let early = small.reading(1_000_000).expect("a reading");
    assert!(early.bar.is_none() && !early.not_held);
}

#[test]
fn not_held_comes_before_incomplete() {
    let vm = run_of(crate::series::RING as u64 + 10);
    let mut m = vm.market().unwrap();
    m.incomplete_from = Some(0);
    let r = m.reading(5).expect("a reading");
    assert!(r.not_held && !r.incomplete);
}

/// The bars `from` to `to` of a span of 10 ticks, each reported at its end.
fn bars_between(from: u64, to: u64) -> Vec<florn_control::display::Record> {
    use florn_control::display::Record;
    let mut records = Vec::new();
    for k in from..=to {
        for index in 6..=11u8 {
            records.push(Record::Sample {
                index,
                actor: 1,
                value: 100.0 + (index as f32),
                tick: k * 10,
            });
        }
    }
    records
}

/// A model that has the run's checkpoints listed, then is told the run went back to `to`.
fn went_back(vm: &mut ViewModel, checkpoints: &[u64], to: u64) {
    use florn_control::message::CheckpointSummary;
    use florn_control::{At, Ends, Notification, Scope, Severity, Value};
    vm.apply(&Message::Answer(Answer::Checkpoints(
        checkpoints
            .iter()
            .enumerate()
            .map(|(i, t)| CheckpointSummary {
                index: i as u32,
                instant: At {
                    tick: *t,
                    microstep: 0,
                },
                records: 0,
                handled: 0,
                bytes: 0,
            })
            .collect(),
    )));
    vm.apply(&Message::Notification(
        Notification::new("run.rewound", Severity::Info, Scope::run(), Ends::Nothing)
            .with("to", Value::Tick(to))
            .with("undone", Value::Count(0)),
    ));
}

#[test]
fn a_go_back_replayed_from_the_start_leaves_the_empty_first_spans_as_no_trade() {
    // The first trade is late (the bar reported at 1,000), the run goes past the ring, and the
    // person goes back to before the ring's start: the replay from the start writes the samples
    // the ring had let go, and the empty spans before the first trade are "no trade" again, not
    // "older than the chart holds" (RFC 017 rule 3).
    let n = 100 + crate::series::RING as u64 + 50;
    let mut vm = loaded(Some("10ns"));
    vm.show(&bars_between(100, n));
    let late = vm.market().unwrap();
    assert!(late.held_from.is_some(), "the ring has let go bars");
    // The ring holds the bars from 1,510 on; the person goes back to 1,200, before them.
    went_back(&mut vm, &[0, 40_000], 1_200);
    // The display after the move is the replay from the start to the instant.
    vm.show(&bars_between(100, 119));
    ran_to(&mut vm, 1_200);
    let m = vm.market().unwrap();
    assert_eq!(m.held_from, None, "everything the ring let go is rewritten");
    let early = m.reading(5).expect("a reading");
    assert!(
        early.bar.is_none() && !early.not_held,
        "no trade: {early:?}"
    );
    assert!(m.reading(1_000).expect("a reading").bar.is_some());
}

#[test]
fn a_go_back_replayed_from_a_later_checkpoint_does_not_claim_what_it_did_not_write() {
    // The replay starts at the checkpoint at 1,100: the samples before it are not written, and
    // the ring had let go those up to 1,500: a span before the checkpoint is not held.
    let n = 100 + crate::series::RING as u64 + 50;
    let mut vm = loaded(Some("10ns"));
    vm.show(&bars_between(100, n));
    went_back(&mut vm, &[0, 1_100, 40_000], 1_200);
    vm.show(&bars_between(110, 119));
    ran_to(&mut vm, 1_200);
    let m = vm.market().unwrap();
    assert_eq!(m.held_from, Some(1_099));
    let before = m.reading(500).expect("a reading");
    assert!(before.bar.is_none() && before.not_held, "{before:?}");
    assert!(m.reading(1_105).expect("a reading").bar.is_some());
}

#[test]
fn a_go_back_that_leaves_the_ring_samples_keeps_what_was_let_go_before_them() {
    // The person goes back to a tick inside what the ring holds: the replay cannot write what
    // lies before the ring's oldest sample (it is not newer than what the series heard).
    let n = crate::series::RING as u64 + 400;
    let mut vm = loaded(Some("10ns"));
    vm.show(&bars_between(1, n));
    let before = vm.market().unwrap().held_from;
    assert!(before.is_some());
    went_back(&mut vm, &[0], (n - 100) * 10);
    vm.show(&bars_between(n - 150, n - 100));
    assert_eq!(vm.market().unwrap().held_from, before);
}

#[test]
fn a_go_back_with_no_checkpoint_listed_claims_nothing_before_the_instant() {
    // The model has not been told of a checkpoint: where the replay started is not known, so
    // the safe side is the instant itself, and what the ring had let go stays missing.
    let n = 100 + crate::series::RING as u64 + 50;
    let mut vm = loaded(Some("10ns"));
    vm.show(&bars_between(100, n));
    went_back(&mut vm, &[], 1_200);
    vm.show(&bars_between(100, 119));
    ran_to(&mut vm, 1_200);
    let m = vm.market().unwrap();
    assert_eq!(m.held_from, Some(1_199));
    assert!(m.reading(5).expect("a reading").not_held);
}

#[test]
fn held_from_is_the_newest_tick_any_bar_series_let_go() {
    // The high series has two samples a bar, so its ring holds half as many bars as the others'
    // and lets go later: the span is not held while any of the series lacks what it let go.
    use florn_control::display::Record;
    let n = crate::series::RING as u64 + 100;
    let mut vm = loaded(Some("10ns"));
    let mut records = Vec::new();
    for r in bars_between(1, n) {
        if let Record::Sample { index: 7, .. } = r {
            records.push(r);
        }
        records.push(r);
    }
    vm.show(&records);
    let m = vm.market().unwrap();
    // The others let go 100 bars (the newest at 1,000); the high series 2,148 (at 21,480).
    assert_eq!(m.held_from, Some(21_480));
}

#[test]
fn an_inspection_that_lags_the_instant_does_not_name_the_current_span() {
    // The venue's answer gave the span 40 to 50 in progress; the run has since passed it.
    let mut m = run_of(4).market().unwrap();
    m.bars.push(crate::market::bars::Bar {
        start: 40,
        end: 50,
        in_progress: true,
        ..m.bars[0]
    });
    m.clock.instant = Some(73);
    assert_eq!(m.current_span(), Some((70, 80)));
    m.clock.instant = Some(45);
    assert_eq!(m.current_span(), Some((40, 50)));
}
