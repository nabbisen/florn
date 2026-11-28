//! The view model's series over the real Host (RFC 014 rules 3 to 5; checklist B-52): the display's
//! `sample` records and the trace's report payloads draw the same series; the last value of each
//! equals the last report to `f32` rounding and the counts are equal; what the ring let go is
//! filled from `trace-window`; a built-in scenario is kept by the authoring draft and read back
//! as the scenario it was; and the workspace is chosen by the domains.
use florn_admission::Admission;
use florn_conformance::circuit_scenarios::{motor_loop, motor_loop_text};
use florn_conformance::host;
use florn_conformance::scenario::Scenario;
use florn_control::display::Record;
use florn_control::message::TraceEntry;
use florn_control::{Answer, Envelope, Message, Query, RunState, Unit};
use florn_host::Controller;
use florn_platform::FixedPlatform;
use florn_ui_model::ViewModel;

mod common;
use florn_ui_model::series::{RING, Sample, Series};
use florn_ui_model::workspace::{PanelKind, SceneKind};

type C = Controller<florn_engine_wasmtime::WasmtimeEngine>;

fn controller() -> C {
    Controller::new(
        host::engine(),
        Admission::default(),
        Box::new(FixedPlatform::default()),
        host::domains(),
        host::options(),
    )
}

fn pump(c: &mut C, vm: &mut ViewModel) {
    loop {
        let out = vm.take_outbox();
        if out.is_empty() {
            break;
        }
        for m in out {
            for reply in c.handle(Envelope::new(m)) {
                vm.apply(&reply);
            }
            let batch: Vec<Record> = c.take_display();
            if !batch.is_empty() {
                vm.display(&batch);
            }
        }
    }
}

/// The scenario opened in a fresh controller and view model, a run started, run to its end.
fn run_to_end(s: &Scenario) -> (C, ViewModel) {
    let mut c = controller();
    let mut vm = ViewModel::new();
    vm.connect();
    pump(&mut c, &mut vm);
    vm.open_scenario(s.text(&s.hashes()).into_bytes());
    pump(&mut c, &mut vm);
    for bytes in s.modules().into_values() {
        vm.load_module(bytes);
    }
    pump(&mut c, &mut vm);
    vm.new_run(Some(1));
    pump(&mut c, &mut vm);
    while vm.run.state != RunState::Ended {
        vm.step(Unit::ToTick(vm.run.now.map_or(0, |a| a.tick) + 50_000_000));
        pump(&mut c, &mut vm);
    }
    (c, vm)
}

/// Every trace entry of the run, in the pieces `trace-window` answers.
fn trace(c: &mut C, records: u64) -> Vec<TraceEntry> {
    let mut all = Vec::new();
    let mut from = 0;
    while from < records {
        let count = (records - from).min(u64::from(Query::MAX_WINDOW)) as u32;
        for m in c.handle(Envelope::new(Message::Query(Query::TraceWindow {
            from,
            count,
        }))) {
            if let Message::Answer(Answer::TraceWindow(entries)) = m {
                from += entries.len() as u64;
                all.extend(entries);
            }
        }
    }
    all
}

fn variant(change: impl FnOnce(String) -> String) -> Scenario {
    Scenario::raw(
        "motor-loop-fast",
        1_500_000_000,
        change(motor_loop_text()),
        &["pid"],
    )
}

#[test]
fn the_last_value_of_each_series_is_the_last_report_of_the_trace_and_the_counts_are_equal() {
    let (mut c, vm) = run_to_end(&motor_loop());
    let entries = trace(&mut c, vm.run.records);
    let decoded = vm.series.decode(&entries);
    assert!(!decoded.is_empty());
    let labels: Vec<&str> = vm.series.list().iter().map(|s| s.label.as_str()).collect();
    assert!(
        labels.contains(&"m1.speed") && labels.contains(&"pid.output"),
        "{labels:?}"
    );
    for (i, s) in vm.series.list().iter().enumerate() {
        let from_trace: Vec<Sample> = decoded
            .iter()
            .filter(|(n, _)| *n == i)
            .map(|(_, s)| *s)
            .collect();
        assert_eq!(
            s.count() as usize,
            from_trace.len(),
            "{}: the counts are equal",
            s.label
        );
        assert_eq!(
            s.latest(),
            from_trace.last().copied(),
            "{}: the last value",
            s.label
        );
        if s.kept() as u64 == s.count() {
            assert_eq!(
                s.samples().collect::<Vec<_>>(),
                from_trace,
                "{}: all of them",
                s.label
            );
        }
    }
    let speed = vm.series.get(2, 0).expect("the motor's speed");
    assert!(speed.count() >= 1_000, "{} samples", speed.count());
    assert_eq!(speed.unit.as_deref(), Some("rad/s"));
    assert!(!vm.series.get(5, 1).expect("pid.output").unit.is_some());
}

