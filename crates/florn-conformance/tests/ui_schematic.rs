//! The schematic of the circuit scenarios over the real Host (RFC 014 rule 6; checklist B-53): every
//! circuit scenario has a layout of one box for each actor and one route for each connection, no
//! two boxes overlap, the layout is the same every time and is named by a digest that the browser
//! journey checks against the same literal; `cps-loop` shows the wire into the controller into the
//! plant in one scene.
use florn_admission::Admission;
use florn_conformance::circuit_scenarios::motor_loop;
use florn_conformance::goldens::CIRCUIT;
use florn_conformance::host;
use florn_conformance::scenario::Scenario;
use florn_control::Envelope;
use florn_control::display::Record;
use florn_host::Controller;
use florn_platform::FixedPlatform;
use florn_ui_model::ViewModel;
use florn_ui_scene::schematic::{BOX_H, BOX_W, Edge, RouteKind, Schematic};

type C = Controller<florn_engine_wasmtime::WasmtimeEngine>;

/// The digest of `motor-loop`'s layout: the browser journey asserts the same literal, so that a
/// layout computed in the browser and one computed here are the same or one of them fails.
pub const MOTOR_LOOP_DIGEST: u64 = 0x01f9_5e43_4b30_4179;

fn opened(s: &Scenario) -> ViewModel {
    let mut c: C = Controller::new(
        host::engine(),
        Admission::default(),
        Box::new(FixedPlatform::default()),
        host::domains(),
        host::options(),
    );
    let mut vm = ViewModel::new();
    let pump = |c: &mut C, vm: &mut ViewModel| {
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
    };
    vm.connect();
    pump(&mut c, &mut vm);
    vm.open_scenario(s.text(&s.hashes()).into_bytes());
    pump(&mut c, &mut vm);
    for bytes in s.modules().into_values() {
        vm.load_module(bytes);
    }
    pump(&mut c, &mut vm);
    vm
}

fn scenario(name: &str) -> Scenario {
    florn_conformance::shipped::all()
        .into_iter()
        .map(|s| s.scenario)
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("{name}"))
}

#[test]
fn every_circuit_scenario_has_a_box_for_each_actor_a_route_for_each_connection_and_no_overlap() {
    for name in CIRCUIT {
        let vm = opened(&scenario(name));
        let s = vm.scenario.as_ref().expect("loaded");
        let l = Schematic::of(s);
        assert_eq!(l.boxes.len(), s.actors.len(), "{name}");
        assert_eq!(l.routes.len(), s.connections.len(), "{name}");
        for b in &l.boxes {
            for o in l.boxes.iter().filter(|o| o.actor != b.actor) {
                let apart = b.max().x <= o.min.x
                    || o.max().x <= b.min.x
                    || b.max().y <= o.min.y
                    || o.max().y <= b.min.y;
                assert!(apart, "{name}: {} and {} overlap", b.name, o.name);
            }
        }
        // Every port of a connection is an anchor of a box.
        for c in &s.connections {
            for (a, p) in &c.ports {
                let b = l
                    .box_of(*a)
                    .unwrap_or_else(|| panic!("{name}: a box for {a}"));
                assert!(b.anchors.iter().any(|x| x.port == *p), "{name}: {a}.{p}");
            }
        }
        assert_eq!(
            l.digest(),
            Schematic::of(s).digest(),
            "{name}: the same every time"
        );
        assert!(
            l.max.x - l.min.x >= BOX_W && l.max.y - l.min.y >= BOX_H,
            "{name}"
        );
    }
}

#[test]
fn the_layout_of_motor_loop_is_the_one_the_browser_computes() {
    let vm = opened(&motor_loop());
    let l = Schematic::of(vm.scenario.as_ref().expect("loaded"));
    // The sources are left of the plant, the sensors right of it, the controller last.
    let x = |name: &str| {
        l.boxes
            .iter()
            .find(|b| b.name == name)
            .unwrap_or_else(|| panic!("{name}"))
            .min
            .x
    };
    assert!(
        x("vs") < x("m1") && x("sp") < x("m1") || x("vs") < x("pid"),
        "{:?}",
        l.boxes
            .iter()
            .map(|b| (&b.name, b.min.x))
            .collect::<Vec<_>>()
    );
    assert!(x("m1") < x("pid"));
    assert_eq!(l.digest(), MOTOR_LOOP_DIGEST, "{:#x}", l.digest());
}

