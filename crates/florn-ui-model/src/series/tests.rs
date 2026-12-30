use super::*;
use crate::workspace::{BuiltinSeries, ChannelSeries, Drawn, UnitOf, ValueKind};
use florn_control::message::{
    ActorSummary, ChannelSummary, ConnectionSummary, ModuleSummary, PortSummary, ReportEntry,
};
use florn_control::{Answer, At, Message};

fn port(id: u32, name: &str, ty: &str) -> PortSummary {
    PortSummary {
        id,
        name: name.into(),
        ty: ty.into(),
    }
}

/// The motor loop's actors, by ids that leave a gap: a source, the motor with its sensor, a
/// constant, and the controller with a `control` channel of three `f64`s and a text channel.
fn scenario() -> ScenarioSummary {
    let builtin = |id: u32, name: &str, kind: &str, ports: Vec<PortSummary>| ActorSummary {
        id,
        name: name.into(),
        module: None,
        class: "default".into(),
        ports,
        config: Vec::new(),
        builtin: Some(kind.into()),
    };
    let pid = ActorSummary {
        id: 5,
        name: "pid".into(),
        module: Some("pid".into()),
        class: "default".into(),
        ports: vec![port(2, "output", "circuit/signal-out")],
        config: Vec::new(),
        builtin: None,
    };
    let module = ModuleSummary {
        name: "pid".into(),
        source_sha256: String::new(),
        contract: "florn:circuit/controller@0.1.0".into(),
        kind: "controller".into(),
        description: None,
        port_kinds: Vec::new(),
        params: Vec::new(),
        channels: vec![
            ChannelSummary {
                channel: 7,
                name: "note".into(),
                fields: vec![
                    ("count".into(), "u64".into()),
                    ("why".into(), "text".into()),
                ],
            },
            ChannelSummary {
                channel: 3,
                name: "control".into(),
                fields: vec![
                    ("input".into(), "f64".into()),
                    ("output".into(), "f64".into()),
                    ("error".into(), "f64".into()),
                ],
            },
        ],
        needs: Vec::new(),
        tables: vec![(
            "circuit".into(),
            vec![
                ("kind".into(), "controller".into()),
                (
                    "control-units".into(),
                    "{ input = \"rad/s\", error = \"rad/s\" }".into(),
                ),
            ],
        )],
    };
    ScenarioSummary {
        name: "motor-loop".into(),
        sha256: String::new(),
        tick: "1ns".into(),
        end: 4_000_000_000,
        tie: "by-identity".into(),
        seed: 1,
        actors: vec![
            pid,
            builtin(
                2,
                "m1",
                "circuit/dc-motor",
                vec![
                    port(0, "a+", "circuit/pin"),
                    port(1, "a-", "circuit/pin"),
                    port(2, "speed", "circuit/signal-out"),
                    port(3, "load", "circuit/signal-in"),
                ],
            ),
            builtin(
                1,
                "vs",
                "circuit/voltage-source",
                vec![port(0, "p", "circuit/pin")],
            ),
            builtin(
                3,
                "sp",
                "circuit/constant",
                vec![port(0, "y", "circuit/signal-out")],
            ),
        ],
        connections: vec![ConnectionSummary {
            id: 102,
            name: "speed".into(),
            ports: vec![(2, 2), (5, 0)],
            ty: Some("circuit/signal".into()),
            attrs: Vec::new(),
            per_port: Vec::new(),
        }],
        modules: vec![module],
        missing_modules: Vec::new(),
        domains: vec!["core".into(), "circuit".into()],
        changes: Vec::new(),
        classes: Vec::new(),
        limits: Vec::new(),
        tables: Vec::new(),
        views: String::new(),
    }
}

fn set() -> SeriesSet {
    SeriesSet::of(&scenario(), &Drawn::CIRCUIT)
}

fn sample(tick: u64, value: f32) -> Sample {
    Sample { tick, value }
}

fn series_of(samples: &[(u64, f32)]) -> Series {
    let mut s = Series::new(
        Source {
            actor: 2,
            index: 0,
            channel: 1,
            offset: 0,
            field: "speed".into(),
            kind: crate::workspace::ValueKind::Real,
        },
        "m1.speed".into(),
        Some("rad/s".into()),
        false,
    );
    for (t, v) in samples {
        s.push(sample(*t, *v));
    }
    s
}

#[test]
fn a_scenario_declares_its_series_in_id_order_with_label_unit_and_place() {
    let set = set();
    type Row<'a> = (String, u32, u8, u32, usize, Option<&'a str>, bool);
    let rows: Vec<Row> = set
        .list()
        .iter()
        .map(|s| {
            (
                s.label.clone(),
                s.source.actor,
                s.source.index,
                s.source.channel,
                s.source.offset,
                s.unit.as_deref(),
                s.controller,
            )
        })
        .collect();
    // The motor (id 2) before the controller (id 5); a built-in's label is its actor's name and
    // its `signal-out` port's, and its unit is the sensor's. The controller's indexes count the
    // `f64`s of the channels before it (the `note` channel has none), its offsets are in the
    // report, its units are the module's `control-units` and a field they leave out has none.
    assert_eq!(
        rows,
        vec![
            ("m1.speed".to_string(), 2, 0, 1, 0, Some("rad/s"), false),
            ("pid.input".to_string(), 5, 0, 3, 0, Some("rad/s"), true),
            ("pid.output".to_string(), 5, 1, 3, 8, None, true),
            ("pid.error".to_string(), 5, 2, 3, 16, Some("rad/s"), true),
        ]
    );
}

