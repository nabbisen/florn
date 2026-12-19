//! A bundled lab runs at the seed its manifest declares (RFC 017 rule 10, "at the shipped seed";
//! checklist B-73): the story's numbers and the time the guide names for a halt are those of the
//! lab's run, which a platform-chosen seed would not give. The view model names the seed when the
//! scenario open is the lab, and none for any other scenario, a person's own included.
use florn_admission::Admission;
use florn_conformance::host;
use florn_conformance::shipped;
use florn_control::Envelope;
use florn_host::Controller;
use florn_platform::FixedPlatform;
use florn_ui_model::ViewModel;

type C = Controller<florn_engine_wasmtime::WasmtimeEngine>;

fn open(name: &str) -> (C, ViewModel) {
    let mut c: C = Controller::new(
        host::engine(),
        Admission::default(),
        Box::new(FixedPlatform::default()),
        host::domains(),
        host::options(),
    );
    let mut vm = ViewModel::new();
    let pump = |c: &mut C, vm: &mut ViewModel| loop {
        let out = vm.take_outbox();
        if out.is_empty() {
            break;
        }
        for m in out {
            for reply in c.handle(Envelope::new(m)) {
                vm.apply(&reply);
            }
        }
    };
    vm.connect();
    pump(&mut c, &mut vm);
    let s = shipped::all()
        .into_iter()
        .find(|s| s.scenario.name == name)
        .unwrap_or_else(|| panic!("shipped scenario {name}"))
        .scenario;
    vm.open_scenario(s.text(&s.hashes()).into_bytes());
    pump(&mut c, &mut vm);
    for bytes in s.modules().into_values() {
        vm.load_module(bytes);
    }
    pump(&mut c, &mut vm);
    let seed = vm.lab_seed(Some(name));
    vm.new_run(seed);
    pump(&mut c, &mut vm);
    (c, vm)
}

#[test]
fn a_lab_runs_at_its_declared_seed() {
    let (_c, vm) = open("market-lab");
    assert_eq!(vm.lab_seed(Some("market-lab")), Some(1));
    assert_eq!(vm.run.seed, Some(1), "the run shows the seed it ran at");
}

#[test]
fn another_scenario_than_the_lab_named_gets_the_platforms_choice() {
    let (_c, vm) = open("market-lab");
    assert_eq!(vm.lab_seed(None), None, "no lab opened");
    assert_eq!(
        vm.lab_seed(Some("motor-lab")),
        None,
        "a lab opened earlier is not this scenario"
    );
    let fresh = ViewModel::new();
    assert_eq!(fresh.lab_seed(Some("market-lab")), None, "no scenario open");
}
