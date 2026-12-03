//! "Keep as scheduled changes" over the real Host (RFC 004 rule 20; RFC 015 finding C-1; external
//! design section 3.5 item 5; checklists B-57 and B-61): the round trip of every kind of
//! intervention (run, intervene, keep, save, reload). Each becomes a scheduled change that carries
//! its `kind` at its instant, and the reloaded scenario applies it, at the start of its tick, with
//! the intervention's effect.
use florn_admission::Admission;
use florn_conformance::circuit_scenarios::{cps_loop, motor_loop};
use florn_conformance::host;
use florn_conformance::scenario::Scenario;
use florn_conformance::shipped;
use florn_control::display::Record;
use florn_control::{Envelope, FieldValue, RunState, Unit};
use florn_host::Controller;
use florn_model::canonical::hex;
use florn_platform::FixedPlatform;
use florn_ui_model::{NotKept, ViewModel};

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

/// The scenario open with its modules, a run ready.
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

fn step_to(c: &mut C, vm: &mut ViewModel, tick: u64) {
    vm.step(Unit::ToTick(tick));
    pump(c, vm);
}

fn to_end(c: &mut C, vm: &mut ViewModel) {
    vm.run();
    pump(c, vm);
    assert_eq!(vm.run.state, RunState::Ended);
}

/// The run has ended; a new run is started, which is when the ended run's interventions are
/// offered to be kept.
fn offered(c: &mut C, vm: &mut ViewModel) {
    vm.new_run(Some(1));
    pump(c, vm);
}

/// Save the draft as text and open it again, a run ready.
fn reloaded(c: &mut C, vm: &mut ViewModel) {
    let text = vm.draft.to_toml();
    // A scenario is opened when no run is in progress (the Host refuses it with `control.not-now`
    // while one is running or paused): the second run goes to its end first.
    if vm.run.state != RunState::Ended {
        to_end(c, vm);
    }
    vm.open_scenario(text.into_bytes());
    pump(c, vm);
    assert!(
        vm.notices
            .iter()
            .all(|n| n.notification.code != "control.not-now"),
        "the saved scenario loads: {:?}",
        vm.notices
    );
    vm.new_run(Some(1));
    pump(c, vm);
}

fn triangle() -> (C, ViewModel) {
    let s = shipped::dv_triangle(100);
    let (mut c, mut vm) = opened(&s);
    step_to(&mut c, &mut vm, 500);
    (c, vm)
}

#[test]
fn a_link_intervention_kept_is_a_change_that_takes_the_link_down_at_the_same_instant() {
    let (mut c, mut vm) = triangle();
    vm.set_link(1001, false);
    pump(&mut c, &mut vm);
    to_end(&mut c, &mut vm);
    let at = vm.interventions[0].applied_at.expect("applied").tick;
    offered(&mut c, &mut vm);
    assert_eq!(vm.kept.len(), 1);
    assert_eq!(vm.kept[0].keep(&vm.draft), Ok(()));
    let before = vm.draft.changes.len();
    vm.keep_as_changes();
    assert!(vm.kept.is_empty(), "kept: nothing left in the list");
    assert_eq!(vm.draft.changes.len(), before + 1);
    let text = vm.draft.to_toml();
    assert!(text.contains("[[changes]]"), "{text}");
    assert!(
        text.contains("kind = \"link\""),
        "every kept change carries its kind: {text}"
    );
    reloaded(&mut c, &mut vm);
    to_end(&mut c, &mut vm);
    assert!(
        !vm.topology.link(1001).expect("the link").up,
        "the reloaded scenario takes the link down"
    );
    assert!(
        vm.timeline.entries.iter().any(|e| e.code == "link-changed"
            && e.target == 1001
            && e.at.tick == at
            && e.at.microstep == 0),
        "at the instant the intervention was applied"
    );
}