#[test]
fn a_display_record_finds_its_series_by_the_actors_place_in_id_order() {
    let mut set = set();
    // Ids are 1, 2, 3, 5: place 1 is the motor, place 3 the controller.
    assert!(set.display(1, 0, 12.5, 1_000_000));
    assert!(set.display(3, 1, 0.25, 1_000_000));
    assert!(!set.display(1, 1, 1.0, 5), "the motor has no second field");
    assert!(!set.display(0, 0, 1.0, 5), "a source draws nothing");
    assert!(!set.display(9, 0, 1.0, 5), "no ninth actor");
    assert_eq!(
        set.get(2, 0).and_then(Series::latest),
        Some(sample(1_000_000, 12.5))
    );
    assert_eq!(
        set.get(5, 1).and_then(Series::latest),
        Some(sample(1_000_000, 0.25))
    );
    assert_eq!(set.get(5, 0).map(Series::count), Some(0));
}

#[test]
fn a_domain_with_nothing_drawn_declares_no_series() {
    assert!(SeriesSet::of(&scenario(), &Drawn::NONE).is_empty());
}

#[test]
fn the_ring_keeps_the_newest_and_the_count_keeps_them_all() {
    let mut s = series_of(&[]);
    for t in 0..(RING as u64 + 10) {
        s.push(sample(t, t as f32));
    }
    assert_eq!(s.kept(), RING);
    assert_eq!(s.count(), RING as u64 + 10);
    assert_eq!(s.oldest(), Some(10));
    assert_eq!(s.latest(), Some(sample(RING as u64 + 9, (RING + 9) as f32)));
}

#[test]
fn the_value_held_at_a_tick_is_the_last_sample_at_or_before_it() {
    let s = series_of(&[(10, 1.0), (20, 2.0), (30, 3.0)]);
    assert_eq!(s.held_at(9), None);
    assert_eq!(s.held_at(10), Some(sample(10, 1.0)));
    assert_eq!(s.held_at(25), Some(sample(20, 2.0)));
    assert_eq!(s.held_at(1_000), Some(sample(30, 3.0)));
}

#[test]
fn columns_keep_the_extremes_of_each_pixel_column() {
    // A hundred ticks in ten columns: ticks 0..10 are the first column and so on.
    let mut s = series_of(&[]);
    for t in 0..100u64 {
        s.push(sample(
            t,
            if t % 10 == 3 {
                100.0 + t as f32
            } else {
                t as f32
            },
        ));
    }
    let cells = s.columns(0, 99, 10).to_vec();
    assert_eq!(cells.len(), 10);
    for (i, c) in cells.iter().enumerate() {
        let c = c.expect("every column holds samples");
        let base = (i * 10) as f32;
        assert_eq!(c.min, base, "column {i}");
        assert_eq!(c.max, 100.0 + base + 3.0, "column {i}");
        assert_eq!(c.first, base);
        assert_eq!(c.last, base + 9.0);
    }
}

#[test]
fn a_column_nobody_sampled_in_is_empty_and_a_sample_outside_the_window_counts_nowhere() {
    let mut s = series_of(&[(0, 1.0), (95, 2.0), (500, 9.0)]);
    let cells = s.columns(0, 99, 10).to_vec();
    assert!(cells[0].is_some() && cells[9].is_some());
    assert!(cells[1..9].iter().all(Option::is_none));
    assert_eq!(cells[9].map(|c| c.max), Some(2.0));
}

#[test]
fn the_columns_a_sample_updates_are_those_a_rebuild_gives() {
    let mut s = series_of(&[]);
    for t in 0..50u64 {
        s.push(sample(t, (t % 7) as f32));
    }
    let _ = s.columns(0, 99, 10);
    for t in 50..100u64 {
        s.push(sample(t, (t % 5) as f32 - 2.0));
    }
    let kept = s.columns(0, 99, 10).to_vec();
    let mut fresh = s.clone();
    fresh.columns = None;
    assert_eq!(kept, fresh.columns(0, 99, 10).to_vec());
}

#[test]
fn a_sample_the_ring_lets_go_of_leaves_the_columns_it_was_counted_in() {
    let mut s = series_of(&[]);
    for t in 0..RING as u64 {
        s.push(sample(t, if t == 0 { 1_000.0 } else { 1.0 }));
    }
    let before = s.columns(0, RING as u64 - 1, 8).to_vec();
    assert_eq!(before[0].map(|c| c.max), Some(1_000.0));
    s.push(sample(RING as u64, 1.0));
    let after = s.columns(0, RING as u64 - 1, 8).to_vec();
    assert_eq!(
        after[0].map(|c| c.max),
        Some(1.0),
        "tick 0 is gone from the ring"
    );
}

#[test]
fn a_million_samples_keep_the_ring_and_a_window_of_the_panels_width() {
    // A sensor at every tick for a million ticks (RFC 014 rule 4's reduction row): what is kept is
    // the ring, and what a window gives is its width, however many samples were produced.
    let mut s = series_of(&[]);
    for t in 0..1_000_000u64 {
        s.push(sample(t, (t % 1_000) as f32));
    }
    assert_eq!(s.count(), 1_000_000);
    assert_eq!(s.kept(), RING);
    let cells = s.columns(996_000, 999_999, 800);
    assert_eq!(cells.len(), 800);
    assert!(cells.iter().all(Option::is_some));
}