#[test]
fn what_the_ring_let_go_is_filled_from_the_trace_and_equals_the_live_series() {
    // A sensor of 250 us for 1.5 s produces 6,000 samples: more than the ring holds.
    let s = variant(|t| t.replacen("period = \"1ms\"", "period = \"250us\"", 1));
    let (mut c, mut vm) = run_to_end(&s);
    let entries = trace(&mut c, vm.run.records);
    let speed: &Series = vm.series.get(2, 0).expect("the motor's speed");
    assert_eq!(speed.count(), 6_000);
    assert_eq!(speed.kept(), RING);
    let newest: Vec<Sample> = speed.samples().collect();
    vm.series.backfill(&entries);
    let speed = vm.series.get(2, 0).expect("the motor's speed");
    assert_eq!(speed.kept(), 6_000, "the whole run again");
    let all: Vec<Sample> = speed.samples().collect();
    assert_eq!(
        all[all.len() - RING..],
        newest[..],
        "the ring's samples are the newest of them"
    );
    // The older ones are the trace's: the same ticks, 250 us apart.
    assert!(all.windows(2).all(|w| w[1].tick - w[0].tick == 250_000));
    vm.series.forget_older();
    assert_eq!(vm.series.get(2, 0).map(Series::kept), Some(RING));
}

#[test]
fn the_motor_loop_gets_the_circuits_workspace() {
    let (_, vm) = run_to_end(&motor_loop());
    assert_eq!(vm.workspace.scene(), SceneKind::Schematic);
    assert!(vm.workspace.shows(PanelKind::Plots));
    assert_eq!(vm.plots.seconds_per_tick, 1e-9);
}

/// The scenario the draft of a loaded scenario writes, loaded again by a fresh Host: its summary.
fn reloaded(s: &Scenario) -> (ViewModel, String) {
    let mut c = controller();
    let mut vm = ViewModel::new();
    vm.connect();
    pump(&mut c, &mut vm);
    vm.open_scenario(s.text(&s.hashes()).into_bytes());
    pump(&mut c, &mut vm);
    for bytes in s.modules().into_values() {
        vm.load_module(bytes);
    }
    pump(&mut c, &mut vm);
    let text = vm.draft.to_toml();
    let mut c2 = controller();
    let mut vm2 = ViewModel::new();
    vm2.connect();
    pump(&mut c2, &mut vm2);
    vm2.open_scenario(text.clone().into_bytes());
    pump(&mut c2, &mut vm2);
    for bytes in s.modules().into_values() {
        vm2.load_module(bytes);
    }
    pump(&mut c2, &mut vm2);
    (vm2, text)
}

#[test]
fn motor_loop_loaded_into_the_draft_and_saved_reads_back_to_the_same_scenario_hash() {
    // RFC 014 rule 15, item 1 and its row of the verification table: a scenario made of built-ins and
    // a guest controller is kept whole by the draft, with its change of the circuit's world.
    let s = motor_loop();
    let mut c = controller();
    let mut vm = ViewModel::new();
    vm.connect();
    pump(&mut c, &mut vm);
    vm.open_scenario(s.text(&s.hashes()).into_bytes());
    pump(&mut c, &mut vm);
    for bytes in s.modules().into_values() {
        vm.load_module(bytes);
    }
    pump(&mut c, &mut vm);
    let first = vm.scenario.clone().expect("loaded");
    assert!(vm.draft.dropped.is_empty() && vm.draft.can_apply());
    let (again, text) = reloaded(&s);
    let second = again.scenario.as_ref().expect("the draft's manifest loads");
    assert!(again.draft.dropped.is_empty());
    assert_eq!(
        second.sha256, first.sha256,
        "the same scenario hash:\n{text}"
    );
    assert_eq!(second.actors, first.actors);
    assert_eq!(second.connections, first.connections);
    assert_eq!(second.changes, first.changes);
}

#[test]
fn the_worlds_identity_base_the_draft_writes_is_the_models() {
    assert_eq!(
        florn_ui_model::draft::WORLD_IDENTITY_BASE,
        florn_model::manifest::WORLD_IDENTITY_BASE
    );
}