#[test]
fn cps_loop_shows_the_wire_into_the_controller_into_the_plant_in_one_scene() {
    // `cps-link` is `cps-loop` with a peer on a link: the wire from the network, into the
    // controller, into the plant.
    let vm = opened(&scenario("cps-link"));
    let s = vm.scenario.as_ref().expect("loaded");
    let l = Schematic::of(s);
    // The controller's network port is an anchor on its bottom edge and the network's connection
    // between it and the peer is a plain line.
    let ctl = l
        .boxes
        .iter()
        .find(|b| b.anchors.iter().any(|a| a.ty.starts_with("network/")))
        .expect("the composed controller");
    let net = ctl
        .anchors
        .iter()
        .find(|a| a.ty.starts_with("network/"))
        .unwrap();
    assert_eq!(net.edge, Edge::Bottom);
    assert!(
        l.routes.iter().any(|r| r.kind == RouteKind::Link),
        "a wire from the network"
    );
    // And its signals: the measurement in, the output out, as arrows.
    assert!(
        l.routes
            .iter()
            .filter(|r| r.kind == RouteKind::Signal)
            .count()
            >= 2
    );
    assert!(
        l.routes
            .iter()
            .any(|r| matches!(r.kind, RouteKind::Net { ground: true }))
    );
}

mod common;

#[test]
fn the_schematics_of_the_motor_loop_and_the_cps_link_are_drawn() {
    // The pictures of the review request are written when `FLORN_PICTURES` names a folder.
    for (name, title) in [
        (
            "motor-loop",
            "motor-loop: the plant, the sensors and the controller",
        ),
        (
            "cps-link",
            "cps-link: a peer on a network link, the controller, the plant",
        ),
    ] {
        let mut vm = opened(&scenario(name));
        let l = Schematic::of(vm.scenario.as_ref().expect("loaded"));
        vm.topology.viewport.size = florn_ui_model::Point {
            x: 1000.0,
            y: 460.0,
        };
        florn_ui_scene::schematic::fit(&mut vm, &l);
        let s = florn_ui_scene::schematic::build(&vm, &l);
        assert_eq!(s.description.nodes, l.boxes.len());
        assert!(s.objects() < 400, "{} objects", s.objects());
        if let Ok(dir) = std::env::var("FLORN_PICTURES") {
            let dir = std::path::Path::new(&dir);
            std::fs::create_dir_all(dir).expect("the folder");
            std::fs::write(
                dir.join(format!("schematic-{name}.svg")),
                common::picture::svg(&s, 1000.0, 460.0, title),
            )
            .expect("the picture");
        }
    }
}

#[test]
fn no_two_labels_of_a_circuit_scenarios_schematic_overlap() {
    // PR-53's review: "measurement" and "setpoint" ran together on `pid`, "measurement" and "eth"
    // on the controller of `cps-link`. At the zoom where port names are written and larger.
    for name in CIRCUIT {
        let mut vm = opened(&scenario(name));
        let l = Schematic::of(vm.scenario.as_ref().expect("loaded"));
        for zoom in [0.7f32, 1.0, 1.6] {
            vm.topology.viewport.size = florn_ui_model::Point {
                x: 4000.0,
                y: 2400.0,
            };
            vm.topology.viewport.zoom = zoom;
            vm.topology.viewport.center = florn_ui_model::Point {
                x: (l.min.x + l.max.x) / 2.0,
                y: (l.min.y + l.max.y) / 2.0,
            };
            let s = florn_ui_scene::schematic::build(&vm, &l);
            let overlaps = common::overlapping_labels(&s);
            assert!(overlaps.is_empty(), "{name} at {zoom}: {overlaps:?}");
        }
    }
}