/// The newest value of every series of the actors 1 to `n`, to compare two runs' effects.
fn latest(vm: &ViewModel, n: u32) -> Vec<Option<f32>> {
    (1..=n)
        .flat_map(|a| (0..8u8).map(move |i| (a, i)))
        .map(|(a, i)| {
            vm.series
                .get(a, i)
                .and_then(|s| s.latest())
                .map(|s| s.value)
        })
        .collect()
}

#[test]
fn a_node_intervention_kept_is_a_change_that_takes_the_node_down_at_the_start_of_its_tick() {
    let (mut c, mut vm) = triangle();
    vm.set_node(2, false);
    pump(&mut c, &mut vm);
    to_end(&mut c, &mut vm);
    let at = vm.interventions[0].applied_at.expect("applied").tick;
    offered(&mut c, &mut vm);
    assert_eq!(vm.kept.len(), 1);
    assert_eq!(vm.kept[0].kind, "node");
    assert_eq!(vm.kept[0].keep(&vm.draft), Ok(()));
    vm.keep_as_changes();
    assert!(vm.kept.is_empty());
    let text = vm.draft.to_toml();
    assert!(text.contains("kind = \"node\""), "{text}");
    reloaded(&mut c, &mut vm);
    to_end(&mut c, &mut vm);
    assert!(vm.topology.node(2).expect("the node").down);
    let entry = vm
        .timeline
        .entries
        .iter()
        .find(|e| e.code == "node-changed" && e.target == 2)
        .expect("the change was applied");
    assert_eq!(
        (entry.at.tick, entry.at.microstep),
        (at, 0),
        "at the start of its tick"
    );
}

#[test]
fn a_message_intervention_kept_is_a_change_that_sends_the_same_bytes_to_the_same_port() {
    let (mut c, mut vm) = opened(&cps_loop());
    step_to(&mut c, &mut vm, 600_000_000);
    let payload = hex(&40.0f64.to_le_bytes());
    // The networked controller's set point frame: port 1, the little-endian f64 (RFC 012 rule 27).
    vm.intervene(
        5,
        "message",
        vec![
            ("actor".into(), FieldValue::Integer(5)),
            ("port".into(), FieldValue::Integer(1)),
            ("payload".into(), FieldValue::Text(payload.clone())),
        ],
        None,
    );
    pump(&mut c, &mut vm);
    to_end(&mut c, &mut vm);
    assert_eq!(vm.interventions[0].kind, "message");
    let effect = latest(&vm, 8);
    offered(&mut c, &mut vm);
    assert_eq!(vm.kept.len(), 1);
    assert_eq!(vm.kept[0].keep(&vm.draft), Ok(()));
    vm.keep_as_changes();
    assert!(vm.kept.is_empty());
    let change = vm.draft.changes.last().expect("the change");
    assert_eq!(change.kind.as_deref(), Some("message"));
    assert_eq!(change.target, 5);
    // The port by its name, the bytes by their text: both round trip through the TOML as text.
    let fields: Vec<(String, String)> = change
        .payload
        .iter()
        .map(|f| (f.name.clone(), f.committed.clone()))
        .collect();
    assert_eq!(fields.len(), 2, "{fields:?}");
    assert_eq!(fields[1], ("payload".into(), payload.clone()));
    assert!(
        !fields[0].1.is_empty() && fields[0].1.parse::<u32>().is_err(),
        "a name: {fields:?}"
    );
    let saved = vm.draft.to_toml();
    assert!(
        saved.contains(&format!("payload = \"{payload}\"")),
        "{saved}"
    );
    reloaded(&mut c, &mut vm);
    let after = vm.draft.changes.last().expect("kept through the reload");
    assert_eq!(after.kind.as_deref(), Some("message"));
    let by_name = |fields: &[(String, String)]| {
        let mut v = fields.to_vec();
        v.sort();
        v
    };
    assert_eq!(
        by_name(
            &after
                .payload
                .iter()
                .map(|f| (f.name.clone(), f.committed.clone()))
                .collect::<Vec<_>>()
        ),
        by_name(&fields),
        "the port and the bytes survive the file"
    );
    to_end(&mut c, &mut vm);
    // The change acts at the start of its tick and the intervention landed after that tick's
    // arrivals, so the two runs are the same in effect and not to the last digit (RFC 015
    // finding C-1): the set point of 40 is reached in both.
    let reloaded_effect = latest(&vm, 8);
    assert_eq!(reloaded_effect.len(), effect.len());
    let mut compared = 0;
    for (a, b) in effect.iter().zip(&reloaded_effect) {
        assert_eq!(a.is_some(), b.is_some());
        if let (Some(a), Some(b)) = (a, b) {
            assert!((a - b).abs() < 0.05, "{a} against {b}");
            compared += 1;
        }
    }
    assert!(compared >= 3);
    assert!(
        effect.iter().flatten().any(|v| (v - 40.0).abs() < 0.5),
        "the set point of the intervention is the one the plant follows: {effect:?}"
    );
}

