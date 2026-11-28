use super::*;
use florn_ui_model::florn_control::message::{ActorSummary, PortSummary};
use florn_ui_model::florn_control::{Answer, Message};
use florn_ui_model::topology::Point;

fn port(id: u32, name: &str, ty: &str) -> PortSummary {
    PortSummary {
        id,
        name: name.into(),
        ty: ty.into(),
    }
}

fn pins(a: &str, b: &str) -> Vec<PortSummary> {
    vec![port(0, a, "circuit/pin"), port(1, b, "circuit/pin")]
}

fn builtin(id: u32, name: &str, kind: &str, ports: Vec<PortSummary>) -> ActorSummary {
    ActorSummary {
        id,
        name: name.into(),
        module: None,
        class: "default".into(),
        ports,
        config: Vec::new(),
        builtin: Some(kind.into()),
    }
}

fn connection(
    id: u32,
    name: &str,
    ty: &str,
    ports: Vec<(u32, u32)>,
    ground: bool,
) -> ConnectionSummary {
    ConnectionSummary {
        id,
        name: name.into(),
        ports,
        ty: Some(ty.into()),
        attrs: if ground {
            vec![("ground".into(), "true".into())]
        } else {
            Vec::new()
        },
        per_port: Vec::new(),
    }
}

/// A source, a resistor, a voltmeter across it with its signal into a controller (a guest).
fn loop_scenario() -> ScenarioSummary {
    ScenarioSummary {
        name: "loop".into(),
        sha256: String::new(),
        tick: "1ns".into(),
        end: 1_000,
        tie: "by-identity".into(),
        seed: 1,
        actors: vec![
            // Listed out of order: the layout orders them by kind and identity.
            ActorSummary {
                id: 9,
                name: "pid".into(),
                module: Some("pid".into()),
                class: "default".into(),
                ports: vec![
                    port(0, "measurement", "circuit/signal-in"),
                    port(1, "output", "circuit/signal-out"),
                    port(2, "net", "network/interface"),
                ],
                config: Vec::new(),
                builtin: None,
            },
            builtin(
                3,
                "vm",
                "circuit/voltmeter",
                vec![
                    port(0, "p", "circuit/pin"),
                    port(1, "n", "circuit/pin"),
                    port(2, "v", "circuit/signal-out"),
                ],
            ),
            builtin(2, "r", "circuit/resistor", pins("a", "b")),
            builtin(1, "vs", "circuit/voltage-source", pins("p", "n")),
        ],
        connections: vec![
            connection(
                100,
                "in",
                "circuit/net",
                vec![(1, 0), (2, 0), (3, 0)],
                false,
            ),
            connection(
                101,
                "gnd",
                "circuit/net",
                vec![(1, 1), (2, 1), (3, 1)],
                true,
            ),
            connection(102, "v", "circuit/signal", vec![(3, 2), (9, 0)], false),
            connection(103, "wire", "network/link", vec![(9, 2)], false),
        ],
        modules: Vec::new(),
        missing_modules: Vec::new(),
        domains: vec!["core".into(), "circuit".into()],
        changes: Vec::new(),
        classes: Vec::new(),
        limits: Vec::new(),
        tables: Vec::new(),
        views: String::new(),
    }
}

fn model(s: ScenarioSummary) -> ViewModel {
    let mut vm = ViewModel::new();
    vm.apply(&Message::Answer(Answer::Scenario(Some(s))));
    vm
}

#[test]
fn sources_are_left_then_the_plant_then_sensors_then_the_guests() {
    let l = Schematic::of(&loop_scenario());
    let order: Vec<u32> = {
        let mut b: Vec<_> = l.boxes.iter().collect();
        b.sort_by(|a, c| a.min.x.total_cmp(&c.min.x));
        b.iter().map(|b| b.actor).collect()
    };
    assert_eq!(
        order,
        [1, 2, 3, 9],
        "source, resistor, voltmeter, controller"
    );
    assert!(l.boxes.iter().all(|b| b.row == 0));
}