#[test]
fn what_lies_before_the_ring_is_filled_from_the_trace_once_and_let_go() {
    let mut s = series_of(&[(100, 1.0), (110, 2.0)]);
    s.backfill(&[
        sample(50, 0.5),
        sample(60, 0.6),
        sample(100, 9.0),
        sample(110, 9.0),
    ]);
    let ticks: Vec<u64> = s.samples().map(|p| p.tick).collect();
    assert_eq!(
        ticks,
        [50, 60, 100, 110],
        "a sample the series has is not taken twice"
    );
    assert_eq!(s.held_at(55), Some(sample(50, 0.5)));
    assert_eq!(
        s.held_at(60),
        Some(sample(60, 0.6)),
        "at a sample's own tick it is that sample"
    );
    assert_eq!(s.held_at(49), None);
    assert_eq!(s.oldest(), Some(50));
    assert_eq!(
        s.count(),
        2,
        "the run produced two; the trace's are not new"
    );
    s.backfill(&[sample(10, 0.1), sample(20, 0.2)]);
    assert_eq!(s.oldest(), Some(10), "a window further back goes in front");
    s.forget_older();
    assert_eq!(s.oldest(), Some(100));
    assert_eq!(s.kept(), 2);
}

#[test]
fn what_the_display_dropped_is_filled_in_among_what_it_kept_in_time_order() {
    // The display kept 10, 30 and 50; the trace holds all five (RFC 017 rule 3).
    let mut s = series_of(&[(10, 1.0), (30, 3.0), (50, 5.0)]);
    let all = [
        sample(10, 1.0),
        sample(20, 2.0),
        sample(30, 3.0),
        sample(40, 4.0),
        sample(50, 5.0),
    ];
    assert_eq!(s.fill(&all), 2, "two were lacking");
    assert_eq!(s.samples().collect::<Vec<_>>(), all);
    assert_eq!(s.count(), 5, "the run produced all five");
    assert_eq!(s.fill(&all), 0, "a window told again adds nothing");
    assert_eq!(s.samples().count(), 5);
    // The way forward is as before: a newer sample goes after the filled ones.
    s.push(sample(60, 6.0));
    assert_eq!(s.latest(), Some(sample(60, 6.0)));
    assert_eq!(s.held_at(45), Some(sample(40, 4.0)));
}

#[test]
fn a_series_the_display_lost_wholly_is_filled_and_two_of_a_tick_are_two() {
    let mut s = series_of(&[]);
    assert_eq!(s.fill(&[sample(5, 1.0), sample(5, 2.0), sample(5, 2.0)]), 3);
    assert_eq!(s.kept(), 3);
    // One of the pair at 5 with the value 2.0 was kept, the other lost.
    let mut t = series_of(&[(5, 1.0), (5, 2.0)]);
    assert_eq!(t.fill(&[sample(5, 1.0), sample(5, 2.0), sample(5, 2.0)]), 1);
    assert_eq!(t.kept(), 3);
    // Another value at a tick the series has is another sample.
    let mut u = series_of(&[(5, 1.0)]);
    assert_eq!(u.fill(&[sample(5, 7.0)]), 1);
}

#[test]
fn a_fill_keeps_the_newest_ring_and_what_was_loaded_before_it() {
    // A series the display lost the middle of: 0..10 are kept, the trace has 0..RING + 100.
    let mut s = series_of(&[]);
    for t in 0..10u64 {
        s.push(sample(t, t as f32));
    }
    let all: Vec<Sample> = (0..(RING as u64 + 100))
        .map(|t| sample(t, t as f32))
        .collect();
    s.fill(&all);
    assert_eq!(s.kept(), RING, "what a run without drops holds");
    assert_eq!(s.oldest(), Some(100));
    assert_eq!(
        s.latest(),
        Some(sample(RING as u64 + 99, (RING + 99) as f32))
    );
    assert_eq!(s.count(), RING as u64 + 100);
}

#[test]
fn a_fill_keeps_the_older_samples_the_trace_loaded_only_where_they_are_older_than_the_ring() {
    let mut s = series_of(&[(100, 1.0), (110, 2.0)]);
    s.backfill(&[sample(50, 0.5), sample(60, 0.6)]);
    // The display lost 55 and 70: the ring now begins at 55, and 60 is no longer older than it.
    s.fill(&[
        sample(55, 0.55),
        sample(70, 0.7),
        sample(100, 1.0),
        sample(110, 2.0),
    ]);
    let ticks: Vec<u64> = s.samples().map(|p| p.tick).collect();
    assert_eq!(ticks, [50, 55, 70, 100, 110], "in time order, each once");
}

fn report(actor: u32, channel: u32, tick: u64, values: &[f64]) -> TraceEntry {
    TraceEntry::Handled {
        at: At { tick, microstep: 0 },
        class: 7,
        origin: actor,
        seq: tick,
        target: actor,
        metered: 0,
        draws: 0,
        effects: 1,
        sends: Vec::new(),
        reports: vec![ReportEntry {
            seq: tick,
            channel,
            len: 8 * values.len() as u32,
            payload: Some(values.iter().flat_map(|v| v.to_le_bytes()).collect()),
        }],
    }
}

#[test]
fn the_trace_gives_the_same_samples_as_the_display_to_float_rounding() {
    let mut live = set();
    let trace: Vec<TraceEntry> = (1..=20u64)
        .flat_map(|k| {
            let t = k * 1_000_000;
            let speed = 0.1 * k as f64 + 1.0 / 3.0;
            let (input, output, error) = (speed, 0.01 * k as f64, 100.0 - speed);
            // The display carries what the Host drew of the same reports.
            live.display(1, 0, speed as f32, t);
            live.display(3, 0, input as f32, t);
            live.display(3, 1, output as f32, t);
            live.display(3, 2, error as f32, t);
            [
                report(2, 1, t, &[speed]),
                report(5, 3, t, &[input, output, error]),
            ]
        })
        .collect();
    let decoded = live.decode(&trace);
    assert_eq!(
        decoded.len(),
        20 * 4,
        "one sample for each drawn field of each report"
    );
    for (i, s) in live.list().iter().enumerate() {
        let from_trace: Vec<Sample> = decoded
            .iter()
            .filter(|(n, _)| *n == i)
            .map(|(_, s)| *s)
            .collect();
        let shown: Vec<Sample> = s.samples().collect();
        assert_eq!(from_trace, shown, "{}", s.label);
        assert_eq!(s.count(), 20, "{}: the counts are equal", s.label);
    }
}