#[test]
fn a_signal_intervention_kept_is_a_change_that_freezes_the_signal_at_the_start_of_its_tick() {
    let (mut c, mut vm) = opened(&motor_loop());
    step_to(&mut c, &mut vm, 600_000_000);
    // The sensor failure: the speed signal (a connection of the circuit) frozen at its held value.
    vm.intervene(
        102,
        "signal",
        vec![
            ("connection".into(), FieldValue::Integer(102)),
            ("held".into(), FieldValue::Boolean(true)),
        ],
        None,
    );
    pump(&mut c, &mut vm);
    to_end(&mut c, &mut vm);
    assert_eq!(vm.interventions[0].kind, "signal");
    let effect = latest(&vm, 6);
    offered(&mut c, &mut vm);
    assert_eq!(vm.kept.len(), 1);
    assert_eq!(vm.kept[0].keep(&vm.draft), Ok(()));
    vm.keep_as_changes();
    assert!(vm.kept.is_empty());
    let text = vm.draft.to_toml();
    assert!(text.contains("kind = \"signal\""), "{text}");
    // The target says which signal: no identity is written beside it (RFC 004 rule 11).
    assert!(!text.contains("connection = 102"), "{text}");
    reloaded(&mut c, &mut vm);
    to_end(&mut c, &mut vm);
    assert_eq!(
        latest(&vm, 6),
        effect,
        "the reloaded scenario freezes it the same"
    );
}

#[test]
fn each_request_gets_its_own_instant_and_only_one_applied_at_once_moves_when_kept() {
    // Applied at once, it landed at the next microstep of its instant; kept, it acts at the start
    // of its tick, before that tick's arrivals (RFC 015 finding C-1). One asked for a later tick
    // was placed at the start of that tick already, so keeping it changes nothing. A request that
    // names the current tick is applied at once too (RFC 001 rule 34): what matters is where it
    // landed. The Host applies them in the order of their instants, not of the requests, and each
    // request keeps its own: a swap would write a change at another's time.
    let (mut c, mut vm) = triangle();
    let now = vm.run.now.expect("paused at an instant").tick;
    let link = |vm: &mut ViewModel, at: u64| {
        vm.intervene(
            1001,
            "link",
            vec![("enabled".into(), FieldValue::Boolean(false))],
            Some(at),
        );
    };
    link(&mut vm, 2_500);
    link(&mut vm, now);
    vm.set_node(2, false);
    pump(&mut c, &mut vm);
    to_end(&mut c, &mut vm);
    let landed: Vec<(u64, bool, bool)> = vm
        .interventions
        .iter()
        .map(|i| {
            let at = i.applied_at.expect("applied");
            (at.tick, at.microstep > 0, i.moves_when_kept())
        })
        .collect();
    assert_eq!(
        landed,
        vec![(2_500, false, false), (now, true, true), (now, true, true)],
        "in the order of the requests"
    );
}

