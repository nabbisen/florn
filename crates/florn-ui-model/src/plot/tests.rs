use super::*;
use crate::series::{Sample, Series, Source};

fn viewport() -> PlotViewport {
    PlotViewport {
        from: 0,
        span: 1_000,
        follow: true,
        whole: false,
        size: Point { x: 664.0, y: 300.0 },
    }
}

fn series(controller: bool) -> Series {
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
        None,
        controller,
    );
    s.push(Sample {
        tick: 1,
        value: 1.0,
    });
    s
}

#[test]
fn the_plot_area_is_inside_the_margins_and_a_tick_maps_into_it() {
    let v = viewport();
    let [x, y, w, h] = v.area();
    assert_eq!((x, y), (MARGIN_LEFT, MARGIN_TOP));
    assert_eq!(w, 664.0 - MARGIN_LEFT - MARGIN_RIGHT);
    assert_eq!(h, 300.0 - MARGIN_TOP - MARGIN_BOTTOM);
    assert_eq!(v.x_of(0), x);
    assert_eq!(v.x_of(500), x + w / 2.0);
    assert_eq!(v.tick_at(x + w / 2.0), 500);
    assert_eq!(v.to(), 999);
    assert_eq!(v.columns(), w as usize);
}

#[test]
fn a_following_window_ends_at_the_instant_and_a_released_one_stays() {
    let mut v = viewport();
    v.follow_run(500);
    assert_eq!(v.from, 0, "before the window has filled it starts at 0");
    v.follow_run(5_000);
    assert_eq!((v.from, v.to()), (4_001, 5_000));
    v.pan_by(10.0);
    assert!(!v.follow, "a drag releases it");
    let from = v.from;
    v.follow_run(9_000);
    assert_eq!(v.from, from, "a released window does not move");
}

#[test]
fn zoom_keeps_the_tick_under_the_pointer_and_releases_the_window() {
    let mut v = viewport();
    let anchor_px = v.area()[0] + v.area()[2] / 4.0;
    let before = v.tick_at(anchor_px);
    v.zoom_at(anchor_px, 2.0);
    assert!(!v.follow);
    assert_eq!(v.span, 500);
    let after = v.tick_at(anchor_px);
    assert!(before.abs_diff(after) <= 1, "{before} {after}");
}

#[test]
fn a_pan_to_before_the_start_stops_at_the_start() {
    let mut v = viewport();
    v.pan_by(10_000.0);
    assert_eq!(v.from, 0);
}

#[test]
fn fit_shows_what_the_run_produced_and_follows_again() {
    let mut v = viewport();
    v.pan_by(5.0);
    v.fit(100, 4_099);
    assert_eq!((v.from, v.span, v.follow), (100, 4_000, true));
    v.fit(0, 0);
    assert_eq!(v.span, 2, "never an empty window");
}

#[test]
fn sensors_are_on_by_default_and_controllers_off_and_a_toggle_flips_either() {
    let mut p = Plots::default();
    let (sensor, controller) = (series(false), series(true));
    assert!(p.shown(&sensor));
    assert!(!p.shown(&controller));
    p.toggle(2, 0);
    assert!(
        !p.shown(&sensor) && p.shown(&controller),
        "same actor and index in the fixture"
    );
    p.toggle(2, 0);
    assert!(p.shown(&sensor));
    p.toggle(2, 0);
    p.reset("1us");
    assert!(p.shown(&sensor), "a new scenario forgets the toggles");
    assert_eq!(p.seconds_per_tick, 1e-6);
}

#[test]
fn a_ticks_length_is_read_from_the_scenarios_text() {
    assert_eq!(time_base("1ns"), Some(1e-9));
    assert_eq!(time_base("100us"), Some(100e-6));
    assert_eq!(time_base("1ms"), Some(1e-3));
    assert_eq!(time_base("2s"), Some(2.0));
    assert_eq!(time_base("ns"), None);
    assert_eq!(time_base("3parsecs"), None);
}

#[test]
fn an_axis_steps_by_one_two_or_five_times_a_power_of_ten() {
    assert_eq!(nice_step(10.0, 5), 2.0);
    assert_eq!(nice_step(1.0, 10), 0.1);
    assert_eq!(nice_step(0.04, 4), 0.01);
    assert_eq!(nice_step(7.0, 3), 5.0);
    assert_eq!(nice_step(0.0, 5), 1.0);
    assert_eq!(nice_step(f64::NAN, 5), 1.0);
    assert_eq!(nice_step(100.0, 0), 100.0);
}

fn set_of(samples: &[(u64, f32)]) -> SeriesSet {
    use florn_control::message::{ActorSummary, PortSummary, ScenarioSummary};
    let s = ScenarioSummary {
        name: "t".into(),
        sha256: String::new(),
        tick: "1ns".into(),
        end: 1_000_000,
        tie: "by-identity".into(),
        seed: 1,
        actors: vec![ActorSummary {
            id: 2,
            name: "m1".into(),
            module: None,
            class: "default".into(),
            ports: vec![PortSummary {
                id: 2,
                name: "speed".into(),
                ty: "circuit/signal-out".into(),
            }],
            config: Vec::new(),
            builtin: Some("circuit/dc-motor".into()),
        }],
        connections: Vec::new(),
        modules: Vec::new(),
        missing_modules: Vec::new(),
        domains: vec!["core".into(), "circuit".into()],
        changes: Vec::new(),
        classes: Vec::new(),
        limits: Vec::new(),
        tables: Vec::new(),
        views: String::new(),
    };
    let mut set = SeriesSet::of(&s, &crate::workspace::Drawn::CIRCUIT);
    for (t, v) in samples {
        set.display(0, 0, *v, *t);
    }
    set
}

