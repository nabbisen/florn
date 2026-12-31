//! An export never leaves out silently what it was asked for (RFC 009, amended 2026-12-31;
//! PR-77f). Where a run record's trace cannot be read whole (inside an instant; a branch or a
//! resumed run, whose first records are not this run's), the preview says so and why, nothing
//! with less than was asked for is written on a confirmation, and the record without its trace
//! is what is then offered. Over a Host that keeps only the records since its last checkpoint,
//! as the browser's does.
use florn_admission::Admission;
use florn_conformance::host;
use florn_conformance::scenario::Scenario;
use florn_conformance::shipped;
use florn_control::display::Record;
use florn_control::message::TraceLeftOut;
use florn_control::{Envelope, ExportKind, Message, Unit};
use florn_host::{Controller, record};
use florn_platform::FixedPlatform;
use florn_ui_model::ViewModel;

type C = Controller<florn_engine_wasmtime::WasmtimeEngine>;

const WHOLE: ExportKind = ExportKind::RunRecord {
    trace: true,
    payloads: false,
};

const LEAN: ExportKind = ExportKind::RunRecord {
    trace: false,
    payloads: false,
};

/// A page over such a Host.
struct Page {
    c: C,
    vm: ViewModel,
}

impl Page {
    fn open(s: &Scenario, checkpoint_interval: u64) -> Self {
        let c = Controller::new(
            host::engine(),
            Admission::default(),
            Box::new(FixedPlatform::default()),
            host::domains(),
            florn_host::Options {
                checkpoint_interval,
                checkpoint_memory: u64::MAX,
                records_since_checkpoint: true,
                ..host::options()
            },
        );
        let mut p = Self {
            c,
            vm: ViewModel::new(),
        };
        p.vm.connect();
        p.pump();
        p.vm.open_scenario(s.text(&s.hashes()).into_bytes());
        p.pump();
        for bytes in s.modules().into_values() {
            p.vm.load_module(bytes);
        }
        p.pump();
        p
    }

    /// Opened and run to `tick`.
    fn run(s: &Scenario, checkpoint_interval: u64, tick: u64) -> Self {
        let mut p = Self::open(s, checkpoint_interval);
        p.vm.new_run(Some(1));
        p.pump();
        p.vm.step(Unit::ToTick(tick));
        p.pump();
        p
    }

    fn pump(&mut self) {
        loop {
            let out = self.vm.take_outbox();
            if out.is_empty() {
                return;
            }
            for m in out {
                self.send(m);
            }
        }
    }

    fn send(&mut self, m: Message) {
        for reply in self.c.handle(Envelope::new(m)) {
            self.vm.apply(&reply);
        }
        let batch: Vec<Record> = self.c.take_display();
        if !batch.is_empty() {
            self.vm.display(&batch);
        }
    }

    /// One event at a time until the Host stands within an instant (`true`) or at its end.
    fn step_to(&mut self, within_an_instant: bool) {
        for _ in 0..1_000 {
            let at_boundary = self.c.run().unwrap().kernel().at_boundary();
            if at_boundary != within_an_instant {
                return;
            }
            self.vm.step(Unit::OneEvent);
            self.pump();
        }
        panic!("no such place");
    }

    /// The preview a person is shown: why the trace is left out, and the record that confirming
    /// it writes, read back.
    fn export(&mut self) -> (Option<TraceLeftOut>, record::Read_) {
        self.vm.preview_export(WHOLE);
        self.pump();
        let preview = self.vm.preview.clone().expect("a preview");
        self.vm.confirm_pending_export();
        self.pump();
        let file = self.vm.take_exported().expect("the file").bytes;
        assert_eq!(file.len() as u64, preview.bytes, "what the preview said");
        (preview.trace_left_out, record::read(&file).unwrap())
    }

    fn records(&self) -> u64 {
        self.c.run().unwrap().kernel().trace.records()
    }

    /// The last kept checkpoint's file.
    fn checkpoint(&mut self) -> Vec<u8> {
        self.vm.take_checkpoint();
        self.pump();
        let index = self.vm.checkpoints.len() as u32 - 1;
        self.vm.confirm_export(ExportKind::Checkpoint { index });
        self.pump();
        self.vm.take_exported().expect("the checkpoint").bytes
    }
}

/// A confirmation of the record with its trace, where the trace cannot be in it: nothing is
/// written, the preview says why, and what confirming now asks for is the record without it.
fn nothing_written(p: &mut Page, why: TraceLeftOut) {
    p.vm.confirm_export(WHOLE);
    p.pump();
    assert_eq!(p.vm.exported, None, "written without what was asked for");
    let preview = p.vm.preview.as_ref().expect("the preview in its place");
    assert_eq!(preview.trace_left_out, Some(why));
    assert_eq!(p.vm.pending_export, Some(LEAN));
    p.vm.dismiss_preview();
}