#[test]
fn the_guide_and_the_dialog_say_it_in_both_languages_and_the_old_refusal_is_gone() {
    for lang in ["en", "ja"] {
        let text = std::fs::read_to_string(format!(
            "{}/../florn-ui-web/locales/{lang}.json",
            env!("CARGO_MANIFEST_DIR")
        ))
        .expect("the locale");
        assert!(
            text.contains("\"keep_moves\""),
            "{lang}: the warning for one applied at once"
        );
        assert!(
            !text.contains("not_kept_kind"),
            "{lang}: no kind is refused any more"
        );
    }
}

#[test]
fn a_source_intervention_kept_is_a_change_of_the_world_that_sets_the_value_at_the_same_instant() {
    let (mut c, mut vm) = opened(&motor_loop());
    step_to(&mut c, &mut vm, 900_000_000);
    // The set point (identity 3) to 150 rad/s.
    assert!(vm.set_source(3, "150rad/s"));
    pump(&mut c, &mut vm);
    to_end(&mut c, &mut vm);
    let speed = |vm: &ViewModel| vm.series.get(2, 0).and_then(|s| s.latest()).expect("speed");
    assert!(
        (f64::from(speed(&vm).value) - 150.0).abs() < 4.5,
        "the intervention's effect: {}",
        speed(&vm).value
    );
    let at = vm.interventions[0].applied_at.expect("applied").tick;
    offered(&mut c, &mut vm);
    assert_eq!(vm.kept.len(), 1);
    assert_eq!(vm.kept[0].kind, "source");
    vm.keep_as_changes();
    assert!(vm.kept.is_empty());
    assert_eq!(
        vm.draft.changes.len(),
        2,
        "the scenario's own load step and this one"
    );
    let text = vm.draft.to_toml();
    assert!(text.contains("target = \"world:circuit\""), "{text}");
    // A kept change writes names, not identities (RFC 004 rule 11).
    let name = |id: u32| vm.draft.target_name(id).expect("an actor");
    assert!(text.contains(&format!("actor = \"{}\"", name(3))), "{text}");
    assert!(!text.contains("actor = 3"), "{text}");
    assert!(
        text.contains("kind = \"source\""),
        "every kept change carries its kind: {text}"
    );
    reloaded(&mut c, &mut vm);
    // Before the instant the set point is the scenario's; after it, the intervention's.
    step_to(&mut c, &mut vm, at.saturating_sub(10_000_000));
    assert!(
        (f64::from(speed(&vm).value) - 100.0).abs() < 4.5,
        "before: {}",
        speed(&vm).value
    );
    to_end(&mut c, &mut vm);
    assert!(
        (f64::from(speed(&vm).value) - 150.0).abs() < 4.5,
        "the reloaded scenario applies the change: {}",
        speed(&vm).value
    );
}

#[test]
fn an_intervention_a_replay_listed_without_its_content_is_not_kept() {
    let (mut c, mut vm) = triangle();
    vm.set_link(1001, false);
    pump(&mut c, &mut vm);
    to_end(&mut c, &mut vm);
    // A replay's list: the kind and the instant, not what was changed (the view did not ask).
    let mut listed = vm.interventions[0].clone();
    listed.content.clear();
    listed.target = 0;
    assert_eq!(listed.keep(&vm.draft), Err(NotKept::Content));
    listed.content = vm.interventions[0].content.clone();
    assert_eq!(listed.keep(&vm.draft), Err(NotKept::Target));
    listed.applied_at = None;
    assert_eq!(listed.keep(&vm.draft), Err(NotKept::Pending));
}