#[test]
fn a_trace_entry_with_no_payload_or_of_another_channel_gives_nothing() {
    let set = set();
    let mut bare = report(2, 1, 5, &[1.0]);
    if let TraceEntry::Handled { reports, .. } = &mut bare {
        reports[0].payload = None;
    }
    let other_channel = report(2, 9, 5, &[1.0]);
    let short = report(5, 3, 5, &[1.0]);
    assert!(set.decode(&[bare, other_channel]).is_empty());
    assert_eq!(
        set.decode(&[short]).len(),
        1,
        "the one field a short payload holds"
    );
}

#[test]
fn a_new_run_empties_the_series_and_keeps_their_declaration() {
    let mut set = set();
    set.display(1, 0, 1.0, 1);
    set.clear_run();
    assert_eq!(set.list().len(), 4);
    assert_eq!(set.get(2, 0).map(Series::count), Some(0));
    assert_eq!(set.get(2, 0).and_then(Series::latest), None);
}

#[test]
fn the_view_model_feeds_the_series_from_the_display_and_declares_them_with_the_scenario() {
    let mut vm = crate::ViewModel::new();
    assert!(vm.series.is_empty());
    vm.apply(&Message::Answer(Answer::Scenario(Some(scenario()))));
    assert_eq!(vm.series.list().len(), 4);
    vm.show(&[
        florn_control::display::Record::Sample {
            index: 0,
            actor: 1,
            value: 3.5,
            tick: 2_000_000,
        },
        florn_control::display::Record::Instant {
            tick: 2_000_000,
            run: 0,
            batch: 0,
        },
    ]);
    assert_eq!(
        vm.series.get(2, 0).and_then(Series::latest),
        Some(sample(2_000_000, 3.5))
    );
    assert_eq!(
        vm.topology.instant, 2_000_000,
        "the topology still reads the batch"
    );
    // The next scenario is another declaration; none, no series.
    vm.apply(&Message::Answer(Answer::Scenario(None)));
    assert!(vm.series.is_empty());
}

#[test]
fn a_move_backward_takes_the_samples_from_the_instant_it_reached_out_of_the_series() {
    // The run is as it stood at the start of the instant: the sample at it is not yet taken.
    let mut s = series_of(&[(10, 1.0), (20, 2.0), (30, 3.0), (40, 4.0)]);
    let _ = s.columns(0, 99, 10);
    s.truncate_from(30, 0);
    assert_eq!(s.samples().map(|p| p.tick).collect::<Vec<_>>(), [10, 20]);
    assert_eq!(s.count(), 2);
    assert_eq!(
        s.columns(0, 99, 10)[3],
        None,
        "tick 30 is not counted in its column"
    );
    s.truncate_from(1_000, 0);
    assert_eq!(s.count(), 2, "nothing from it on, nothing taken");
    s.backfill(&[sample(1, 0.1), sample(5, 0.5)]);
    s.truncate_from(5, 0);
    assert_eq!(s.samples().map(|p| p.tick).collect::<Vec<_>>(), [1]);
}
#[test]
fn the_fields_of_a_channel_before_the_drawn_one_are_numbered_first_and_the_offsets_follow_the_layout()
 {
    // A `debug` channel of a flag, an `f64`, a counter and an `f64` comes before `control`: its two
    // `f64`s are indexes 0 and 1 (not drawn) and `control`'s are 2 to 4; the offsets skip the flag
    // (one byte) and the counter (eight).
    let mut s = scenario();
    s.modules[0].channels.insert(
        0,
        ChannelSummary {
            channel: 9,
            name: "debug".into(),
            fields: vec![
                ("flag".into(), "bool".into()),
                ("a".into(), "f64".into()),
                ("n".into(), "u64".into()),
                ("b".into(), "f64".into()),
            ],
        },
    );
    s.modules[0].channels[2]
        .fields
        .insert(0, ("seen".into(), "bool".into()));
    let set = SeriesSet::of(&s, &Drawn::CIRCUIT);
    let rows: Vec<(u8, usize, &str)> = set
        .list()
        .iter()
        .filter(|x| x.source.actor == 5)
        .map(|x| (x.source.index, x.source.offset, x.source.field.as_str()))
        .collect();
    assert_eq!(rows, [(2, 1, "input"), (3, 9, "output"), (4, 17, "error")]);
    // A field of variable size ends the fixed prefix: the `f64`s after it have no offset a reader
    // can know and are not series.
    s.modules[0].channels[2]
        .fields
        .insert(1, ("why".into(), "text".into()));
    let set = SeriesSet::of(&s, &Drawn::CIRCUIT);
    assert!(set.list().iter().all(|x| x.source.actor != 5));
}

#[test]
fn a_signals_own_unit_is_the_series_unit_before_the_sensors() {
    let mut s = scenario();
    s.connections[0].attrs.push(("unit".into(), "krpm".into()));
    let set = SeriesSet::of(&s, &Drawn::CIRCUIT);
    assert_eq!(set.get(2, 0).and_then(|x| x.unit.as_deref()), Some("krpm"));
}