#[test]
fn every_shipped_scenario_reads_back_from_the_draft_to_its_hash() {
    // RFC 012 finding F-19: the summary carries each declared domain's table (`rc-step`'s empty
    // `[circuit]` among them), and the draft writes it back: no scenario is the exception.
    let mut differ = Vec::new();
    for shipped in florn_conformance::shipped::all() {
        let s = shipped.scenario;
        let mut c = controller();
        let mut vm = ViewModel::new();
        vm.connect();
        pump(&mut c, &mut vm);
        vm.open_scenario(s.text(&s.hashes()).into_bytes());
        pump(&mut c, &mut vm);
        for bytes in s.modules().into_values() {
            vm.load_module(bytes);
        }
        pump(&mut c, &mut vm);
        let Some(first) = vm.scenario.clone() else {
            continue;
        };
        if !vm.draft.can_apply() {
            differ.push(format!("{}: dropped {:?}", s.name, vm.draft.dropped));
            continue;
        }
        let (again, _) = reloaded(&s);
        match again.scenario.as_ref() {
            Some(second) if second.sha256 == first.sha256 => {}
            Some(_) => differ.push(format!("{}: another hash", s.name)),
            None => differ.push(format!("{}: does not load", s.name)),
        }
    }
    assert!(differ.is_empty(), "{differ:#?}");
}

// ---- the pictures of the review request: the waveform scene of a real run, drawn as SVG ----

#[test]
fn the_waveform_scene_of_the_motor_loop_is_drawn_and_kept_under_the_ceiling() {
    // The pictures of the review request are written when `FLORN_PICTURES` names a folder; the
    // assertions hold always: the plots of the real run, with the controller's series on, are a
    // handful of objects and the points of every polyline are bounded by the width.
    let (_, mut vm) = run_to_end(&motor_loop());
    vm.plots.viewport.size = florn_ui_model::Point { x: 800.0, y: 440.0 };
    let end = vm.run.now.map_or(0, |a| a.tick);
    vm.plots.viewport.fit(0, end);
    let sensors = florn_ui_scene::waveforms(&mut vm);
    for i in 0..3 {
        vm.plots.toggle(5, i);
    }
    let all = florn_ui_scene::waveforms(&mut vm);
    // The start-up: the first 60 ms, where the controller's steps are told apart.
    vm.plots.viewport.from = 0;
    vm.plots.viewport.span = 60_000_000;
    vm.plots.viewport.follow = false;
    let start = florn_ui_scene::waveforms(&mut vm);
    for scene in [&sensors, &all, &start] {
        assert!(scene.objects() < 100, "{} objects", scene.objects());
    }
    assert_eq!(
        (sensors.description.series, sensors.description.lanes),
        (1, 1)
    );
    assert_eq!((all.description.series, all.description.lanes), (4, 2));
    if let Ok(dir) = std::env::var("FLORN_PICTURES") {
        let dir = std::path::Path::new(&dir);
        std::fs::create_dir_all(dir).expect("the folder");
        for (name, title, scene) in [
            (
                "waveforms-sensors",
                "motor-loop: the motor's speed, the whole run",
                &sensors,
            ),
            (
                "waveforms-all",
                "motor-loop: the speed and the controller's series, in two lanes by unit",
                &all,
            ),
            (
                "waveforms-start",
                "motor-loop: the first 60 ms, the controller's steps",
                &start,
            ),
        ] {
            std::fs::write(
                dir.join(format!("{name}.svg")),
                common::picture::svg(scene, 800.0, 440.0, title),
            )
            .expect("the picture");
        }
    }
}

#[test]
fn a_move_backward_and_a_new_run_take_their_samples_out_of_the_series() {
    // RFC 009 rules 7 and 8 and RFC 014 rule 4: what the series hold after the instant a move
    // reached is gone, the run goes on from there under the same counts as the first time, and a
    // new run starts them again.
    let (mut c, mut vm) = run_to_end(&motor_loop());
    let whole = vm.series.get(2, 0).map(Series::count).expect("the speed");
    assert_eq!(whole, 1_500);
    assert!(vm.goto(500_000_000));
    pump(&mut c, &mut vm);
    let back = vm.series.get(2, 0).expect("the speed");
    assert!(
        back.latest().is_some_and(|s| s.tick < 500_000_000),
        "{:?}",
        back.latest()
    );
    assert_eq!(
        back.count(),
        500,
        "the samples at 0, 1 ms, ... 499 ms: the first is at start, none at the instant"
    );
    vm.run();
    pump(&mut c, &mut vm);
    while vm.run.state != RunState::Ended {
        pump(&mut c, &mut vm);
    }
    assert_eq!(
        vm.series.get(2, 0).map(Series::count),
        Some(whole),
        "the run again has the samples it had"
    );
    vm.new_run(Some(2));
    pump(&mut c, &mut vm);
    assert_eq!(
        vm.series.get(2, 0).map(Series::count),
        Some(0),
        "a new run starts them again"
    );
    assert!(vm.plots.viewport.follow && vm.plots.viewport.from == 0);
}