#[test]
fn a_scenario_whose_change_carries_a_kind_its_domain_refuses_is_refused_at_load() {
    // The domains read a change's `kind` as a request is read (RFC 015 finding C-1), at the load of
    // the scenario and not at its first run.
    let s = motor_loop();
    let text = s.text(&s.hashes());
    let bad = format!(
        "{text}\n[[changes]]\nat = \"100000000ns\"\ntarget = \"world:circuit\"\nkind = \"signal\"\n[changes.payload]\nheld = true\n"
    );
    let mut c = controller();
    let mut vm = ViewModel::new();
    vm.connect();
    pump(&mut c, &mut vm);
    vm.open_scenario(bad.into_bytes());
    pump(&mut c, &mut vm);
    assert!(
        vm.notices
            .iter()
            .any(|n| n.notification.code == "change.unsupported"),
        "{:?}",
        vm.notices
            .iter()
            .map(|n| n.notification.code.clone())
            .collect::<Vec<_>>()
    );
    assert!(vm.scenario.is_none(), "the scenario is not loaded");
}

/// A `link` request for `at`, with these fields.
fn link_at(vm: &mut ViewModel, at: Option<u64>, field: (&str, FieldValue)) {
    vm.intervene(1001, "link", vec![(field.0.into(), field.1)], at);
}

#[test]
fn a_refused_request_leaves_the_list_and_takes_no_other_requests_instant() {
    // "Keep" writes an intervention only with the instant the Host reported for that very request
    // (review of PR-61). A refused one left in the list would take the instant of a later one of
    // its kind, and its content would be saved there.
    for empty in [false, true] {
        let (mut c, mut vm) = triangle();
        if empty {
            vm.intervene(1001, "link", Vec::new(), Some(2_500));
        } else {
            link_at(&mut vm, Some(2_500), ("speed", FieldValue::Integer(3)));
        }
        link_at(
            &mut vm,
            Some(2_500),
            ("enabled", FieldValue::Boolean(false)),
        );
        pump(&mut c, &mut vm);
        assert_eq!(vm.interventions.len(), 1, "the refused one is dropped");
        assert!(
            vm.notices
                .iter()
                .any(|n| n.notification.ends == florn_control::Ends::Command),
            "and its refusal is shown: {:?}",
            vm.notices
        );
        to_end(&mut c, &mut vm);
        let only = &vm.interventions[0];
        assert_eq!(only.content, [("enabled".to_string(), "false".to_string())]);
        assert_eq!(
            only.applied_at.map(|a| (a.tick, a.microstep)),
            Some((2_500, 0))
        );
        offered(&mut c, &mut vm);
        vm.keep_as_changes();
        let text = vm.draft.to_toml();
        assert!(!text.contains("speed"), "{text}");
    }
}

#[test]
fn a_request_refused_for_the_runs_state_leaves_the_list_too() {
    let (mut c, mut vm) = triangle();
    to_end(&mut c, &mut vm);
    link_at(&mut vm, None, ("enabled", FieldValue::Boolean(false)));
    pump(&mut c, &mut vm);
    assert!(vm.interventions.is_empty(), "{:?}", vm.interventions);
}

#[test]
fn a_request_a_move_back_undid_takes_no_later_requests_instant() {
    // A request for a later tick that a move back dropped is not pending any more: were it left in
    // the list, the next request of its kind would give it its instant.
    let (mut c, mut vm) = triangle();
    link_at(&mut vm, Some(700), ("enabled", FieldValue::Boolean(false)));
    pump(&mut c, &mut vm);
    step_to(&mut c, &mut vm, 400);
    assert!(
        vm.interventions.is_empty(),
        "undone by the move back: {:?}",
        vm.interventions
    );
    assert_eq!(vm.undone.len(), 1, "and listed to ask again");
    step_to(&mut c, &mut vm, 800);
    link_at(&mut vm, None, ("enabled", FieldValue::Boolean(true)));
    pump(&mut c, &mut vm);
    to_end(&mut c, &mut vm);
    assert_eq!(vm.interventions.len(), 1, "{:?}", vm.interventions);
    assert_eq!(
        vm.interventions[0].content,
        [("enabled".to_string(), "true".to_string())]
    );
    // The new request takes the instant it landed at, after the tick the undone one had named.
    let landed = vm.interventions[0].applied_at.expect("applied");
    assert!(landed.tick >= 700 && landed.microstep > 0, "{landed:?}");
}