#[test]
fn a_following_window_is_moved_by_the_displays_instant_record_and_a_released_one_is_not() {
    let mut vm = crate::ViewModel::new();
    vm.plots.viewport.span = 1_000;
    vm.show(&[florn_control::display::Record::Instant {
        tick: 5_000,
        run: 0,
        batch: 0,
    }]);
    assert_eq!(vm.plots.viewport.from, 4_001);
    vm.plots.viewport.follow = false;
    vm.show(&[florn_control::display::Record::Instant {
        tick: 9_000,
        run: 0,
        batch: 0,
    }]);
    assert_eq!(vm.plots.viewport.from, 4_001);
}

#[test]
fn the_columns_are_built_again_for_another_window_or_another_width() {
    let mut s = series_of(&[(0, 1.0), (50, 2.0), (150, 3.0)]);
    assert_eq!(s.columns(0, 99, 10).len(), 10);
    assert_eq!(s.columns(0, 99, 20).len(), 20, "another width");
    let wide = s.columns(0, 199, 20).to_vec();
    assert_eq!(
        wide.iter().flatten().count(),
        3,
        "another end: the sample at 150 is in"
    );
    let narrow = s.columns(0, 99, 20).to_vec();
    assert_eq!(narrow.iter().flatten().count(), 2, "and out again");
}

#[test]
fn a_unit_the_table_leaves_empty_is_no_unit() {
    let mut s = scenario();
    s.modules[0].tables[0].1[1].1 = "{ input = \"\", error = \"rad/s\" }".into();
    let set = SeriesSet::of(&s, &Drawn::CIRCUIT);
    assert_eq!(set.get(5, 0).and_then(|x| x.unit.as_deref()), None);
    assert_eq!(set.get(5, 2).and_then(|x| x.unit.as_deref()), Some("rad/s"));
}

fn world_inspection(proposal: f64) -> florn_control::message::Inspection {
    use florn_control::message::{InspectField, InspectValue};
    florn_control::message::Inspection {
        id: crate::draft::WORLD_IDENTITY_BASE + 1,
        kind: "world".into(),
        fields: vec![InspectField {
            name: "proposal".into(),
            value: InspectValue::Real {
                value: proposal,
                unit: "ticks".into(),
            },
        }],
    }
}

#[test]
fn what_the_domains_say_is_asked_for_the_selection_and_the_world_kept_and_forgotten() {
    use florn_control::{Message, Query};
    let mut vm = crate::ViewModel::new();
    vm.apply(&Message::Answer(Answer::Scenario(Some(scenario()))));
    let world = crate::draft::WORLD_IDENTITY_BASE + 1;
    assert_eq!(vm.circuit_world(), Some(world));
    // The scenario's own answer asked for the world's (the status line's step); it is on its way.
    let ids = |vm: &mut crate::ViewModel| -> Vec<u32> {
        vm.take_outbox()
            .into_iter()
            .filter_map(|m| match m {
                Message::Query(Query::Inspect { id }) => Some(id),
                _ => None,
            })
            .collect()
    };
    assert_eq!(ids(&mut vm), [world]);
    // Selecting a built-in asks for it as well; a guest is its own report's, not the domain's.
    vm.select(crate::Selection::Actor(2));
    assert_eq!(ids(&mut vm), [2], "the world's is still on its way");
    vm.select(crate::Selection::Actor(5));
    assert!(ids(&mut vm).is_empty());
    // The answers come in the order asked: the world's, then the built-in's.
    let of = |id: u32, proposal: f64| {
        let mut i = world_inspection(proposal);
        i.id = id;
        i
    };
    vm.apply(&Message::Answer(Answer::Inspection(Some(of(world, 50.0)))));
    vm.apply(&Message::Answer(Answer::Inspection(Some(of(2, 1.0)))));
    assert_eq!(vm.inspections.len(), 2);
    assert_eq!(vm.solver_step_seconds(), Some(50.0 * 1e-9));
    // At the next progress both are asked again; an answer of nothing takes the kept one away.
    vm.select(crate::Selection::Actor(2));
    assert_eq!(ids(&mut vm), [world, 2]);
    vm.apply(&Message::Answer(Answer::Inspection(None)));
    assert!(!vm.inspections.contains_key(&world) && vm.inspections.contains_key(&2));
    assert_eq!(vm.solver_step_seconds(), None);
    vm.apply(&Message::Answer(Answer::Inspection(None)));
    assert!(vm.inspections.is_empty(), "{:?}", vm.inspections);
}

#[test]
fn a_plant_that_stopped_converging_is_a_state_until_the_next_run() {
    use florn_control::{Code, Message, Scope, Value};
    let mut vm = crate::ViewModel::new();
    vm.apply(&Message::Answer(Answer::Scenario(Some(scenario()))));
    let note = Code::CircuitNonConvergence.notification(
        Scope::run(),
        vec![
            Value::Name("d".into()),
            Value::Tick(4_000),
            Value::Count(51),
        ],
    );
    vm.apply(&Message::Notification(note));
    assert_eq!(
        vm.non_convergence,
        Some(crate::NonConvergence {
            actor: "d".into(),
            tick: 4_000,
            iterations: 51
        })
    );
    // The same scenario answered again, as after a load the Host refused, changes nothing.
    vm.apply(&Message::Answer(Answer::Scenario(Some(scenario()))));
    assert!(vm.non_convergence.is_some());
    // Another scenario's answer: the state goes.
    let mut other = scenario();
    other.sha256.push('0');
    vm.apply(&Message::Answer(Answer::Scenario(Some(other))));
    assert_eq!(vm.non_convergence, None);
}