#[test]
fn the_summary_carries_a_domains_table_even_when_it_is_empty_and_nested_values_as_inline_toml() {
    let rc = florn_conformance::shipped::all()
        .into_iter()
        .map(|s| s.scenario)
        .find(|s| s.name == "rc-step")
        .expect("rc-step");
    let (_, vm) = {
        let mut c = controller();
        let mut vm = ViewModel::new();
        vm.connect();
        pump(&mut c, &mut vm);
        vm.open_scenario(rc.text(&rc.hashes()).into_bytes());
        pump(&mut c, &mut vm);
        (c, vm)
    };
    let s = vm.scenario.as_ref().expect("loaded");
    assert_eq!(s.tables, [("circuit".to_string(), String::new())]);
    assert!(vm.draft.to_toml().contains("\n[circuit]\n"));
    // The pid's `control-units` reach the front end as inline TOML.
    let (_, vm) = run_to_end(&motor_loop());
    let pid = vm
        .scenario
        .as_ref()
        .and_then(|s| s.modules.iter().find(|m| m.name == "pid"));
    let table = pid
        .and_then(|m| m.tables.iter().find(|(n, _)| n == "circuit"))
        .expect("the circuit table");
    let units = table
        .1
        .iter()
        .find(|(k, _)| k == "control-units")
        .expect("units");
    assert!(
        units.1.starts_with("{ ") && units.1.contains("input = \"rad/s\""),
        "{units:?}"
    );
}

#[test]
fn a_solver_profile_with_values_is_written_back_by_the_draft_to_the_same_hash() {
    // The table's body, not only its presence (RFC 012 finding F-19): `motor-loop` with a profile.
    let s = Scenario::raw(
        "motor-loop-profile",
        1_500_000_000,
        format!(
            "{}\n[circuit]\nstep = \"10us\"\ncontrol = \"fixed\"\nnewton.max-iterations = 80\nltol = 0.002\n",
            motor_loop_text()
        ),
        &["pid"],
    );
    let (again, text) = reloaded(&s);
    let mut c = controller();
    let mut vm = ViewModel::new();
    vm.connect();
    pump(&mut c, &mut vm);
    vm.open_scenario(s.text(&s.hashes()).into_bytes());
    pump(&mut c, &mut vm);
    for bytes in s.modules().into_values() {
        vm.load_module(bytes);
    }
    pump(&mut c, &mut vm);
    let first = vm.scenario.clone().expect("loaded");
    let table = first
        .tables
        .iter()
        .find(|(d, _)| d == "circuit")
        .expect("the profile");
    assert!(
        table.1.contains("step = \"10us\"") && table.1.contains("ltol = 0.002"),
        "{table:?}"
    );
    assert!(text.contains("[circuit]\n"), "{text}");
    let second = again.scenario.as_ref().expect("the draft's manifest loads");
    assert_eq!(second.sha256, first.sha256, "the same hash:\n{text}");
}