#[test]
fn pins_are_on_the_top_edge_and_the_signal_ports_on_the_bottom() {
    let l = Schematic::of(&loop_scenario());
    let vm = l.box_of(3).expect("the voltmeter");
    for a in &vm.anchors {
        match a.ty.as_str() {
            "circuit/pin" => {
                assert_eq!((a.edge, a.at.y), (Edge::Top, vm.min.y), "{a:?}");
            }
            _ => assert_eq!((a.edge, a.at.y), (Edge::Bottom, vm.max().y), "{a:?}"),
        }
        assert!(
            a.at.x > vm.min.x && a.at.x < vm.max().x,
            "inside the edge: {a:?}"
        );
    }
    // Two pins on the top edge are told apart, in port order.
    let top: Vec<f32> = vm
        .anchors
        .iter()
        .filter(|a| a.edge == Edge::Top)
        .map(|a| a.at.x)
        .collect();
    assert!(top.len() == 2 && top[0] < top[1]);
    // The controller's signal ports and its network port are on the bottom, in port order.
    let ctl = l.box_of(9).expect("the controller");
    assert_eq!(
        ctl.anchors
            .iter()
            .filter(|a| a.edge == Edge::Bottom)
            .count(),
        3
    );
}

#[test]
fn a_net_is_one_bus_across_its_pins_with_a_stub_to_each_and_the_ground_is_marked() {
    let l = Schematic::of(&loop_scenario());
    let bus = |id: u32| l.routes.iter().find(|r| r.connection == id).expect("route");
    let vin = bus(100);
    assert_eq!(vin.kind, RouteKind::Net { ground: false });
    // Three pins: three vertical stubs and one horizontal bus above the boxes' top edge.
    let stubs: Vec<_> = vin.segments.iter().filter(|g| g[0] == g[2]).collect();
    let rails: Vec<_> = vin.segments.iter().filter(|g| g[1] == g[3]).collect();
    assert_eq!((stubs.len(), rails.len()), (3, 1));
    let top = l.box_of(1).unwrap().min.y;
    assert!(rails[0][1] < top, "the bus is in the band above the row");
    let xs: Vec<f32> = [(1u32, 0u32), (2, 0), (3, 0)]
        .iter()
        .map(|(a, p)| l.box_of(*a).unwrap().anchor(*p).unwrap().at.x)
        .collect();
    assert_eq!(rails[0][0], xs.iter().cloned().fold(f32::MAX, f32::min));
    assert_eq!(rails[0][2], xs.iter().cloned().fold(f32::MIN, f32::max));
    assert_eq!(vin.dots.len(), 3);
    // The ground carries a symbol: more segments than a bus of the same pins.
    let gnd = bus(101);
    assert_eq!(gnd.kind, RouteKind::Net { ground: true });
    assert_eq!(gnd.segments.len(), vin.segments.len() + 5);
    // Two nets do not share a lane.
    assert_ne!(
        rails[0][1],
        gnd.segments
            .iter()
            .find(|g| g[1] == g[3] && g[0] != g[2])
            .unwrap()[1]
    );
}

#[test]
fn a_signal_is_an_arrow_from_its_producer_to_its_consumers_below_the_boxes() {
    let l = Schematic::of(&loop_scenario());
    let sig = l.routes.iter().find(|r| r.connection == 102).unwrap();
    assert_eq!(sig.kind, RouteKind::Signal);
    // One consumer: one arrow head (two strokes), at the controller's measurement port.
    assert_eq!(sig.heads.len(), 1);
    let ctl = l.box_of(9).unwrap().anchor(0).unwrap().at;
    assert_eq!((sig.heads[0][0], sig.heads[0][1]), (ctl.x, ctl.y));
    let bottom = l.box_of(3).unwrap().max().y;
    let wire = sig
        .segments
        .iter()
        .find(|g| g[1] == g[3] && g[0] != g[2])
        .unwrap();
    assert!(wire[1] > bottom, "the wire is in the band below the row");
}

