//! A checkpoint of a run that has stopped is refused (RFC 009 rule 2; PR-70b): a run that a fault
//! under `stop-run` ended, a Host defect, or a solver that gave up. A checkpoint of one, resumed,
//! ran the stopped run on past its end. A run at its end, or one the person ended, is still
//! checkpointed; nothing of a restore changes.

mod market_kit;

use florn_admission::Admission;
use florn_conformance::scenario::Scenario;
use florn_conformance::test_domain::{self as td, END};
use florn_conformance::{host, shipped};
use florn_control::{
    Answer, Command, Envelope, Message, Notification, Query, RunState, SeedChoice, Unit, Value,
};
use florn_host::{Controller, EndReason, Options, Residency, Run};
use florn_platform::FixedPlatform;
use florn_ui_model::ViewModel;
use market_kit::{market, shipped as ladder_agent};

const CODE: &str = "checkpoint.run-stopped";

type C = Controller<florn_engine_wasmtime::WasmtimeEngine>;

fn shipped_scenario(name: &str) -> Scenario {
    shipped::all()
        .into_iter()
        .map(|s| s.scenario)
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("the shipped scenario {name}"))
}

fn controller(options: Options) -> C {
    Controller::new(
        host::engine(),
        Admission::default(),
        Box::new(FixedPlatform::default()),
        host::domains(),
        options,
    )
}

fn send(c: &mut C, m: Message) -> Vec<Message> {
    c.handle(Envelope::new(m))
}

/// A controller with a run of the shipped scenario, not yet advanced.
fn loaded(name: &str) -> C {
    loaded_from(&shipped_scenario(name))
}

fn loaded_from(s: &Scenario) -> C {
    let mut c = controller(host::options());
    send(
        &mut c,
        Message::Command(Command::LoadScenario {
            bytes: s.text(&s.hashes()).into_bytes(),
        }),
    );
    for bytes in s.modules().into_values() {
        send(&mut c, Message::Command(Command::LoadModule { bytes }));
    }
    send(
        &mut c,
        Message::Command(Command::NewRun {
            seed: SeedChoice::Given(s.seed),
            residency: florn_control::Residency::Resident,
        }),
    );
    c
}

fn advance(c: &mut C, unit: Unit) -> Vec<Message> {
    send(c, Message::Command(Command::Advance { unit }))
}

fn notes(replies: &[Message], code: &str) -> Vec<Notification> {
    replies
        .iter()
        .filter_map(|m| match m {
            Message::Notification(n) if n.code == code => Some(n.clone()),
            _ => None,
        })
        .collect()
}

fn done(replies: &[Message]) -> bool {
    replies
        .iter()
        .any(|m| matches!(m, Message::Answer(Answer::Done)))
}

fn kept(c: &mut C) -> usize {
    send(c, Message::Query(Query::Checkpoints))
        .into_iter()
        .find_map(|m| match m {
            Message::Answer(Answer::Checkpoints(list)) => Some(list.len()),
            _ => None,
        })
        .expect("the checkpoints")
}

fn state(c: &mut C) -> florn_control::message::RunStateInfo {
    send(c, Message::Query(Query::RunState))
        .into_iter()
        .find_map(|m| match m {
            Message::Answer(Answer::RunState(r)) => Some(r),
            _ => None,
        })
        .expect("the run's state")
}

/// The refusal as it must read: one notification of the code, an error that ends the command, whose
/// parameters are the instant the run stopped at and why.
fn assert_refusal(replies: &[Message], stopped_at: u64, reason: &str) {
    let said = notes(replies, CODE);
    assert_eq!(said.len(), 1, "{replies:?}");
    let n = &said[0];
    n.check().unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(
        n.params,
        [
            ("instant".to_string(), Value::Tick(stopped_at)),
            ("reason".to_string(), Value::Enum(reason.to_string())),
        ]
    );
    assert!(!done(replies), "a refused command is not done: {replies:?}");
}

