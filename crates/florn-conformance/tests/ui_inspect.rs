//! The inspectors of the circuit over the real Host (RFC 014 rule 9; checklist B-53): a built-in
//! shows its pin voltages and current from the last accepted step, equal to the sensor's last
//! sample read at that sample's tick; the world shows the solver's state, and after `hostile-diverge`
//! the non-convergence with the device named; opening an inspector changes no digest.
use florn_admission::Admission;
use florn_conformance::circuit_scenarios::motor_loop;
use florn_conformance::host;
use florn_conformance::scenario::Scenario;
use florn_control::display::Record;
use florn_control::message::InspectValue;
use florn_control::{Envelope, RunState, Unit};
use florn_host::Controller;
use florn_platform::FixedPlatform;
use florn_ui_model::{Selection, ViewModel};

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

fn opened(s: &Scenario) -> (C, ViewModel) {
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
    (c, vm)
}

fn to_end(c: &mut C, vm: &mut ViewModel, slice: u64) {
    while vm.run.state != RunState::Ended {
        vm.step(Unit::ToTick(vm.run.now.map_or(0, |a| a.tick) + slice));
        pump(c, vm);
    }
}

fn real(i: &florn_control::message::Inspection, name: &str) -> Option<f64> {
    i.fields.iter().find_map(|f| match &f.value {
        InspectValue::Real { value, .. } if f.name == name => Some(*value),
        _ => None,
    })
}

#[test]
fn a_built_ins_pin_voltages_and_speed_are_the_sensors_last_sample_read_at_its_tick() {
    let (mut c, mut vm) = opened(&motor_loop());
    vm.select(Selection::Actor(2));
    pump(&mut c, &mut vm);
    // Past the sample at 499 ms and before the next: the last accepted state is the sample's.
    vm.step(Unit::ToTick(499_500_000));
    pump(&mut c, &mut vm);
    let last = vm
        .series
        .get(2, 0)
        .and_then(|s| s.latest())
        .expect("the speed's last sample");
    assert_eq!(last.tick, 499_000_000);
    let i = vm
        .inspections
        .get(&2)
        .expect("the motor's inspection")
        .clone();
    assert_eq!(i.kind, "builtin");
    assert_eq!(real(&i, "speed").map(|v| v as f32), Some(last.value));
    assert!(
        real(&i, "va+").is_some() && real(&i, "va-").is_some() && real(&i, "current").is_some()
    );
    // The source's pin voltage is the motor's: they share the bus (nets 100 and 101).
    vm.select(Selection::Actor(1));
    pump(&mut c, &mut vm);
    let source = vm.inspections.get(&1).expect("the source's inspection");
    assert_eq!(real(source, "vp"), real(&i, "va+"));
    assert_eq!(real(source, "vn"), real(&i, "va-"));
}

#[test]
fn a_net_and_a_signal_say_their_voltage_and_their_held_value_unit_and_producer() {
    let (mut c, mut vm) = opened(&motor_loop());
    vm.step(Unit::ToTick(100_500_000));
    pump(&mut c, &mut vm);
    vm.select(Selection::Connection(100));
    pump(&mut c, &mut vm);
    let net = vm.inspections.get(&100).expect("the bus");
    assert_eq!(net.kind, "connection");
    assert!(real(net, "voltage").is_some_and(|v| v > 0.0), "{net:?}");
    vm.select(Selection::Connection(102));
    pump(&mut c, &mut vm);
    let signal = vm.inspections.get(&102).expect("the speed signal");
    assert!(real(signal, "held").is_some_and(|v| v > 0.0), "{signal:?}");
    let text = |name: &str| {
        signal.fields.iter().find_map(|f| match &f.value {
            InspectValue::Text(t) if f.name == name => Some(t.clone()),
            _ => None,
        })
    };
    assert_eq!(text("unit").as_deref(), Some("rad/s"));
    assert_eq!(text("producer").as_deref(), Some("2.speed"));
}

#[test]
fn the_world_says_the_solvers_state_and_its_step_is_in_the_status() {
    let (mut c, mut vm) = opened(&motor_loop());
    vm.step(Unit::ToTick(50_500_000));
    pump(&mut c, &mut vm);
    let world = vm.circuit_world().expect("the circuit's world");
    let i = vm.inspections.get(&world).expect("the world's inspection");
    assert_eq!(i.kind, "world");
    for name in ["steps", "iterations", "rejected", "proposal"] {
        assert!(real(i, name).is_some(), "{name}: {i:?}");
    }
    let step = vm.solver_step_seconds().expect("a step");
    assert!(step > 0.0 && step <= 1e-3, "{step} s");
    assert!(vm.non_convergence.is_none());
}

#[test]
fn after_hostile_diverge_the_state_names_the_device_and_the_run_says_why_it_ended() {
    let s = florn_conformance::shipped::all()
        .into_iter()
        .map(|s| s.scenario)
        .find(|s| s.name == "hostile-diverge")
        .expect("hostile-diverge");
    let (mut c, mut vm) = opened(&s);
    to_end(&mut c, &mut vm, 1_000_000);
    assert_eq!(vm.run.ended.as_deref(), Some("non-convergence"));
    let n = vm
        .non_convergence
        .clone()
        .expect("the non-convergence state");
    assert!(!n.actor.is_empty() && n.iterations > 0, "{n:?}");
    // The device it names is an actor of the scenario.
    assert!(
        vm.scenario
            .as_ref()
            .is_some_and(|s| s.actors.iter().any(|a| a.name == n.actor)),
        "{n:?}"
    );
    // The world still answers, as of the last accepted step.
    let world = vm.circuit_world().expect("world");
    assert!(vm.inspections.contains_key(&world));
}

#[test]
fn opening_an_inspector_changes_no_digest() {
    // RFC 001 rule 39: asking what the domains say never advances the plant nor reorders anything.
    let plain = {
        let (mut c, mut vm) = opened(&motor_loop());
        to_end(&mut c, &mut vm, 50_000_000);
        vm.run.chain.clone().expect("a digest")
    };
    let inspected = {
        let (mut c, mut vm) = opened(&motor_loop());
        for sel in [
            Selection::Actor(2),
            Selection::Connection(100),
            Selection::Connection(102),
            Selection::World,
            Selection::Actor(5),
        ] {
            vm.select(sel);
            pump(&mut c, &mut vm);
            vm.step(Unit::ToTick(vm.run.now.map_or(0, |a| a.tick) + 3_000_000));
            pump(&mut c, &mut vm);
        }
        vm.select(Selection::Actor(2));
        to_end(&mut c, &mut vm, 1_000_000);
        vm.run.chain.clone().expect("a digest")
    };
    assert_eq!(plain, inspected);
}