#[test]
fn another_domains_connection_is_a_plain_line_in_its_own_item() {
    let l = Schematic::of(&loop_scenario());
    let link = l.routes.iter().find(|r| r.connection == 103).unwrap();
    assert_eq!(link.kind, RouteKind::Link);
    assert!(link.heads.is_empty());
    let mut vm = model(loop_scenario());
    fit(&mut vm, &l);
    let scene = build(&vm, &l);
    let dashed = scene
        .items
        .iter()
        .any(|i| matches!(i, Item::Lines { stroke, .. } if stroke.dashed));
    assert!(
        dashed,
        "a link is dashed, as the topology draws a link that is not up"
    );
}

#[test]
fn boxes_wrap_into_rows_and_a_net_across_rows_is_drawn_in_each() {
    let mut s = loop_scenario();
    for k in 0..12u32 {
        s.actors.push(builtin(
            20 + k,
            &format!("r{k}"),
            "circuit/resistor",
            pins("a", "b"),
        ));
    }
    // One net with a pin in the first row and a pin in the last.
    s.connections.push(connection(
        200,
        "long",
        "circuit/net",
        vec![(2, 1), (31, 1)],
        false,
    ));
    let l = Schematic::of(&s);
    let rows = l.boxes.iter().map(|b| b.row).max().unwrap() + 1;
    assert_eq!(rows, 2, "16 boxes in rows of {ROW_MAX}");
    assert!(
        l.boxes.iter().all(|b| {
            l.boxes.iter().filter(|o| o.actor != b.actor).all(|o| {
                b.max().x <= o.min.x
                    || o.max().x <= b.min.x
                    || b.max().y <= o.min.y
                    || o.max().y <= b.min.y
            })
        }),
        "no two boxes overlap"
    );
    let long = l.routes.iter().find(|r| r.connection == 200).unwrap();
    // One pin in each row: a stub in each, ending in the lane of its own row's band.
    let stubs: Vec<&[f32; 4]> = long.segments.iter().filter(|g| g[0] == g[2]).collect();
    assert_eq!(stubs.len(), 2, "{:?}", long.segments);
    assert!(stubs[0][3] < stubs[1][3] - BOX_H, "in two rows' bands");
    // The second row is below the first, bands included.
    let first = l.box_of(1).unwrap().min.y;
    let last = l
        .boxes
        .iter()
        .filter(|b| b.row == 1)
        .map(|b| b.min.y)
        .fold(f32::MAX, f32::min);
    assert!(last > first + BOX_H);
}

#[test]
fn the_layout_is_the_same_every_time_and_a_digest_names_it() {
    let (a, b) = (
        Schematic::of(&loop_scenario()),
        Schematic::of(&loop_scenario()),
    );
    assert_eq!(a, b);
    assert_eq!(a.digest(), b.digest());
    let mut s = loop_scenario();
    s.actors[3].name = "renamed".into();
    assert_eq!(
        Schematic::of(&s).digest(),
        a.digest(),
        "a name is not a place"
    );
    s.actors
        .push(builtin(4, "c", "circuit/capacitor", pins("a", "b")));
    assert_ne!(Schematic::of(&s).digest(), a.digest());
    // The order the scenario lists its actors in does not matter.
    let mut t = loop_scenario();
    t.actors.reverse();
    assert_eq!(Schematic::of(&t).digest(), a.digest());
}

#[test]
fn a_box_is_hit_before_a_wire_and_a_wire_by_its_distance() {
    let l = Schematic::of(&loop_scenario());
    let mut vm = model(loop_scenario());
    fit(&mut vm, &l);
    let at = |p: Point| vm.topology.viewport.world_to_screen(p);
    let r = l.box_of(2).unwrap();
    let centre = at(Point {
        x: r.min.x + BOX_W / 2.0,
        y: r.min.y + BOX_H / 2.0,
    });
    assert_eq!(hit_test(&vm, &l, centre, 6.0), Selection::Actor(2));
    let bus = l.routes.iter().find(|r| r.connection == 100).unwrap();
    let rail = bus
        .segments
        .iter()
        .find(|g| g[1] == g[3] && g[0] != g[2])
        .unwrap();
    let on = at(Point {
        x: (rail[0] + rail[2]) / 2.0,
        y: rail[1],
    });
    assert_eq!(hit_test(&vm, &l, on, 6.0), Selection::Connection(100));
    assert_eq!(
        hit_test(
            &vm,
            &l,
            Point {
                x: -500.0,
                y: -500.0
            },
            6.0
        ),
        Selection::None
    );
}