#[test]
fn the_arrow_keys_move_the_cursor_one_sample_of_the_focused_series_and_stop_at_the_ends() {
    let set = set_of(&[(100, 1.0), (200, 2.0), (300, 3.0)]);
    let mut p = Plots::default();
    p.viewport.span = 1_000;
    p.step_cursor(&set, 250, 1);
    assert_eq!(p.cursor, Some(300), "the next sample after the instant");
    p.step_cursor(&set, 250, 1);
    assert_eq!(p.cursor, Some(300), "the end");
    p.step_cursor(&set, 250, -1);
    assert_eq!(p.cursor, Some(200));
    p.step_cursor(&set, 250, -5);
    assert_eq!(p.cursor, Some(100), "the start");
    p.step_cursor(&set, 250, 2);
    assert_eq!(p.cursor, Some(300), "two at once");
    // From the instant, back: the sample before it.
    let mut q = Plots::default();
    q.step_cursor(&set, 250, -1);
    assert_eq!(q.cursor, Some(200));
}

#[test]
fn home_and_end_go_to_the_ends_and_the_page_keys_by_the_window() {
    let set = set_of(&[(100, 1.0), (200, 2.0), (300, 3.0), (900, 9.0)]);
    let mut p = Plots::default();
    p.viewport.from = 0;
    p.viewport.span = 400;
    p.cursor_to_end(&set, true);
    assert_eq!(p.cursor, Some(900));
    assert!(
        !p.viewport.follow && p.viewport.to() >= 900,
        "the window shows it"
    );
    p.cursor_to_end(&set, false);
    assert_eq!(p.cursor, Some(100));
    assert!(p.viewport.from <= 100);
    p.page_cursor(&set, 0, true);
    assert_eq!(
        p.cursor,
        Some(300),
        "100 + 400 lands at 500: the sample at or before it"
    );
    p.page_cursor(&set, 0, true);
    assert_eq!(
        p.cursor,
        Some(900),
        "and again: it lands on 700, the page moves on to the next"
    );
    p.page_cursor(&set, 0, true);
    assert_eq!(p.cursor, Some(900), "at the end it stays");
    p.page_cursor(&set, 0, false);
    assert_eq!(
        p.cursor,
        Some(300),
        "500 back from 900: the sample at or before 500"
    );
    p.page_cursor(&set, 0, false);
    assert_eq!(p.cursor, Some(100));
    p.page_cursor(&set, 0, false);
    assert_eq!(p.cursor, Some(100), "at the start it stays");
}

#[test]
fn the_table_twin_has_a_row_for_each_shown_series_with_its_value_at_the_cursor() {
    let set = set_of(&[(100, 1.0), (200, 2.0)]);
    let mut p = Plots::default();
    let rows = p.rows(&set, 150);
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (
            rows[0].label.as_str(),
            rows[0].value,
            rows[0].at,
            rows[0].focused
        ),
        ("m1.speed", Some(1.0), Some(100), true)
    );
    assert_eq!(rows[0].unit.as_deref(), Some("rad/s"));
    p.cursor = Some(250);
    assert_eq!(p.rows(&set, 150)[0].value, Some(2.0));
    p.cursor = Some(50);
    assert_eq!(p.rows(&set, 150)[0].value, None, "before the first sample");
    p.toggle(2, 0);
    assert!(
        p.rows(&set, 150).is_empty(),
        "a series that is off has no row"
    );
    assert!(p.focused(&set).is_none());
    p.follow_instant();
    assert_eq!(p.cursor, None);
}

#[test]
fn a_cursor_on_the_windows_last_tick_keeps_the_window_following_and_one_beyond_releases_it() {
    let mut p = Plots::default();
    p.viewport.from = 0;
    p.viewport.span = 1_000;
    p.viewport.follow = true;
    p.put_cursor(999);
    assert!(
        p.viewport.follow && p.viewport.from == 0,
        "inside: nothing moves"
    );
    p.put_cursor(1_000);
    assert!(
        !p.viewport.follow,
        "outside: the window is released to show it"
    );
    assert_eq!(p.viewport.to(), 1_000);
    p.put_cursor(0);
    assert_eq!(
        p.viewport.from, 0,
        "before the window (now 1 to 1,000): it starts at the cursor"
    );
}

#[test]
fn a_new_run_keeps_a_fit_and_not_a_window_the_person_took() {
    let mut p = Plots {
        viewport: viewport(),
        ..Plots::default()
    };
    p.viewport.whole = true;
    p.viewport.from = 500;
    p.new_run();
    assert!(p.viewport.whole && p.viewport.follow && p.viewport.from == 0);
    p.viewport.pan_by(5.0);
    assert!(!p.viewport.whole && !p.viewport.follow);
    p.new_run();
    assert!(!p.viewport.whole && p.viewport.follow);
}