#[test]
fn a_run_a_fault_stopped_gives_no_checkpoint_and_no_branch() {
    let mut run = host::run(&shipped_scenario("agent-fault-stop"));
    assert_eq!(host::ended(&run), EndReason::ActorFault);
    let (kept, chain, id) = (run.kept().len(), run.chain(), run.run_id().to_string());
    let logged = run.log().entries().len();
    assert!(run.checkpoint().is_err(), "a checkpoint of a stopped run");
    assert!(!run.request_checkpoint(), "one asked for");
    assert!(
        run.branch(&mut FixedPlatform::default()).is_err(),
        "a branch starts from a checkpoint there"
    );
    assert_eq!(run.kept().len(), kept);
    assert_eq!(run.chain(), chain);
    assert_eq!(run.run_id(), id, "the run is still the one that stopped");
    assert_eq!(run.ended(), Some(EndReason::ActorFault));
    assert_eq!(
        run.log().entries().len(),
        logged,
        "a refusal is no failure of the Host's in the log"
    );
}

#[test]
fn the_commands_are_refused_with_the_code_the_instant_and_the_reason() {
    let mut c = loaded("agent-fault-stop");
    advance(&mut c, Unit::ToTick(u64::MAX));
    let before = state(&mut c);
    assert_eq!(before.ended.as_deref(), Some("actor-fault"));
    let stopped_at = before.now.expect("an instant").tick;
    let kept_before = kept(&mut c);
    let replies = send(&mut c, Message::Command(Command::Checkpoint));
    assert_refusal(&replies, stopped_at, "actor-fault");
    let replies = send(&mut c, Message::Command(Command::Branch));
    assert_refusal(&replies, stopped_at, "actor-fault");
    assert_eq!(kept(&mut c), kept_before);
    let after = state(&mut c);
    assert_eq!(after.run_id, before.run_id);
    assert_eq!(after.state, RunState::Ended);
}

/// A Host defect: `zero-delay` ends `host-fault` at the limit of RFC 001 rule 13.
#[test]
fn a_run_a_host_fault_ended_is_stopped_too() {
    let mut run = host::run(&shipped_scenario("zero-delay"));
    assert_eq!(host::ended(&run), EndReason::HostFault);
    assert!(run.checkpoint().is_err());
    assert!(!run.request_checkpoint());
}

/// A solver that gave up (RFC 012 finding F-7): the kit's test domain asks for that end.
#[test]
fn a_run_whose_solver_gave_up_is_stopped_too() {
    let text = td::text(
        "gave-up",
        100,
        13,
        &format!(
            "{}{}{}{}\n[[changes]]\nat = \"40ns\"\ntarget = \"w100\"\nkind = \"{END}\"\n[changes.payload]\nreason = \"non-convergence\"\n\n[test]\n",
            td::prober(1, 1),
            td::prober(2, 1),
            td::sink(3),
            td::wire(100, &[(1, 0), (2, 0), (3, 0)], "delay = \"1ns\"")
        ),
    );
    let mut run = td::try_start(&text, host::options()).unwrap_or_else(|e| panic!("{e}"));
    run.run_to_end();
    assert_eq!(host::ended(&run), EndReason::NonConvergence);
    assert!(run.checkpoint().is_err());
    assert!(!run.request_checkpoint());
}

/// Two agents under `stop-run`: at tick 40 the first one's timer is handled (it rests its orders)
/// and then the second one's, at which it traps: the run stops within that instant.
fn stops_within_an_instant() -> Scenario {
    let mut m = market(vec![
        ladder_agent(
            "agent_fault",
            "witness",
            3,
            "start = \"40ns\"\nafter = \"1000ns\"\n",
        ),
        ladder_agent(
            "agent_fault",
            "faulter",
            3,
            "start = \"10ns\"\nafter = \"30ns\"\n",
        ),
    ]);
    m.table = "faulted-policy = \"stop-run\"\n".to_string();
    m.scenario()
}