#[test]
fn the_scene_marks_the_selected_a_faulted_box_with_a_cross_and_describes_what_it_draws() {
    let l = Schematic::of(&loop_scenario());
    let mut vm = model(loop_scenario());
    fit(&mut vm, &l);
    vm.select(Selection::Actor(2));
    vm.topology.faulted(9);
    let scene = build(&vm, &l);
    assert_eq!(scene.description.nodes, 4);
    assert_eq!(scene.description.links, 4);
    assert_eq!(scene.description.faulted, 1);
    assert_eq!(scene.description.selected.as_deref(), Some("r"));
    assert!(
        scene
            .items
            .iter()
            .any(|i| matches!(i, Item::Crosses { centers, .. } if centers.len() == 1))
    );
    let heavy = scene
        .items
        .iter()
        .any(|i| matches!(i, Item::Rects { stroke: Some(s), .. } if s.color == NODE_SELECTED));
    assert!(heavy, "the selected box has its own outline");
    // A box and its kind are written when there is room.
    assert!(scene.items.iter().any(|i| matches!(i, Item::Labels { labels, .. } if labels.iter().any(|(_, t)| t == "circuit/resistor"))));
    // Zoomed far out there is no text to read.
    vm.topology.viewport.zoom = 0.1;
    let far = build(&vm, &l);
    assert!(!far.items.iter().any(|i| matches!(i, Item::Labels { .. })));
}

#[test]
fn an_empty_scenario_has_an_empty_schematic() {
    let mut s = loop_scenario();
    s.actors.clear();
    s.connections.clear();
    let l = Schematic::of(&s);
    assert!(l.boxes.is_empty() && l.routes.is_empty());
    assert_eq!((l.min, l.max), (Point::default(), Point::default()));
}

#[test]
fn the_view_chooses_the_scene_by_the_workspace_and_keeps_the_layout_for_the_scenario() {
    use crate::View;
    // A circuit scenario: the schematic, laid out once.
    let mut vm = model(loop_scenario());
    let mut view = View::default();
    view.fit(&mut vm);
    let scene = view.scene(&vm, 0);
    assert_eq!(scene.description.nodes, 4);
    assert_eq!(scene.nodes_visible, 4);
    let digest = view.digest(&vm).expect("a layout");
    assert_eq!(digest, Schematic::of(&loop_scenario()).digest());
    assert_eq!(
        view.hit_test(
            &vm,
            Point {
                x: -900.0,
                y: -900.0
            },
            6.0
        ),
        Selection::None
    );
    // Another scenario: another layout.
    let mut other = loop_scenario();
    other.sha256 = "ab".into();
    other.actors.pop();
    let vm2 = model(other);
    assert_ne!(view.digest(&vm2), Some(digest));
    // A network scenario: the topology's scene, and no layout is asked for.
    let mut net = loop_scenario();
    net.domains = vec!["core".into(), "network".into()];
    let vm3 = model(net);
    assert_eq!(
        vm3.workspace.scene(),
        florn_ui_model::workspace::SceneKind::Topology
    );
    let scene = view.scene(&vm3, 0);
    assert_eq!(scene.description.nodes, 4);
}

#[test]
fn a_sensor_is_to_the_right_of_the_plant_whatever_its_identity() {
    let mut s = loop_scenario();
    // The voltmeter has the lowest identity of the plant and its sensors.
    s.actors[1].id = 0;
    s.connections.clear();
    let l = Schematic::of(&s);
    let x = |id: u32| l.box_of(id).unwrap().min.x;
    assert!(
        x(2) < x(0),
        "the resistor before the voltmeter: {} {}",
        x(2),
        x(0)
    );
    assert!(x(0) < x(9), "the voltmeter before the guest");
}

