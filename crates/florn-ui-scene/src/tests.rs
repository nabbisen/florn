use super::*;
use florn_ui_model::florn_control::message::{
    ActorSummary, ConnectionSummary, DisplayPosition, Pacing, PortSummary, RunState, RunStateInfo,
    ScenarioSummary,
};
use florn_ui_model::florn_control::{Answer, Message};

/// The run state that names display run 0, as a page hears it before it reads a batch.
pub(crate) fn reads_display_run_0(vm: &mut ViewModel) {
    vm.apply(&Message::Answer(Answer::RunState(RunStateInfo {
        state: RunState::Ready,
        now: None,
        handled: 0,
        records: 0,
        chain: None,
        seed: None,
        pacing: Pacing::Fastest,
        ended: None,
        reproducible: true,
        run_id: None,
        display: Some(DisplayPosition { run: 0, batches: 0 }),
    })));
}

fn triangle() -> ViewModel {
    let port = |id: u32| PortSummary {
        id,
        name: format!("p{id}"),
        ty: "network/interface".into(),
    };
    let actor = |id: u32| ActorSummary {
        id,
        name: format!("r{id}"),
        module: Some("dv".into()),
        class: "default".into(),
        ports: vec![port(0), port(1)],
        config: Vec::new(),
        builtin: None,
    };
    let link = |id: u32, a: (u32, u32), b: (u32, u32)| ConnectionSummary {
        id,
        name: format!("c{id}"),
        ports: vec![a, b],
        ty: Some("network/link".into()),
        attrs: Vec::new(),
        per_port: Vec::new(),
    };
    let s = ScenarioSummary {
        name: "t".into(),
        sha256: String::new(),
        tick: "1ns".into(),
        end: 100,
        tie: "by-identity".into(),
        seed: 1,
        actors: vec![actor(1), actor(2), actor(3)],
        connections: vec![
            link(1000, (1, 0), (2, 0)),
            link(1001, (2, 1), (3, 0)),
            link(1002, (3, 1), (1, 1)),
        ],
        modules: Vec::new(),
        missing_modules: Vec::new(),
        domains: vec!["core".into(), "network".into()],
        changes: Vec::new(),
        classes: Vec::new(),
        limits: Vec::new(),
        tables: Vec::new(),
        views: String::new(),
    };
    let mut vm = ViewModel::new();
    vm.apply(&Message::Answer(Answer::Scenario(Some(s))));
    fit_all(&mut vm);
    vm
}

#[test]
fn the_triangle_is_drawn_whole_and_a_flight_moves() {
    use florn_ui_model::florn_control::display::Record;
    let mut vm = triangle();
    let s = build(&vm, 0);
    assert_eq!(s.nodes_visible, 3);
    assert_eq!(s.description.links, 3);
    let segs = s
        .items
        .iter()
        .find_map(|i| match i {
            Item::Lines { segments, .. } => Some(segments.len()),
            _ => None,
        })
        .unwrap();
    assert_eq!(segs, 3);
    // A flight on c0 from r1 (port index 0): at its sent tick it is on r1, half way at
    // half its delay, and gone once it arrived.
    reads_display_run_0(&mut vm);
    vm.display(&[
        Record::Flight {
            connection: 0,
            port: 0,
            delay: 10.0,
            sent: 20,
        },
        Record::Instant {
            tick: 20,
            run: 0,
            batch: 0,
        },
    ]);
    let at = |vm: &ViewModel, tick: u64| -> Vec<Point> {
        build(vm, tick)
            .items
            .iter()
            .find_map(|i| match i {
                Item::Circles { centers, fill, .. } if *fill == FLIGHT => Some(centers.clone()),
                _ => None,
            })
            .unwrap()
    };
    let l = Layout::of(&vm.topology);
    let r1 = vm.topology.viewport.world_to_screen(l.nodes[0]);
    let r2 = vm.topology.viewport.world_to_screen(l.nodes[1]);
    let p0 = at(&vm, 20)[0];
    let p5 = at(&vm, 25)[0];
    assert!((p0.x - r1.x).abs() < 1e-3 && (p0.y - r1.y).abs() < 1e-3);
    assert!(((p5.x - (r1.x + r2.x) / 2.0).abs()) < 1e-3);
    assert_eq!(
        at(&vm, 30).len(),
        1,
        "at its destination, the delivery not yet handled"
    );
    vm.display(&[Record::Instant {
        tick: 31,
        run: 0,
        batch: 1,
    }]);
    assert!(at(&vm, 31).is_empty());
    assert_eq!(build(&vm, 31).description.flights, 0);
}

#[test]
fn hit_testing_finds_nodes_and_links_and_states_show_by_shape() {
    let mut vm = triangle();
    let l = Layout::of(&vm.topology);
    let vp = vm.topology.viewport;
    let r2 = vp.world_to_screen(l.nodes[1]);
    assert_eq!(hit_test(&vm, r2, 8.0), Selection::Actor(2));
    let r3 = vp.world_to_screen(l.nodes[2]);
    let mid = Point {
        x: (r2.x + r3.x) / 2.0,
        y: (r2.y + r3.y) / 2.0,
    };
    assert_eq!(hit_test(&vm, mid, 8.0), Selection::Connection(1001));
    assert_eq!(
        hit_test(
            &vm,
            Point {
                x: -500.0,
                y: -500.0
            },
            8.0
        ),
        Selection::None
    );
    vm.topology.link_changed(1001, "enabled=false delay=2");
    vm.topology.faulted(3);
    vm.select(Selection::Actor(1));
    let s = build(&vm, 0);
    assert_eq!(s.description.links_down, 1);
    assert_eq!(s.description.faulted, 1);
    assert_eq!(s.description.selected.as_deref(), Some("r1"));
    assert!(
        s.items
            .iter()
            .any(|i| matches!(i, Item::Lines { stroke, .. } if stroke.dashed))
    );
    assert!(s.items.iter().any(|i| matches!(i, Item::Crosses { .. })));
}