#[test]
fn inside_an_instant_the_preview_says_so_and_the_completed_instant_has_the_trace() {
    let s = shipped::ospf_lab();
    let mut p = Page::run(&s, 100, 2_000);
    let (why, read) = p.export();
    assert_eq!(why, None);
    assert_eq!(read.trace.map(|t| t.len() as u64), Some(p.records()));

    p.step_to(true);
    nothing_written(&mut p, TraceLeftOut::InsideInstant);
    let (why, read) = p.export();
    assert_eq!(why, Some(TraceLeftOut::InsideInstant));
    assert_eq!(read.trace, None);
    assert_eq!(
        read.run.records,
        p.records(),
        "the record is otherwise whole"
    );

    // What the sentence says to do.
    p.vm.step(Unit::OneInstant);
    p.pump();
    let (why, read) = p.export();
    assert_eq!(why, None);
    assert_eq!(read.trace.map(|t| t.len() as u64), Some(p.records()));
}

#[test]
fn a_branch_and_its_parent_say_what_their_records_lack() {
    let s = shipped::ospf_lab();
    let mut p = Page::run(&s, 100, 2_000);
    // A few instants past a checkpoint: the Host holds only these of the parent's records.
    p.vm.take_checkpoint();
    p.pump();
    for _ in 0..6 {
        p.vm.step(Unit::OneInstant);
        p.pump();
    }
    p.step_to(false);
    let held = p.c.run().unwrap().records().unwrap().len() as u64;
    assert!(0 < held && held < p.records(), "a part is held: {held}");
    p.vm.branch();
    p.pump();
    assert!(p.vm.run.parent.is_some(), "branched");

    // Kept for the person unasked, and never a part of the trace passed off as the whole.
    assert_eq!(p.vm.parent_left_out, Some(TraceLeftOut::NotHeld));
    assert_eq!(p.vm.preview, None, "nothing to confirm");
    let parent = p.vm.take_exported().expect("the parent's record");
    assert!(parent.keep_only);
    assert_eq!(record::read(&parent.bytes).unwrap().trace, None);

    nothing_written(&mut p, TraceLeftOut::NotHeld);
    let (why, read) = p.export();
    assert_eq!(why, Some(TraceLeftOut::NotHeld));
    assert_eq!(read.trace, None);
}

#[test]
fn a_parent_the_host_holds_whole_keeps_its_trace_and_nothing_is_said() {
    let s = shipped::ospf_lab();
    let mut p = Page::run(&s, 1_000_000, 2_000);
    let records = p.records();
    p.vm.branch();
    p.pump();
    assert_eq!(p.vm.parent_left_out, None);
    let parent = p.vm.take_exported().expect("the parent's record");
    let read = record::read(&parent.bytes).unwrap();
    assert_eq!(read.trace.map(|t| t.len() as u64), Some(records));
}

#[test]
fn a_resumed_runs_record_says_that_its_first_records_are_not_held() {
    let s = shipped::ospf_lab();
    let file = Page::run(&s, 100, 2_000).checkpoint();
    let mut p = Page::open(&s, 100);
    p.vm.load_checkpoint(file);
    p.pump();
    p.vm.step(Unit::ToTick(4_000));
    p.pump();
    nothing_written(&mut p, TraceLeftOut::NotHeld);
    let (why, read) = p.export();
    assert_eq!(why, Some(TraceLeftOut::NotHeld));
    assert_eq!(read.trace, None);
}

#[test]
fn an_export_asked_while_the_parents_record_is_on_its_way_takes_neither_for_the_other() {
    let s = shipped::ospf_lab();
    let mut p = Page::run(&s, 100, 2_000);
    p.vm.branch();
    // The branch's answer arrives, and the person asks for a preview before the parent's has.
    for m in p.vm.take_outbox() {
        p.send(m);
    }
    p.vm.preview_export(WHOLE);
    p.pump();
    let parent = p.vm.take_exported().expect("the parent's record");
    assert!(parent.keep_only, "kept, not handed to the person");
    assert!(p.vm.preview.is_some(), "the person's preview stands");
    assert!(p.vm.pending_export.is_some(), "and can be confirmed");
    // The Host held only a part of the parent's records here, and it is said.
    assert_eq!(p.vm.parent_left_out, Some(TraceLeftOut::NotHeld));
    p.vm.confirm_pending_export();
    p.pump();
    let own = p.vm.take_exported().expect("the person's file");
    assert!(!own.keep_only);
    assert_ne!(own.name, parent.name);
}