#[test]
fn the_ground_symbol_is_three_bars_of_falling_width_under_the_buses_end() {
    let l = Schematic::of(&loop_scenario());
    let gnd = l.routes.iter().find(|r| r.connection == 101).unwrap();
    let widths: Vec<f32> = gnd
        .segments
        .iter()
        .filter(|g| g[1] == g[3] && g[2] - g[0] > 0.0 && g[2] - g[0] <= 12.0)
        .map(|g| g[2] - g[0])
        .collect();
    assert_eq!(widths, [12.0, 8.0, 4.0]);
    let stem = gnd
        .segments
        .iter()
        .find(|g| g[0] == g[2] && (g[3] - g[1] - 5.0).abs() < 1e-3);
    assert!(stem.is_some(), "a stem of five units hangs from the bus");
}

#[test]
fn rows_hold_eight_boxes_a_ninth_begins_the_next() {
    let mut s = loop_scenario();
    s.connections.clear();
    s.actors.clear();
    for k in 0..17u32 {
        s.actors.push(builtin(
            k + 1,
            &format!("r{k}"),
            "circuit/resistor",
            pins("a", "b"),
        ));
    }
    let l = Schematic::of(&s);
    let in_row = |r: usize| l.boxes.iter().filter(|b| b.row == r).count();
    assert_eq!((in_row(0), in_row(1), in_row(2)), (8, 8, 1));
}

#[test]
fn a_band_that_grows_moves_the_boxes_down_and_the_digest_says_so() {
    // The same boxes at the same x: one more net in the row makes a taller band above it.
    let a = Schematic::of(&loop_scenario());
    let mut s = loop_scenario();
    s.connections.push(connection(
        104,
        "extra",
        "circuit/net",
        vec![(1, 0), (2, 0)],
        false,
    ));
    let b = Schematic::of(&s);
    assert_eq!(a.box_of(1).unwrap().min.x, b.box_of(1).unwrap().min.x);
    assert!(b.box_of(1).unwrap().min.y > a.box_of(1).unwrap().min.y);
    assert_ne!(a.digest(), b.digest());
    // A move in y alone: the same digest function sees it.
    let mut c = a.clone();
    for b in &mut c.boxes {
        b.min.y += 4.0;
        for x in &mut b.anchors {
            x.at.y += 4.0;
        }
    }
    assert_ne!(a.digest(), c.digest());
}

#[test]
fn a_wire_is_hit_within_the_radius_in_pixels_at_any_zoom() {
    let l = Schematic::of(&loop_scenario());
    let mut vm = model(loop_scenario());
    fit(&mut vm, &l);
    vm.topology.viewport.zoom = 2.0;
    let bus = l.routes.iter().find(|r| r.connection == 100).unwrap();
    let rail = bus
        .segments
        .iter()
        .find(|g| g[1] == g[3] && g[0] != g[2])
        .unwrap();
    let on = vm.topology.viewport.world_to_screen(Point {
        x: (rail[0] + rail[2]) / 2.0,
        y: rail[1],
    });
    let near = Point {
        x: on.x,
        y: on.y - 5.0,
    };
    let far = Point {
        x: on.x,
        y: on.y - 10.0,
    };
    assert_eq!(hit_test(&vm, &l, near, 6.0), Selection::Connection(100));
    assert_eq!(
        hit_test(&vm, &l, far, 6.0),
        Selection::None,
        "ten pixels is beyond six"
    );
}