/// A checkpoint asked for within an instant waits for the next boundary (rule 2). When the run
/// stops before it reaches one, nothing is taken and the refusal is said then; the request does
/// not wait on for a run moved back.
#[test]
fn a_request_still_waiting_when_the_run_stops_is_refused_then() {
    let mut c = loaded_from(&stops_within_an_instant());
    advance(&mut c, Unit::ToTick(39));
    // Event by event until a request is answered and nothing is taken: within an instant.
    let mut asked = false;
    for _ in 0..50 {
        advance(&mut c, Unit::OneEvent);
        assert_eq!(
            state(&mut c).ended,
            None,
            "never within an instant before the stop"
        );
        let before = kept(&mut c);
        let replies = send(&mut c, Message::Command(Command::Checkpoint));
        assert!(done(&replies), "{replies:?}");
        if kept(&mut c) == before {
            asked = true;
            break;
        }
    }
    assert!(asked, "the run was never within an instant");
    assert_eq!(state(&mut c).now.expect("an instant").tick, 40);
    let kept_waiting = kept(&mut c);
    let replies = advance(&mut c, Unit::ToTick(u64::MAX));
    assert_eq!(state(&mut c).ended.as_deref(), Some("actor-fault"));
    let said = notes(&replies, CODE);
    assert_eq!(said.len(), 1, "{replies:?}");
    assert_eq!(said[0].params[0], ("instant".to_string(), Value::Tick(40)));
    assert_eq!(kept(&mut c), kept_waiting, "nothing was taken");
    // Moved back, the run takes none by itself of that request.
    let mut replies = advance(&mut c, Unit::ToTick(20));
    replies.extend(advance(&mut c, Unit::OneInstant));
    assert!(
        notes(&replies, "checkpoint.taken").is_empty(),
        "{replies:?}"
    );
}

/// A run that stopped within an instant (an event of that instant is still waiting) says that it
/// has stopped, not that it is within an instant: no boundary will come.
#[test]
fn a_run_stopped_within_an_instant_says_that_it_has_stopped() {
    let mut s = market(vec![
        ladder_agent(
            "agent_fault",
            "faulter",
            3,
            "start = \"10ns\"\nafter = \"30ns\"\n",
        ),
        ladder_agent(
            "agent_fault",
            "waiting",
            3,
            "start = \"40ns\"\nafter = \"1000ns\"\n",
        ),
    ]);
    s.table = "faulted-policy = \"stop-run\"\n".to_string();
    let s = s.scenario();
    let run = host::run(&s);
    assert_eq!(host::ended(&run), EndReason::ActorFault);
    assert!(!run.kernel().at_boundary(), "stopped within the instant");
    let mut c = loaded_from(&s);
    advance(&mut c, Unit::ToTick(u64::MAX));
    let replies = send(&mut c, Message::Command(Command::Checkpoint));
    assert_refusal(&replies, 40, "actor-fault");
    let replies = send(&mut c, Message::Command(Command::Branch));
    assert_refusal(&replies, 40, "actor-fault");
    assert!(notes(&replies, "control.not-now").is_empty(), "{replies:?}");
}

#[test]
fn a_checkpoint_before_the_stop_resumes_to_the_recorded_end() {
    let s = shipped_scenario("agent-fault-stop");
    let whole = host::run(&s);
    let mut first = host::start(&s);
    let half = whole.kernel().now().tick / 2;
    first.advance(florn_host::Advance::ToTick(half));
    assert_eq!(first.ended(), None);
    let checkpoint = first.checkpoint().expect("a run that goes on");
    let mut resumed = Run::from_checkpoint(
        host::engine(),
        Admission::default(),
        &mut FixedPlatform::default(),
        &host::domains(),
        s.manifest(),
        &s.modules(),
        &checkpoint,
        host::options(),
    )
    .expect("the checkpoint restores");
    assert_eq!(resumed.run_to_end(), EndReason::ActorFault);
    assert_eq!(resumed.chain(), whole.chain());
}

