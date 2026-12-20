//! The application runs every scenario at the seed it declares (`[seed] root`, which every
//! scenario has; RFC 004 section 3.3; checklist B-73), as `florn run` does without `--seed`: one
//! file is one run in every session and in both Hosts, whatever was opened before it. The page
//! used to draw a seed for each run, so a lab's story and the time the guide names for a halt were
//! not the run's. The view model names the open scenario's seed, which `Run`, `Step` and "Go to…"
//! use for the new run (`new_run_of_scenario`).
use florn_admission::Admission;
use florn_conformance::host;
use florn_conformance::shipped;
use florn_control::{Envelope, RunState, Unit};
use florn_host::Controller;
use florn_platform::FixedPlatform;
use florn_ui_model::ViewModel;

type C = Controller<florn_engine_wasmtime::WasmtimeEngine>;

/// The platform's own choice of a seed in these tests (`FixedPlatform::default`): a run at this
/// seed is a run the page drew.
const DRAWN: u64 = 7;

fn session() -> (C, ViewModel) {
    let mut c: C = Controller::new(
        host::engine(),
        Admission::default(),
        Box::new(FixedPlatform::default()),
        host::domains(),
        host::options(),
    );
    let mut vm = ViewModel::new();
    vm.connect();
    pump(&mut c, &mut vm);
    (c, vm)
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
            let batch = c.take_display();
            if !batch.is_empty() {
                vm.display(&batch);
            }
        }
    }
}

/// The lab's file as the kit writes it, and a copy of it as a person's own file: another name and
/// another declared seed, the same modules.
fn lab_file() -> (String, Vec<Vec<u8>>) {
    let s = shipped::all()
        .into_iter()
        .find(|s| s.scenario.name == "market-lab")
        .expect("shipped scenario market-lab")
        .scenario;
    (
        s.text(&s.hashes()),
        s.modules().into_values().collect::<Vec<_>>(),
    )
}

fn persons_file() -> String {
    let (text, _) = lab_file();
    let own = text
        .replace("name = \"market-lab\"", "name = \"my-market\"")
        .replace("root = 1", "root = 3");
    assert_ne!(own, text, "the copy differs from the lab in name and seed");
    own
}

/// Open a file as the application does: the scenario, then its modules.
fn open(c: &mut C, vm: &mut ViewModel, text: &str, modules: &[Vec<u8>]) {
    vm.open_scenario(text.as_bytes().to_vec());
    pump(c, vm);
    for bytes in modules {
        vm.load_module(bytes.clone());
    }
    pump(c, vm);
}

/// What "Run" does when the state is ready or ended, then the run to its end: the digest.
fn run_to_end(c: &mut C, vm: &mut ViewModel) -> (Option<u64>, String) {
    vm.new_run_of_scenario();
    pump(c, vm);
    let seed = vm.run.seed;
    vm.step(Unit::ToTick(u64::MAX));
    pump(c, vm);
    pump(c, vm);
    assert_eq!(vm.run.state, RunState::Ended, "the run ended");
    (
        seed,
        vm.run.chain.clone().expect("an ended run has its digest"),
    )
}

#[test]
fn a_lab_and_a_persons_scenario_each_run_at_their_declared_seed() {
    let (text, modules) = lab_file();
    let (mut c, mut vm) = session();
    open(&mut c, &mut vm, &text, &modules);
    assert_eq!(vm.scenario_seed(), Some(1), "the lab declares seed 1");
    vm.new_run_of_scenario();
    pump(&mut c, &mut vm);
    assert_eq!(vm.run.seed, Some(1), "the run shows the seed it ran at");

    let (mut c, mut vm) = session();
    open(&mut c, &mut vm, &persons_file(), &modules);
    assert_eq!(
        vm.scenario_seed(),
        Some(3),
        "the person's file declares seed 3"
    );
    vm.new_run_of_scenario();
    pump(&mut c, &mut vm);
    assert_eq!(vm.run.seed, Some(3));
    assert_ne!(vm.run.seed, Some(DRAWN), "not a seed the platform drew");
}

#[test]
fn no_scenario_open_names_no_seed() {
    let (_c, vm) = session();
    assert_eq!(vm.scenario_seed(), None);
}

#[test]
fn a_file_is_one_run_whatever_was_opened_before_it() {
    let (text, modules) = lab_file();
    let own = persons_file();

    // The person's file opened first in a session, the lab never opened.
    let (mut c, mut vm) = session();
    open(&mut c, &mut vm, &own, &modules);
    let (seed, alone) = run_to_end(&mut c, &mut vm);
    assert_eq!(seed, Some(3));

    // The same file after the lab was opened and run in the same session.
    let (mut c, mut vm) = session();
    open(&mut c, &mut vm, &text, &modules);
    let (lab_seed, lab_chain) = run_to_end(&mut c, &mut vm);
    assert_eq!(lab_seed, Some(1));
    open(&mut c, &mut vm, &own, &modules);
    let (seed, after_lab) = run_to_end(&mut c, &mut vm);
    assert_eq!(seed, Some(3));
    assert_eq!(
        alone, after_lab,
        "the file's run does not depend on the session's history"
    );
    assert_ne!(alone, lab_chain, "another seed is another run");

    // Two runs of one file, the second a Run again after the first ended.
    let (_, again) = run_to_end(&mut c, &mut vm);
    assert_eq!(after_lab, again, "two runs of one file have one digest");
}

/// "Reset" before any run: the Host names no seed while a scenario is only ready, and the run it
/// starts is at the one the file declares, not at one the platform draws.
#[test]
fn reset_before_any_run_starts_at_the_declared_seed() {
    let (text, modules) = lab_file();
    for (file, declared) in [(text, 1), (persons_file(), 3)] {
        let (mut c, mut vm) = session();
        open(&mut c, &mut vm, &file, &modules);
        assert_eq!(vm.run.state, RunState::Ready, "no run has started");
        assert_eq!(
            vm.run.seed, None,
            "the Host names no seed of a run that has not started"
        );
        vm.reset();
        pump(&mut c, &mut vm);
        assert_eq!(vm.run.seed, Some(declared));
        assert_ne!(vm.run.seed, Some(DRAWN));
    }
}

/// "Reset" after a run keeps that run's seed: the same inputs.
#[test]
fn reset_after_a_run_keeps_its_seed() {
    let (_, modules) = lab_file();
    let (mut c, mut vm) = session();
    open(&mut c, &mut vm, &persons_file(), &modules);
    let (seed, chain) = run_to_end(&mut c, &mut vm);
    vm.reset();
    pump(&mut c, &mut vm);
    assert_eq!(vm.run.seed, seed);
    vm.step(Unit::ToTick(u64::MAX));
    pump(&mut c, &mut vm);
    pump(&mut c, &mut vm);
    assert_eq!(vm.run.chain, Some(chain), "the reset run is the run again");
}