/// A venue and four owners, each joined to it by a session with its latency (the lab's shape):
/// the venue is actor 1 and the owners 2 to 5, with 1 ms, 1 ms, 1 ms and 20 ms.
fn market() -> ViewModel {
    let port = |id: u32, name: &str| PortSummary {
        id,
        name: name.into(),
        ty: "market/session".into(),
    };
    let actor =
        |id: u32, name: &str, builtin: Option<&str>, ports: Vec<PortSummary>| ActorSummary {
            id,
            name: name.into(),
            module: None,
            class: "default".into(),
            ports,
            config: Vec::new(),
            builtin: builtin.map(Into::into),
        };
    let session = |id: u32, owner: u32, latency: &str| ConnectionSummary {
        id,
        name: format!("s{id}"),
        ports: vec![(1, id - 1000), (owner, 0)],
        ty: Some("market/session".into()),
        attrs: vec![("latency".into(), latency.into())],
        per_port: Vec::new(),
    };
    let s = ScenarioSummary {
        name: "m".into(),
        sha256: String::new(),
        tick: "1ns".into(),
        end: 100,
        tie: "by-identity".into(),
        seed: 1,
        actors: vec![
            actor(
                1,
                "venue",
                Some("market/venue"),
                (0..4).map(|i| port(i, &format!("s{i}"))).collect(),
            ),
            actor(2, "flow", Some("market/flow"), vec![port(0, "venue")]),
            actor(3, "maker", None, vec![port(0, "venue")]),
            actor(4, "fast", None, vec![port(0, "venue")]),
            actor(5, "slow", None, vec![port(0, "venue")]),
        ],
        connections: vec![
            session(1000, 2, "1000000ns"),
            session(1001, 3, "1000000ns"),
            session(1002, 4, "1000000ns"),
            session(1003, 5, "20000000ns"),
        ],
        modules: Vec::new(),
        missing_modules: Vec::new(),
        domains: vec!["core".into(), "market".into()],
        changes: Vec::new(),
        classes: Vec::new(),
        limits: Vec::new(),
        tables: Vec::new(),
        views: String::new(),
    };
    let mut vm = ViewModel::new();
    vm.apply(&Message::Answer(Answer::Scenario(Some(s))));
    fit_all(&mut vm);
    vm
}

#[test]
fn the_sessions_of_a_market_are_a_star_around_the_venue() {
    let vm = market();
    let l = Layout::of(&vm.topology);
    // The venue (the first node) is at the middle; the four owners are one radius from it, a
    // quarter of a turn apart, the first straight up.
    assert_eq!(l.nodes[0], Point { x: 0.0, y: 0.0 });
    let r = (l.nodes[1].x.powi(2) + l.nodes[1].y.powi(2)).sqrt();
    assert!(r >= 2.0 * layout::SPACING - 0.01, "far enough apart: {r}");
    for p in &l.nodes[1..] {
        let d = (p.x.powi(2) + p.y.powi(2)).sqrt();
        assert!((d - r).abs() < 0.01, "one radius: {d} against {r}");
    }
    assert!(
        l.nodes[1].x.abs() < 0.01 && l.nodes[1].y < 0.0,
        "the first is straight up"
    );
    assert!(
        (l.nodes[2].x - r).abs() < 0.01 && l.nodes[2].y.abs() < 0.01,
        "a quarter turn on"
    );
}

#[test]
fn a_network_keeps_its_ring_and_no_line_says_a_latency() {
    let vm = triangle();
    assert_eq!(vm.topology.center, None);
    let l = Layout::of(&vm.topology);
    assert!(l.nodes.iter().all(|p| p.x != 0.0 || p.y != 0.0));
    let scene = build(&vm, 0);
    let words = labels_of(&scene);
    assert!(words.iter().all(|w| !w.contains("ms")), "{words:?}");
}

fn labels_of(scene: &Scene) -> Vec<String> {
    scene
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Labels { labels, .. } => Some(labels.iter().map(|(_, t)| t.clone())),
            _ => None,
        })
        .flatten()
        .collect()
}

#[test]
fn each_line_of_a_markets_star_says_its_latency_in_the_unit_its_size_calls_for() {
    let vm = market();
    let scene = build(&vm, 0);
    let mut words = labels_of(&scene);
    words.sort();
    // The five names and the four latencies: three of 1 ms and one of 20 ms.
    for want in ["1 ms", "1 ms", "1 ms", "20 ms"] {
        let at = words.iter().position(|w| w == want);
        assert!(at.is_some(), "{want} in {words:?}");
        words.remove(at.unwrap());
    }
    assert_eq!(words.len(), 5, "only the names are left: {words:?}");
}
