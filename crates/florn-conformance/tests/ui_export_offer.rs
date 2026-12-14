//! A run record the Host refuses as too large for the page is not a dead end (PR-72): the view
//! model keeps what the refusal said and offers the record without its trace and payloads, which
//! is then previewed as any export is; a record that fits is not refused, and nothing is offered.
use florn_admission::Admission;
use florn_conformance::host;
use florn_conformance::shipped;
use florn_control::display::Record;
use florn_control::{Envelope, ExportKind, Unit};
use florn_host::Controller;
use florn_platform::FixedPlatform;
use florn_ui_model::ViewModel;

type C = Controller<florn_engine_wasmtime::WasmtimeEngine>;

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

fn ended(limit: u64) -> (C, ViewModel) {
    let s = shipped::all()
        .into_iter()
        .find(|s| s.scenario.name == "market-latency")
        .expect("a shipped scenario")
        .scenario;
    let mut c = Controller::new(
        host::engine(),
        Admission::default(),
        Box::new(FixedPlatform::default()),
        host::domains(),
        florn_host::Options {
            export_limit: limit,
            ..host::options()
        },
    );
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
    vm.step(Unit::ToTick(s.end));
    pump(&mut c, &mut vm);
    pump(&mut c, &mut vm);
    (c, vm)
}

const WHOLE: ExportKind = ExportKind::RunRecord {
    trace: true,
    payloads: true,
};

#[test]
fn a_refused_record_offers_the_one_without_its_trace_and_it_is_previewed() {
    // 200 KiB: more than the lean record, less than the whole (the lab's record is megabytes).
    let (mut c, mut vm) = ended(200 * 1024);
    vm.preview_export(WHOLE);
    pump(&mut c, &mut vm);
    assert!(vm.preview.is_none(), "nothing was assembled to preview");
    let offer = vm.export_offer.expect("the refusal is kept as an offer");
    assert_eq!(offer.maximum, 200 * 1024);
    assert!(offer.size > offer.maximum && offer.without_trace <= offer.maximum);
    assert!(
        vm.notices
            .iter()
            .any(|n| n.notification.code == "export.too-large"),
        "and the refusal is a notice with its numbers"
    );
    vm.export_without_trace();
    pump(&mut c, &mut vm);
    let p = vm.preview.as_ref().expect("the lean record is previewed");
    assert!(p.bytes <= offer.maximum && !p.payloads);
    assert!(vm.export_offer.is_none(), "the offer is taken");
    vm.dismiss_preview();
    // Without a refusal there is nothing to offer, and asking for it does nothing.
    vm.export_without_trace();
    assert!(vm.take_outbox().is_empty());
}

#[test]
fn a_refusal_that_the_lean_record_would_not_meet_offers_nothing() {
    // 1 KiB: not even the run's own file fits.
    let (mut c, mut vm) = ended(1024);
    vm.preview_export(WHOLE);
    pump(&mut c, &mut vm);
    assert!(vm.preview.is_none() && vm.export_offer.is_none());
    assert!(
        vm.notices
            .iter()
            .any(|n| n.notification.code == "export.too-large")
    );
}

#[test]
fn a_record_that_fits_is_previewed_and_nothing_is_refused() {
    let (mut c, mut vm) = ended(u64::MAX);
    vm.preview_export(WHOLE);
    pump(&mut c, &mut vm);
    assert!(vm.preview.is_some() && vm.export_offer.is_none());
    assert!(
        !vm.notices
            .iter()
            .any(|n| n.notification.code == "export.too-large")
    );
}