#[test]
fn the_guest_device_models_of_a_scenario_are_those_its_modules_contract_says() {
    let mut s = scenario();
    let mut vm = crate::ViewModel::new();
    vm.apply(&florn_control::Message::Answer(Answer::Scenario(Some(
        s.clone(),
    ))));
    assert!(
        vm.device_models().is_empty(),
        "a controller is no device model"
    );
    s.modules[0].contract = "florn:circuit/device@0.1.0".into();
    vm.apply(&florn_control::Message::Answer(Answer::Scenario(Some(s))));
    assert_eq!(vm.device_models(), ["pid"]);
}

#[test]
fn a_source_intervention_names_the_actor_and_the_field_the_workspace_lists() {
    use florn_control::{Command, Message};
    let mut vm = crate::ViewModel::new();
    vm.apply(&Message::Answer(Answer::Scenario(Some(scenario()))));
    // The scenario's built-ins: the voltage source (1) and the constant (3) have a value to set; the
    // motor (2) and a guest (5) have not.
    assert_eq!(vm.settable_field(1), Some("v"));
    assert_eq!(vm.settable_field(3), Some("value"));
    assert_eq!(vm.settable_field(2), None);
    assert_eq!(vm.settable_field(5), None);
    assert_eq!(vm.settable_field(99), None);
    vm.take_outbox();
    assert!(!vm.set_source(2, "1V"), "nothing to set on a motor");
    assert!(!vm.set_source(3, "  "), "no value, no intervention");
    assert!(vm.take_outbox().is_empty());
    assert!(vm.set_source(3, " 150rad/s "));
    let sent: Vec<_> = vm
        .take_outbox()
        .into_iter()
        .filter_map(|m| match m {
            Message::Command(Command::Intervene {
                target,
                content,
                at,
                ..
            }) => Some((target, content, at)),
            _ => None,
        })
        .collect();
    let content = florn_control::intervention_content(
        "source",
        &[
            ("actor".into(), florn_control::FieldValue::Integer(3)),
            (
                "value".into(),
                florn_control::FieldValue::Text("150rad/s".into()),
            ),
        ],
    );
    assert_eq!(
        sent,
        [(crate::draft::WORLD_IDENTITY_BASE + 1, content, None)]
    );
    assert_eq!(vm.interventions.len(), 1);
    assert_eq!(vm.interventions[0].kind, "source");
    // A network scenario lists nothing settable.
    let mut net = scenario();
    net.domains = vec!["core".into(), "network".into()];
    let mut vm = crate::ViewModel::new();
    vm.apply(&Message::Answer(Answer::Scenario(Some(net))));
    assert_eq!(vm.settable_field(1), None);
    assert!(!vm.set_source(1, "1V"));
}

#[test]
fn a_scenario_a_person_opens_carries_its_domains_pace_once() {
    // A circuit's tick is a nanosecond: it opens as fast as possible. A network's keeps the page's.
    let mut circuit = scenario();
    circuit.sha256 = "c".into();
    let mut net = scenario();
    net.domains = vec!["core".into(), "network".into()];
    net.sha256 = "n".into();
    let mut vm = crate::ViewModel::new();
    vm.open_scenario(Vec::new());
    // The Host answers with no scenario while it loads one: that does not end the opening.
    vm.apply(&Message::Answer(Answer::Scenario(None)));
    assert_eq!(vm.take_opened_pace(), None);
    vm.apply(&Message::Answer(Answer::Scenario(Some(circuit.clone()))));
    assert_eq!(vm.take_opened_pace(), Some(0));
    assert_eq!(vm.take_opened_pace(), None, "once");
    // With a scenario loaded, an answer that still describes it is not the one awaited.
    vm.open_scenario(Vec::new());
    vm.apply(&Message::Answer(Answer::Scenario(Some(circuit.clone()))));
    assert_eq!(vm.take_opened_pace(), None);
    vm.apply(&Message::Answer(Answer::Scenario(Some(net.clone()))));
    assert_eq!(vm.take_opened_pace(), Some(1_000));
    // A scenario that arrives without a person opening it (the draft loaded, the Host's own
    // answer to a query) asks for nothing: the pace stays what the person chose.
    vm.apply(&Message::Answer(Answer::Scenario(Some(circuit))));
    assert_eq!(vm.take_opened_pace(), None);
}

#[test]
fn a_run_that_ends_while_the_plots_follow_it_shows_the_whole_run() {
    use florn_control::message::{Progress, RunState};
    let mut vm = crate::ViewModel::new();
    vm.apply(&Message::Answer(Answer::Scenario(Some(scenario()))));
    vm.show(&[
        florn_control::display::Record::Sample {
            index: 0,
            actor: 1,
            value: 1.0,
            tick: 0,
        },
        florn_control::display::Record::Sample {
            index: 0,
            actor: 1,
            value: 2.0,
            tick: 3_000_000_000,
        },
        florn_control::display::Record::Instant {
            tick: 3_000_000_000,
            run: 0,
            batch: 0,
        },
    ]);
    let at = |tick| At { tick, microstep: 0 };
    let progress = |state, tick| {
        Message::Progress(Progress {
            state,
            now: at(tick),
            handled: 10,
            records: 10,
        })
    };
    vm.apply(&progress(RunState::Running, 3_000_000_000));
    let window = vm.plots.viewport;
    assert!(window.follow && window.from > 0 && window.to() == 3_000_000_000);
    assert!(window.span < 3_000_000_000, "a window of the last part");
    vm.apply(&progress(RunState::Ended, 3_000_000_000));
    let v = vm.plots.viewport;
    assert!(v.follow, "still following");
    assert_eq!((v.from, v.to()), (0, 3_000_000_000), "the whole run");
    // A person who released the window keeps theirs.
    let mut vm = crate::ViewModel::new();
    vm.apply(&Message::Answer(Answer::Scenario(Some(scenario()))));
    vm.plots.viewport.pan_by(10.0);
    let kept = vm.plots.viewport;
    vm.apply(&progress(RunState::Running, 3_000_000_000));
    vm.apply(&progress(RunState::Ended, 3_000_000_000));
    assert_eq!(vm.plots.viewport, kept);
}