#[test]
fn a_kept_node_change_writes_no_identity_beside_its_target() {
    // The `actor` a `node` request may carry is its target again; a scenario names the target.
    let (mut c, mut vm) = triangle();
    vm.intervene(
        2,
        "node",
        vec![
            ("actor".into(), FieldValue::Integer(2)),
            ("up".into(), FieldValue::Boolean(false)),
        ],
        None,
    );
    pump(&mut c, &mut vm);
    to_end(&mut c, &mut vm);
    offered(&mut c, &mut vm);
    vm.keep_as_changes();
    assert!(vm.kept.is_empty(), "{:?}", vm.kept);
    let text = vm.draft.to_toml();
    assert!(!text.contains("actor = 2"), "{text}");
    reloaded(&mut c, &mut vm);
    to_end(&mut c, &mut vm);
    assert!(vm.topology.node(2).expect("the node").down);
}

/// The kinds the list of changes shows before a run, in the scenario's order.
fn listed_kinds(vm: &ViewModel) -> Vec<String> {
    vm.timeline
        .entries
        .iter()
        .filter(|e| e.kind == florn_ui_model::timeline::Kind::Change)
        .map(|e| e.code.clone())
        .collect()
}

#[test]
fn the_list_of_changes_before_a_run_names_each_changes_kind() {
    // A person must see what will happen before they run it (review of PR-61): the kind a change
    // carries, and for one that names none the kind it is read as.
    let (_, vm) = opened(&shipped::dv_triangle(100));
    assert_eq!(listed_kinds(&vm), ["link", "link"]);
    let (_, vm) = opened(&motor_loop());
    assert_eq!(listed_kinds(&vm), ["source"]);
    let s = shipped::dv_triangle(100);
    let text = s.text(&s.hashes());
    let node = florn_model::Manifest::parse(&text, &florn_model::HostMaxima::native())
        .expect("loads")
        .actor(2)
        .expect("an actor")
        .name
        .clone();
    let text = format!(
        "{text}\n[[changes]]\nat = \"2500ns\"\ntarget = \"{node}\"\nkind = \"node\"\n[changes.payload]\nup = false\n"
    );
    let mut c = controller();
    let mut vm = ViewModel::new();
    vm.connect();
    pump(&mut c, &mut vm);
    vm.open_scenario(text.into_bytes());
    pump(&mut c, &mut vm);
    assert_eq!(listed_kinds(&vm), ["link", "link", "node"]);
}

#[test]
fn only_a_request_the_host_said_it_took_takes_an_instant_or_is_undone_by_a_move_back() {
    // Before the Host's answer arrives, a request has no claim on an instant the Host reports: that
    // instant may be another front end's. And a move back the Host reports before it has answered
    // was made before the request was heard, so the request is not among what it undid.
    use florn_control::{At, Ends, Message, Notification, Scope, Severity, Value};
    let (_, mut vm) = triangle();
    vm.set_link(1001, false);
    let applied = Notification::new(
        "intervention.applied",
        Severity::Info,
        Scope::run(),
        Ends::Nothing,
    )
    .with(
        "at",
        Value::Instant(At {
            tick: 600,
            microstep: 1,
        }),
    )
    .with("kind", Value::Name("link".into()));
    vm.apply(&Message::Notification(applied));
    assert_eq!(
        vm.interventions[0].applied_at, None,
        "{:?}",
        vm.interventions
    );
    assert_eq!(
        vm.interventions.len(),
        2,
        "the instant is listed as its own"
    );
    let rewound = Notification::new("run.rewound", Severity::Info, Scope::run(), Ends::Nothing)
        .with("to", Value::Tick(100))
        .with("undone", Value::Count(1));
    vm.apply(&Message::Notification(rewound));
    assert_eq!(vm.interventions.len(), 1, "{:?}", vm.interventions);
    assert_eq!(vm.interventions[0].applied_at, None);
    assert_eq!(vm.undone.len(), 1, "the applied one, after the instant");
}

