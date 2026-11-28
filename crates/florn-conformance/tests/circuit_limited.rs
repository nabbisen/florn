//! `limited by: solver` (RFC 014 rule 10; NFR-004; checklist B-53): the Host measures the time its
//! domains spend handling `advance` events with the platform's monotonic clock, and names `solver`
//! when that time is the largest share of a paced slice that overran its share of the second.
use florn_admission::Admission;
use florn_conformance::circuit_scenarios::motor_loop;
use florn_conformance::host;
use florn_control::{Command, Message, Pacing, SeedChoice, Unit, Value};
use florn_host::Controller;
use florn_platform::{Capacity, FixedPlatform, Platform};

type C = Controller<florn_engine_wasmtime::WasmtimeEngine>;

/// A platform whose monotonic clock moves 20 ms on every second reading (`parity` says which). The
/// Host reads it once before a slice, twice around each `advance` event and once after: with the
/// right parity the clock moves only inside the events, and the whole slice is the solver's.
struct Pairs {
    inner: FixedPlatform,
    reads: u64,
    clock: u64,
    parity: u64,
    step: u64,
}

impl Platform for Pairs {
    fn capacity(&mut self) -> Capacity {
        self.inner.capacity()
    }
    fn new_seed(&mut self) -> u64 {
        self.inner.new_seed()
    }
    fn wall_clock_ms(&mut self) -> u64 {
        self.inner.wall_clock_ms()
    }
    fn monotonic_us(&mut self) -> u64 {
        self.reads += 1;
        if self.reads % 2 == self.parity {
            self.clock += self.step;
        }
        self.clock
    }
}

fn said(step: u64, parity: u64) -> Vec<Value> {
    let platform = Pairs {
        inner: FixedPlatform::default(),
        reads: 0,
        clock: 0,
        parity,
        step,
    };
    let mut c: C = Controller::new(
        host::engine(),
        Admission::default(),
        Box::new(platform),
        host::domains(),
        host::options(),
    );
    let s = motor_loop();
    let send = |c: &mut C, cmd: Command| {
        for m in c.handle(florn_control::Envelope::new(Message::Command(cmd))) {
            if let Message::Notification(n) = &m {
                assert!(n.severity != florn_control::Severity::Error, "{n:?}");
            }
        }
    };
    send(
        &mut c,
        Command::LoadScenario {
            bytes: s.text(&s.hashes()).into_bytes(),
        },
    );
    for bytes in s.modules().into_values() {
        send(&mut c, Command::LoadModule { bytes });
    }
    send(
        &mut c,
        Command::NewRun {
            seed: SeedChoice::Given(1),
            residency: florn_control::Residency::Resident,
        },
    );
    send(
        &mut c,
        Command::SetPacing {
            pacing: Pacing::TicksPerSecond(2_000_000),
        },
    );
    send(
        &mut c,
        Command::Advance {
            unit: Unit::ToTick(20_000_000),
        },
    );
    let mut out = Vec::new();
    for _ in 0..40 {
        for m in c.pump(2_000_000) {
            if let Message::Notification(n) = m
                && n.code == "host.limited-by"
            {
                n.check().unwrap();
                out.push(n.params[0].1.clone());
            }
        }
        if c.state() != florn_control::RunState::Running {
            break;
        }
    }
    out
}

#[test]
fn a_slow_slice_of_the_circuit_names_the_solver_when_the_time_is_in_its_advance_events() {
    // The clock's moves are inside the events in one slice and outside them in the next (naming
    // adds a reading): the slices whose time is the events' are the solver's, the others, the same
    // elapsed time with none of it in the events, are not: the figure is the events', not the slice's.
    let solver = Value::Enum("solver".into());
    let actors = Value::Enum("actors".into());
    for parity in 0..2 {
        let names = said(20_000, parity);
        assert!(names.len() >= 4, "{names:?}");
        assert!(names.contains(&solver), "{names:?}");
        assert!(names.contains(&actors), "{names:?}");
        assert!(
            names.iter().all(|v| *v == solver || *v == actors),
            "{names:?}"
        );
    }
}

#[test]
fn a_fast_host_says_nothing() {
    // A clock that does not move: no slice overran.
    assert!(said(0, 0).is_empty() && said(0, 1).is_empty());
}

#[test]
fn the_events_of_a_domains_advance_class_are_timed_and_no_other() {
    use florn_conformance::circuit_scenarios::motor_loop;
    use florn_kernel::Advance;
    let mut run = host::try_start(&motor_loop(), host::options()).expect("starts");
    // A clock that moves 7 us every time it is read: each timed event costs exactly 7.
    let mut clock = 0u64;
    let (handled, us) = run.advance_timed(Advance::ToTick(10_000_000), &mut || {
        clock += 7;
        clock
    });
    assert!(handled > 20);
    assert_eq!(us % 7, 0);
    let advances = us / 7;
    // The sensor samples every millisecond, each on demand: ten advance events in 10 ms, give or
    // take the ones the controller's samples ask for at the same instants.
    assert!((10..=22).contains(&advances), "{advances} advance events");
    // A run with no domain that has an advance class reads the clock never.
    let net = florn_conformance::shipped::dv_triangle(100);
    let mut run = host::try_start(&net, host::options()).expect("starts");
    let mut reads = 0u64;
    let (_, us) = run.advance_timed(Advance::ToTick(500), &mut || {
        reads += 1;
        reads
    });
    assert_eq!((us, reads), (0, 0));
}