/// A test domain's declarations (RFC 015 finding C-2 (a)): integer series of a guest's `tally`
/// channel, two fields of it, and two fields of a built-in's report.
const TALLY: Drawn = Drawn {
    kinds: &[ValueKind::Signed, ValueKind::Unsigned],
    channels: &[
        ChannelSeries {
            channel: "tally",
            field: Some("price"),
            label: Some("price"),
            unit: UnitOf::Fixed("CR"),
        },
        ChannelSeries {
            channel: "tally",
            field: Some("lots"),
            label: None,
            unit: UnitOf::None,
        },
    ],
    builtins: &[
        BuiltinSeries {
            builtin: "test/book",
            channel: 1,
            field: "high",
            kind: ValueKind::Signed,
            index: 1,
            offset: 8,
            label: Some("high"),
            unit: Some("CR"),
        },
        BuiltinSeries {
            builtin: "test/book",
            channel: 1,
            field: "volume",
            kind: ValueKind::Unsigned,
            index: 2,
            offset: 16,
            label: None,
            unit: None,
        },
    ],
};

fn tally() -> ScenarioSummary {
    let mut s = scenario();
    s.modules[0].channels = vec![ChannelSummary {
        channel: 4,
        name: "tally".into(),
        fields: vec![
            ("mean".into(), "f64".into()),
            ("open".into(), "bool".into()),
            ("seen".into(), "u64".into()),
            ("price".into(), "s64".into()),
            ("lots".into(), "u64".into()),
        ],
    }];
    s.actors.push(ActorSummary {
        id: 9,
        name: "venue".into(),
        module: None,
        class: "default".into(),
        ports: Vec::new(),
        config: Vec::new(),
        builtin: Some("test/book".into()),
    });
    s
}

fn indexes(set: &SeriesSet, actor: u32) -> Vec<(u8, usize, &str)> {
    set.list()
        .iter()
        .filter(|x| x.source.actor == actor)
        .map(|x| (x.source.index, x.source.offset, x.source.field.as_str()))
        .collect()
}

#[test]
fn a_domain_draws_the_series_it_declares_and_no_other() {
    let mut set = SeriesSet::of(&tally(), &TALLY);
    // The index counts the fields of the drawn kinds, declared or not (`seen` is index 0): not the
    // `f64` or the `bool`, though both move the offsets.
    assert_eq!(indexes(&set, 5), [(1, 17, "price"), (2, 25, "lots")]);
    assert_eq!(indexes(&set, 9), [(1, 8, "high"), (2, 16, "volume")]);
    // The motor and the constant are the circuit's: this domain declares nothing of them.
    assert!(indexes(&set, 2).is_empty() && indexes(&set, 3).is_empty());
    let price = set.get(5, 1).expect("declared");
    assert_eq!(
        (
            price.label.as_str(),
            price.label_key,
            price.unit.as_deref(),
            price.source.kind
        ),
        ("pid.price", Some("price"), Some("CR"), ValueKind::Signed)
    );
    assert_eq!(set.get(9, 1).and_then(|s| s.label_key), Some("high"));
    // A sample of a field the domain did not declare is not kept.
    let place = |id: u32| {
        let mut ids: Vec<u32> = tally().actors.iter().map(|a| a.id).collect();
        ids.sort_unstable();
        ids.iter().position(|x| *x == id).expect("an actor") as u16
    };
    assert!(!set.display(place(5), 0, 1.0, 10), "`seen`");
    assert!(!set.display(place(2), 0, 1.0, 10), "the motor's speed");
    assert!(set.display(place(5), 1, 1.0, 10));
}

#[test]
fn an_integer_series_from_the_trace_is_the_float_the_display_carries() {
    let set = SeriesSet::of(&tally(), &TALLY);
    let mut payload = 0.5f64.to_le_bytes().to_vec();
    payload.push(1);
    payload.extend_from_slice(&7u64.to_le_bytes());
    payload.extend_from_slice(&(-12_345i64).to_le_bytes());
    payload.extend_from_slice(&16_777_217u64.to_le_bytes());
    let mut entry = report(5, 4, 40, &[]);
    if let TraceEntry::Handled { reports, .. } = &mut entry {
        reports[0].len = payload.len() as u32;
        reports[0].payload = Some(payload);
    }
    let entries = [entry];
    let got: Vec<(&str, f32)> = set
        .decode(&entries)
        .into_iter()
        .map(|(i, s)| (set.list()[i].source.field.as_str(), s.value))
        .collect();
    assert_eq!(got, [("price", -12_345.0), ("lots", 16_777_216.0)]);
}

#[test]
fn an_integers_text_is_exact_below_2_to_the_24_and_marked_at_or_above_it() {
    let text = |value: f32| {
        let mut set = SeriesSet::of(&tally(), &TALLY);
        set.list_mut()
            .iter_mut()
            .for_each(|s| s.push(sample(1, value)));
        let mut plots = crate::plot::Plots::default();
        plots.toggle(5, 1);
        let rows = plots.rows(&set, 10);
        let row = rows
            .iter()
            .find(|r| (r.actor, r.index) == (5, 1))
            .expect("shown");
        row.integer_text().expect("an integer series")
    };
    assert_eq!(text(0.0), "0");
    assert_eq!(text(10_050.0), "10050");
    assert_eq!(text(16_777_215.0), "16777215");
    assert_eq!(text(-16_777_215.0), "-16777215");
    assert_eq!(text(16_777_216.0), "≈16777216");
    assert_eq!(text(-16_777_216.0), "≈-16777216");
    // 2²⁴ + 1 is not a float of 32 bits: the mark says the digits are the nearest one's.
    assert_eq!(
        text(ValueKind::Unsigned.sample(16_777_217u64.to_le_bytes())),
        "≈16777216"
    );
    // A real series keeps the front end's writing of a real.
    let mut real = set();
    real.list_mut()
        .iter_mut()
        .for_each(|s| s.push(sample(1, 16_777_216.0)));
    let rows = crate::plot::Plots::default().rows(&real, 10);
    assert!(!rows.is_empty() && rows.iter().all(|r| r.integer_text().is_none()));
}