/// What the question before a move back names: each intervention's content and whether it has
/// been applied.
fn named(vm: &ViewModel) -> Vec<(String, bool)> {
    vm.go_back
        .as_ref()
        .expect("the question is asked")
        .undone
        .iter()
        .map(|i| {
            (
                florn_ui_model::timeline::pairs(&i.content),
                i.applied_at.is_some(),
            )
        })
        .collect()
}

#[test]
fn the_question_before_a_move_back_names_everything_the_move_undoes() {
    // A person must not learn of an undone action only afterwards (review of PR-61a): what was
    // applied after the instant, and what was asked and not yet applied.
    let (mut c, mut vm) = triangle();
    vm.set_link(1001, false);
    pump(&mut c, &mut vm);
    step_to(&mut c, &mut vm, 900);
    link_at(&mut vm, Some(2_500), ("enabled", FieldValue::Boolean(true)));
    pump(&mut c, &mut vm);
    assert!(!vm.goto(400), "asked first");
    assert_eq!(
        named(&vm),
        [
            ("enabled=false".to_string(), true),
            ("enabled=true".to_string(), false)
        ]
    );
    // The list follows what happens while the question stands: a request asked meanwhile is
    // named, and one the Host refuses is not.
    link_at(
        &mut vm,
        Some(2_600),
        ("enabled", FieldValue::Boolean(false)),
    );
    link_at(&mut vm, Some(2_700), ("speed", FieldValue::Integer(3)));
    assert_eq!(named(&vm).len(), 4, "asked, not yet answered");
    pump(&mut c, &mut vm);
    assert_eq!(named(&vm).len(), 3, "the refused one left");
    vm.confirm_go_back();
    pump(&mut c, &mut vm);
    assert_eq!(vm.undone.len(), 3, "{:?}", vm.undone);
    assert!(vm.interventions.is_empty(), "{:?}", vm.interventions);
}

#[test]
fn a_move_back_that_undoes_only_a_request_not_yet_applied_is_asked_first() {
    let (mut c, mut vm) = triangle();
    link_at(
        &mut vm,
        Some(2_500),
        ("enabled", FieldValue::Boolean(false)),
    );
    pump(&mut c, &mut vm);
    assert!(!vm.goto(300), "asked first");
    assert_eq!(named(&vm), [("enabled=false".to_string(), false)]);
}

#[test]
fn re_apply_sends_each_field_with_the_type_it_had() {
    // A `message`'s payload of digits only is bytes written as text, not a number: re-applied,
    // it is the same request (review of PR-61a).
    let (mut c, mut vm) = triangle();
    vm.intervene(
        2,
        "message",
        vec![
            ("actor".into(), FieldValue::Integer(2)),
            ("port".into(), FieldValue::Integer(0)),
            ("payload".into(), FieldValue::Text("4000".into())),
        ],
        None,
    );
    pump(&mut c, &mut vm);
    step_to(&mut c, &mut vm, 900);
    assert!(vm.interventions[0].applied_at.is_some(), "{:?}", vm.notices);
    step_to(&mut c, &mut vm, 300);
    assert_eq!(vm.undone.len(), 1, "{:?}", vm.undone);
    vm.reapply(0);
    pump(&mut c, &mut vm);
    assert!(
        vm.notices
            .iter()
            .all(|n| n.notification.ends != florn_control::Ends::Command),
        "taken: {:?}",
        vm.notices
    );
    to_end(&mut c, &mut vm);
    assert_eq!(vm.interventions.len(), 1, "{:?}", vm.interventions);
    assert!(vm.interventions[0].applied_at.is_some());
}