#[test]
fn positions_are_read_from_the_views_text_as_the_host_shows_it() {
    let v = view_positions(
        "layout = \"free\"\npositions = { r1 = [100, 40.5], \"vs\" = [0, 0], bad = [1] }\n",
    );
    assert_eq!(
        v,
        [
            ("r1".to_string(), Point { x: 100.0, y: 40.5 }),
            ("vs".to_string(), Point { x: 0.0, y: 0.0 })
        ]
    );
    assert!(view_positions("").is_empty());
    assert!(
        view_positions("positions = { r1 = [1, 2]").is_empty(),
        "no closing brace"
    );
    assert!(view_positions("layout = \"x\"\n").is_empty());
}

#[test]
fn a_learners_positions_place_the_boxes_when_they_place_every_actor_and_not_otherwise() {
    let mut s = loop_scenario();
    s.views =
        "positions = { vs = [0, 100], r = [400, 100], vm = [0, 400], pid = [400, 400] }\n".into();
    let l = Schematic::of(&s);
    let at = |id: u32| l.box_of(id).unwrap().min;
    assert_eq!((at(1).x, at(1).y), (0.0, 100.0));
    assert_eq!((at(2).x, at(2).y), (400.0, 100.0));
    assert_eq!((at(3).x, at(3).y), (0.0, 400.0));
    assert_eq!((at(9).x, at(9).y), (400.0, 400.0));
    assert_eq!(l.box_of(1).unwrap().row, 0);
    assert_eq!(
        l.box_of(3).unwrap().row,
        1,
        "the rows are the distinct heights"
    );
    // The buses of the first row are above its boxes.
    let bus = l.routes.iter().find(|r| r.connection == 100).unwrap();
    assert!(
        bus.segments
            .iter()
            .any(|g| g[1] == g[3] && g[1] < 100.0 + 0.1)
    );
    // One actor left out: the automatic layout, as if there were no views.
    s.views = "positions = { vs = [0, 100], r = [400, 100], vm = [0, 400] }\n".into();
    assert_eq!(
        Schematic::of(&s).digest(),
        Schematic::of(&loop_scenario()).digest()
    );
}

#[test]
fn a_box_is_as_wide_as_the_labels_on_its_edges_and_no_two_ports_share_a_place() {
    let mut s = loop_scenario();
    s.actors[0].ports = vec![
        port(0, "measurement", "circuit/signal-in"),
        port(1, "setpoint", "circuit/signal-in"),
        port(2, "output", "circuit/signal-out"),
        port(3, "eth", "network/interface"),
    ];
    s.connections.clear();
    let l = Schematic::of(&s);
    let b = l.box_of(9).unwrap();
    assert!(
        b.w > BOX_W,
        "four labels on the bottom edge need more than the plain box: {}",
        b.w
    );
    let xs: Vec<(f32, usize)> = b
        .anchors
        .iter()
        .map(|a| (a.at.x, a.name.chars().count()))
        .collect();
    for pair in xs.windows(2) {
        let need = (pair[0].1 + pair[1].1) as f32 / 2.0 * PORT_CHAR;
        assert!(
            pair[1].0 - pair[0].0 >= need,
            "{pair:?} apart by {}",
            pair[1].0 - pair[0].0
        );
    }
    assert!(xs.iter().all(|(x, _)| *x > b.min.x && *x < b.max().x));
    // The width is the same for the same actor wherever it is: a plain box stays plain.
    assert_eq!(l.box_of(2).unwrap().w, BOX_W);
}

#[test]
fn a_long_name_or_kind_widens_the_box_it_is_written_in() {
    let mut s = loop_scenario();
    s.connections.clear();
    s.actors[3].name = "a_resistor_with_a_rather_long_name_indeed".into();
    let l = Schematic::of(&s);
    let b = l.box_of(1).unwrap();
    assert!(
        b.w >= 40.0 * NAME_CHAR,
        "forty characters of a name need their room: {}",
        b.w
    );
    // The kind too: a built-in of a long name.
    let mut s = loop_scenario();
    s.connections.clear();
    s.actors[2].builtin = Some("circuit/a-kind-with-a-very-long-name-indeed-yes".into());
    let l = Schematic::of(&s);
    assert!(l.box_of(2).unwrap().w >= 45.0 * KIND_CHAR);
}