#[test]
fn a_series_says_the_tick_of_the_newest_sample_it_let_go() {
    let mut s = series_of(&[]);
    assert_eq!(s.lost_to(), None);
    for t in 1..=RING as u64 {
        s.push(sample(t, 1.0));
    }
    assert_eq!(s.lost_to(), None, "a full ring has let nothing go");
    s.push(sample(RING as u64 + 1, 1.0));
    assert_eq!(s.lost_to(), Some(1));
    s.push(sample(RING as u64 + 2, 1.0));
    assert_eq!(s.lost_to(), Some(2));
}

#[test]
fn a_fill_that_cuts_at_the_ring_says_what_it_cut() {
    let mut s = series_of(&[]);
    let all: Vec<Sample> = (1..=RING as u64 + 10).map(|t| sample(t, 1.0)).collect();
    s.fill(&all);
    assert_eq!(s.kept(), RING);
    assert_eq!(s.lost_to(), Some(10), "the ten oldest were cut");
}

#[test]
fn a_cut_that_empties_the_series_keeps_only_what_the_replay_does_not_rewrite() {
    let fill = |s: &mut Series| {
        for t in 100..=RING as u64 + 130 {
            s.push(sample(t, 1.0));
        }
    };
    // The ring let go up to 130 and holds 131 on. A move back to 120 empties it.
    let mut a = series_of(&[]);
    fill(&mut a);
    assert_eq!(a.lost_to(), Some(130));
    a.truncate_from(120, 0);
    assert_eq!(a.lost_to(), None, "replayed from the start: all rewritten");
    // Replayed from the checkpoint at 110: what lies before it may be missing.
    let mut b = series_of(&[]);
    fill(&mut b);
    b.truncate_from(120, 110);
    assert_eq!(b.lost_to(), Some(109));
    // Replayed from a checkpoint after everything it had let go (a gap in the run's trades):
    // only what it let go stays missing, not what lies between that and the checkpoint.
    let mut c = series_of(&[]);
    c.push(sample(10, 1.0));
    for t in 1_000..1_000 + RING as u64 {
        c.push(sample(t, 1.0));
    }
    assert_eq!(c.lost_to(), Some(10));
    c.truncate_from(1_000, 900);
    assert_eq!(c.lost_to(), Some(10));
    // A cut that leaves samples keeps it as it was.
    let mut d = series_of(&[]);
    fill(&mut d);
    d.truncate_from(1_000, 0);
    assert_eq!(d.lost_to(), Some(130));
}

#[test]
fn a_new_run_forgets_what_the_series_let_go() {
    let mut set = set();
    for t in 1..=RING as u64 + 5 {
        set.display(1, 0, 1.0, t);
    }
    assert!(set.get(2, 0).and_then(Series::lost_to).is_some());
    set.clear_run();
    assert_eq!(set.get(2, 0).and_then(Series::lost_to), None);
}

#[test]
fn after_a_refill_what_the_ring_let_go_before_the_first_readable_record_stays_unheld() {
    // A full ring lets its two oldest go; then a move back leaves it short of full.
    let samples: Vec<(u64, f32)> = (0..RING as u64 + 2).map(|t| (t, 0.0)).collect();
    let back = |readable_from: Option<u64>| {
        let mut s = series_of(&samples);
        s.truncate_from(100, 0);
        s.refilled(0, readable_from);
        s.lost_to()
    };
    // Every record can be read: the refill has all that the trace has.
    assert_eq!(back(None), None);
    // The records up to tick 50 are a branch's parent's: what was let go, at ticks 0 and 1, is
    // not read again.
    assert_eq!(back(Some(50)), Some(1));
    // Let go beyond that tick, what is after it has been read again.
    assert_eq!(back(Some(0)), Some(0));
}

#[test]
fn a_sample_the_trace_filled_is_not_taken_again_when_the_stream_brings_it() {
    let kept = |s: &Series| s.samples().map(|p| (p.tick, p.value)).collect::<Vec<_>>();
    let mut s = series_of(&[(10, 1.0)]);
    // The window of the trace is read before the display's batches of the same instants.
    assert_eq!(
        s.fill(&[sample(20, 2.0), sample(30, 3.0), sample(30, 3.0)]),
        3
    );
    for late in [sample(20, 2.0), sample(30, 3.0), sample(30, 3.0)] {
        s.push(late);
    }
    let all = [(10, 1.0), (20, 2.0), (30, 3.0), (30, 3.0)];
    assert_eq!(kept(&s), all);
    assert_eq!(s.count(), 4);
    // Another of that tick that the trace did not hold then is taken.
    s.push(sample(30, 4.0));
    s.push(sample(40, 5.0));
    assert_eq!(kept(&s)[4..], [(30, 4.0), (40, 5.0)]);
    // And the stream's own two of one tick are two, where no fill came first.
    s.push(sample(40, 5.0));
    assert_eq!(kept(&s).len(), 7);
}