#[test]
fn a_learners_views_survive_the_draft_and_place_the_boxes_of_the_schematic() {
    // PR-53's review (F-19 extended): `[views.positions]` is carried by the scenario answer, written
    // back by the draft (the hash is the same: views are not hashed) and read by the schematic.
    let s = Scenario::raw(
        "motor-loop-views",
        1_500_000_000,
        format!(
            "{}\n[views]\nlayout = \"free\"\n[views.positions]\nvs = [0, 0]\nm1 = [300, 0]\nsp = [0, 200]\ntl = [300, 200]\npid = [600, 100]\n",
            motor_loop_text()
        ),
        &["pid"],
    );
    let (again, text) = reloaded(&s);
    let mut c = controller();
    let mut vm = ViewModel::new();
    vm.connect();
    pump(&mut c, &mut vm);
    vm.open_scenario(s.text(&s.hashes()).into_bytes());
    pump(&mut c, &mut vm);
    for bytes in s.modules().into_values() {
        vm.load_module(bytes);
    }
    pump(&mut c, &mut vm);
    let first = vm.scenario.clone().expect("loaded");
    assert!(
        first.views.contains("layout = \"free\"") && first.views.contains("positions"),
        "{:?}",
        first.views
    );
    assert!(text.contains("\n[views]\n"), "{text}");
    let second = again.scenario.as_ref().expect("the draft's manifest loads");
    assert_eq!(
        second.sha256, first.sha256,
        "views are not hashed, the draft is the same scenario"
    );
    assert_eq!(second.views, first.views, "and the layout is kept");
    let l = florn_ui_scene::schematic::Schematic::of(&first);
    let at = |name: &str| l.boxes.iter().find(|b| b.name == name).expect(name).min;
    assert_eq!((at("vs").x, at("vs").y), (0.0, 0.0));
    assert_eq!((at("pid").x, at("pid").y), (600.0, 100.0));
}

#[test]
fn a_set_point_changed_by_the_view_model_is_applied_at_a_boundary_and_the_speed_follows_it() {
    // RFC 014 rule 11 and rule 12 (J7): "a set-point change by the `source` intervention on the first
    // `constant`" of `motor-lab`; the intervention is listed, applied at an instant the Host reports,
    // and the loop settles on the new set point after the load step and its recovery.
    let lab = florn_conformance::circuit_scenarios::motor_lab();
    let mut c = controller();
    let mut vm = ViewModel::new();
    vm.connect();
    pump(&mut c, &mut vm);
    vm.open_scenario(lab.text(&lab.hashes()).into_bytes());
    pump(&mut c, &mut vm);
    for bytes in lab.modules().into_values() {
        vm.load_module(bytes);
    }
    pump(&mut c, &mut vm);
    vm.new_run(Some(1));
    pump(&mut c, &mut vm);
    let step_to = |c: &mut C, vm: &mut ViewModel, tick: u64| {
        vm.step(Unit::ToTick(tick));
        pump(c, vm);
    };
    step_to(&mut c, &mut vm, 900_000_000);
    let speed = |vm: &ViewModel| {
        vm.series
            .get(2, 0)
            .and_then(Series::latest)
            .expect("speed")
            .value
    };
    assert!(
        (speed(&vm) - 100.0).abs() < 3.0,
        "settled on 100 before the load step: {}",
        speed(&vm)
    );
    step_to(&mut c, &mut vm, 1_900_000_000);
    assert!(
        (speed(&vm) - 100.0).abs() < 3.0,
        "recovered from the load step: {}",
        speed(&vm)
    );
    // The first `constant` is the set point (identity 3): 150 rad/s.
    assert!(vm.set_source(3, "150rad/s"));
    pump(&mut c, &mut vm);
    while vm.run.state != RunState::Ended {
        vm.step(Unit::ToTick(vm.run.now.map_or(0, |a| a.tick) + 100_000_000));
        pump(&mut c, &mut vm);
    }
    assert_eq!(vm.interventions.len(), 1);
    let applied = vm.interventions[0]
        .applied_at
        .expect("applied at an instant the Host reports");
    assert!(
        applied.tick >= 1_899_000_000 && applied.tick < 2_000_000_000,
        "{applied:?}"
    );
    assert!(
        (speed(&vm) - 150.0).abs() < 4.5,
        "settled on the new set point: {}",
        speed(&vm)
    );
    // The picture of the review request: the whole lab run, the speed and the controller's series.
    if let Ok(dir) = std::env::var("FLORN_PICTURES") {
        for i in 0..3 {
            vm.plots.toggle(5, i);
        }
        vm.plots.viewport.size = florn_ui_model::Point { x: 900.0, y: 460.0 };
        let end = vm.run.now.map_or(0, |a| a.tick);
        vm.plots.viewport.fit(0, end);
        let scene = florn_ui_scene::waveforms(&mut vm);
        let dir = std::path::Path::new(&dir);
        std::fs::create_dir_all(dir).expect("the folder");
        std::fs::write(
            dir.join("waveforms-lab.svg"),
            common::picture::svg(
                &scene,
                900.0,
                460.0,
                "motor-lab: the load step at 1 s, the set point raised to 150 rad/s at 1.9 s",
            ),
        )
        .expect("the picture");
    }
}