#[test]
fn a_run_at_its_end_is_still_checkpointed_and_resumes_to_the_same_end() {
    let s = shipped_scenario("market-quiet");
    let mut run = host::run(&s);
    assert_eq!(host::ended(&run), EndReason::EndReached);
    let kept = run.kept().len();
    assert!(run.request_checkpoint());
    assert_eq!(run.kept().len(), kept + 1);
    let checkpoint = run.checkpoint().expect("a run at its end");
    let mut resumed = Run::from_checkpoint(
        host::engine(),
        Admission::default(),
        &mut FixedPlatform::default(),
        &host::domains(),
        s.manifest(),
        &s.modules(),
        &checkpoint,
        host::options(),
    )
    .expect("the checkpoint restores");
    assert_eq!(resumed.run_to_end(), EndReason::EndReached);
    assert_eq!(resumed.chain(), run.chain());
}

/// The person's own end stops nothing: the run stands as a paused one does.
#[test]
fn a_run_the_person_ended_is_still_checkpointed() {
    let mut run = host::start(&shipped_scenario("market-quiet"));
    run.advance(florn_host::Advance::ToTick(1_000_000));
    run.end_run();
    assert_eq!(run.ended(), Some(EndReason::User));
    assert!(run.checkpoint().is_ok());
    assert!(run.branch(&mut FixedPlatform::default()).is_ok());
}

#[test]
fn moved_back_from_its_stop_a_run_is_checkpointed_again() {
    let mut c = loaded("agent-fault-stop");
    advance(&mut c, Unit::ToTick(u64::MAX));
    let stopped_at = state(&mut c).now.expect("an instant").tick;
    advance(&mut c, Unit::ToTick(stopped_at / 2));
    assert_eq!(state(&mut c).ended, None);
    let before = kept(&mut c);
    let replies = send(&mut c, Message::Command(Command::Checkpoint));
    assert!(done(&replies), "{replies:?}");
    assert!(notes(&replies, CODE).is_empty());
    assert_eq!(kept(&mut c), before + 1);
}

/// What reads the past of a stopped run is no checkpoint of it for anyone: a window of the trace
/// older than the records kept is still produced, by re-execution (RFC 009 rule 9).
#[test]
fn the_trace_of_a_stopped_run_is_still_read() {
    let s = shipped_scenario("agent-fault-stop");
    let whole = host::run(&s);
    let all = whole.records().expect("records kept").to_vec();
    let options = Options {
        checkpoint_interval: 20,
        records_since_checkpoint: true,
        residency: Residency::Resident,
        ..host::options()
    };
    let mut run = host::try_start(&s, options).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(run.run_to_end(), EndReason::ActorFault);
    assert!(
        run.records().expect("records kept").len() < all.len(),
        "the early records have left"
    );
    assert_eq!(run.trace_window(0, 30).unwrap(), all[..30].to_vec());
    assert_eq!(run.ended(), Some(EndReason::ActorFault));
    assert!(run.checkpoint().is_err());
}

/// The application: "Take a checkpoint now" and "Branch from here" on a stopped run say why, and
/// the list of checkpoints and the run stay as they were.
#[test]
fn the_application_is_told_and_gets_no_checkpoint() {
    let s = shipped_scenario("agent-fault-stop");
    let mut c = controller(host::options());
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
    vm.open_scenario(s.text(&s.hashes()).into_bytes());
    pump(&mut c, &mut vm);
    for bytes in s.modules().into_values() {
        vm.load_module(bytes);
    }
    pump(&mut c, &mut vm);
    vm.new_run(Some(s.seed));
    pump(&mut c, &mut vm);
    vm.step(Unit::ToTick(u64::MAX));
    pump(&mut c, &mut vm);
    assert_eq!(vm.run.state, RunState::Ended);
    let said = |vm: &ViewModel| {
        vm.notices
            .iter()
            .filter(|n| n.notification.code == CODE)
            .count()
    };
    let (checkpoints, id) = (vm.checkpoints.len(), vm.run.run_id.clone());
    vm.take_checkpoint();
    pump(&mut c, &mut vm);
    assert_eq!(said(&vm), 1);
    assert_eq!(vm.checkpoints.len(), checkpoints);
    vm.branch();
    pump(&mut c, &mut vm);
    assert_eq!(said(&vm), 2);
    assert_eq!(vm.run.run_id, id);
}
