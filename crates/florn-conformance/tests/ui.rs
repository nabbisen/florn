//! The view model and the scene over the real Host (RFC 005 rules 37 and 41; checklist C19):
//! the journeys' data flow without a browser. J1: open the triangle, run it, watch the
//! topology, the timeline and an inspector show neighbours forming and routes converging.
//! J3: take a link down as an intervention, see it listed with its instant, reconverge, step,
//! inspect a frame, replay. J2: author the triangle from an empty draft, with validation at
//! the field. And the rules of RFC 005 rule 39 a field obeys: typed text is kept, the model
//! never writes into a field being typed into, a language switch (nothing here) changes
//! nothing of it.
use florn_admission::Admission;
use florn_conformance::{host, shipped};
use florn_control::display::Record;
use florn_control::message::RunStateInfo;
use florn_control::{
    Answer, At, Code, Envelope, ExportKind, Message, Pacing, Progress, Query, RunState, Scope,
    Unit, Value,
};
use florn_host::Controller;
use florn_platform::FixedPlatform;
use florn_ui_model::timeline::Kind;
use florn_ui_model::{Inspector, Selection, ViewModel};
use florn_ui_scene::{Item, build, fit_all, hit_test};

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

/// A shell's loop: send what the view model wants, feed it every reply and the display
/// batch, until it wants nothing more.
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

/// Advance in slices like a paced shell, pumping after each.
fn advance_to(c: &mut C, vm: &mut ViewModel, tick: u64, slice: u64) {
    while vm.run.now.is_none_or(|n| n.tick < tick) && vm.run.state != RunState::Ended {
        let now = vm.topology.instant;
        vm.step(Unit::ToTick((now + slice).min(tick)));
        pump(c, vm);
        if vm.topology.instant >= tick {
            break;
        }
    }
}

fn open_triangle(c: &mut C, vm: &mut ViewModel) {
    let s = shipped::dv_triangle(100);
    vm.connect();
    pump(c, vm);
    vm.open_scenario(s.text(&s.hashes()).into_bytes());
    pump(c, vm);
    for bytes in s.modules().into_values() {
        vm.load_module(bytes);
    }
    pump(c, vm);
}

#[test]
fn j1_the_triangle_runs_and_its_routes_converge_in_the_views() {
    let mut c = controller();
    let mut vm = ViewModel::new();
    open_triangle(&mut c, &mut vm);
    assert_eq!(vm.status.transport, None, "no transport was declared");
    assert!(vm.support.is_some() && vm.capacity.is_some());
    let s = vm.scenario.as_ref().expect("the scenario");
    assert_eq!(s.actors.len(), 3);
    assert_eq!(s.domains, vec!["core", "network"]);
    assert!(s.classes.iter().any(|(c, n)| *c == 4 && n == "frame"));
    assert_eq!(vm.topology.nodes.len(), 3);
    assert_eq!(vm.topology.links.len(), 3);
    assert!(vm.topology.links.iter().all(|l| l.up));
    // The scheduled changes are listed before the run starts.
    assert_eq!(
        vm.timeline
            .entries
            .iter()
            .filter(|e| e.kind == Kind::Change)
            .count(),
        2
    );
    assert_eq!(vm.run.state, RunState::Ready);

    vm.new_run(Some(1));
    pump(&mut c, &mut vm);
    assert_eq!(vm.run.state, RunState::Paused);
    assert_eq!(vm.run.seed, Some(1));
    advance_to(&mut c, &mut vm, 900, 50);
    // Routes converged: r1's inspector shows a route to every other router, and the
    // timeline holds neighbour and route reports, activations of the frame class, and the
    // domain's events.
    vm.select(Selection::Actor(1));
    pump(&mut c, &mut vm);
    let Inspector::Actor(a) = &vm.inspector else {
        panic!("an actor inspector");
    };
    assert!(a.alive && !a.down);
    assert_eq!(a.summary.name, "a1");
    assert_eq!(
        a.config.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
        ["router-id", "period", "infinity"]
    );
    assert_eq!(a.config[1].committed, "100ns");
    let route = a
        .reports
        .iter()
        .find(|r| r.name == "route")
        .expect("a route report");
    assert!(route.fields.iter().any(|(k, _)| k == "prefix"));
    let routes: Vec<&florn_ui_model::timeline::Entry> = vm
        .timeline
        .entries
        .iter()
        .filter(|e| e.kind == Kind::Report && e.code == "route" && e.origin == 1)
        .collect();
    assert!(routes.len() >= 2, "{routes:?}");
    assert!(
        routes
            .iter()
            .any(|e| e.detail.contains("prefix=2") || e.detail.contains("prefix=r2"))
    );
    assert!(
        vm.timeline
            .entries
            .iter()
            .any(|e| e.kind == Kind::Report && e.code == "neighbour")
    );
    assert!(
        vm.timeline
            .entries
            .iter()
            .any(|e| e.kind == Kind::Activation && e.class == 4)
    );
    assert_eq!(vm.timeline.class_name(4), Some("frame"));
    // Flights were drawn: the scene at the instant reached placed moving objects, and the
    // topology's activity marks the routers.
    assert!(vm.topology.nodes.iter().any(|n| n.last_active > 0));
    fit_all(&mut vm);
    let scene = build(&vm, vm.topology.instant);
    assert_eq!(scene.nodes_visible, 3);
    assert_eq!(scene.description.selected.as_deref(), Some("a1"));
    // The filter by actor keeps r1's entries only.
    vm.timeline.filter.actor = Some(1);
    let visible = vm.timeline.visible();
    assert!(!visible.is_empty());
    assert!(visible.iter().all(|&i| {
        let e = &vm.timeline.entries[i];
        e.origin == 1 || e.target == 1
    }));
    vm.timeline.filter.actor = None;
}

#[test]
fn j3_a_link_intervention_is_listed_applied_reconverges_and_replays() {
    let mut c = controller();
    let mut vm = ViewModel::new();
    open_triangle(&mut c, &mut vm);
    vm.new_run(Some(1));
    pump(&mut c, &mut vm);
    advance_to(&mut c, &mut vm, 500, 50);
    // The control says what it does: take c1 (r2-r3) down at the next instant. The Host
    // applies it and reports the instant; the list shows it.
    vm.set_link(1001, false);
    pump(&mut c, &mut vm);
    assert_eq!(vm.interventions.len(), 1);
    assert_eq!(vm.interventions[0].kind, "link");
    assert_eq!(vm.interventions[0].target, 1001);
    vm.step(Unit::OneEvent);
    pump(&mut c, &mut vm);
    assert!(
        vm.interventions[0].applied_at.is_some(),
        "{:?}",
        vm.interventions
    );
    assert!(
        !vm.topology.link(1001).unwrap().up,
        "the topology shows the link down"
    );
    assert!(
        vm.timeline
            .entries
            .iter()
            .any(|e| e.kind == Kind::Event && e.code == "link-changed" && e.target == 1001)
    );
    assert!(
        vm.timeline
            .entries
            .iter()
            .any(|e| e.kind == Kind::Intervention)
    );
    // The connection's inspector says so too.
    vm.select(Selection::Connection(1001));
    pump(&mut c, &mut vm);
    let Inspector::Connection(ci) = &vm.inspector else {
        panic!("a connection inspector");
    };
    assert!(!ci.up);
    assert_eq!(ci.summary.ty.as_deref(), Some("network/link"));
    assert_eq!(ci.attrs[0].name, "delay");
    // Reconvergence: r2 reaches r3 through r1 within three periods.
    advance_to(&mut c, &mut vm, 900, 50);
    vm.select(Selection::Actor(2));
    pump(&mut c, &mut vm);
    let Inspector::Actor(a) = &vm.inspector else {
        panic!("an actor inspector");
    };
    let route = a
        .reports
        .iter()
        .find(|r| r.name == "route")
        .expect("a route");
    assert!(!route.fields.is_empty());
    // The scene: the link down is dashed; hit testing the link's middle selects it.
    fit_all(&mut vm);
    let scene = build(&vm, vm.topology.instant);
    assert_eq!(scene.description.links_down, 1);
    assert!(
        scene
            .items
            .iter()
            .any(|i| matches!(i, Item::Lines { stroke, .. } if stroke.dashed))
    );
    let l = florn_ui_scene::Layout::of(&vm.topology);
    let vp = vm.topology.viewport;
    let (p2, p3) = (
        vp.world_to_screen(l.nodes[1]),
        vp.world_to_screen(l.nodes[2]),
    );
    let mid = florn_ui_model::Point {
        x: (p2.x + p3.x) / 2.0,
        y: (p2.y + p3.y) / 2.0,
    };
    assert_eq!(hit_test(&vm, mid, 6.0), Selection::Connection(1001));
    // Inspect a frame: a handled frame's send, its bytes and its decoded fields.
    let (entry, _) = vm
        .timeline
        .entries
        .iter()
        .enumerate()
        .find(|(_, e)| e.kind == Kind::Activation && !e.sends.is_empty() && e.target == 1)
        .map(|(i, e)| (i, e.clone()))
        .expect("an activation with a send");
    vm.select(Selection::Message {
        entry,
        send: Some(0),
    });
    pump(&mut c, &mut vm);
    let Inspector::Message(m) = &vm.inspector else {
        panic!("a message inspector");
    };
    assert!(!m.pending);
    assert_eq!(m.protocol.as_deref(), Some("distance-vector"));
    let payload = m.payload.as_ref().expect("the run keeps payloads");
    assert_eq!(payload.len() as u32, m.send.as_ref().expect("the send").len);
    let decoded = m
        .decoded
        .as_ref()
        .expect("the domain decodes distance-vector");
    assert!(decoded.iter().any(|(k, _)| k == "sender"), "{decoded:?}");
    // Another message is selected before the first one's answers are in: each answer meets the
    // message it was asked for, and the one shown ends with its own bytes and fields.
    let first = (payload.clone(), decoded.clone());
    let digest = m.send.as_ref().expect("the send").digest.clone();
    let other = vm
        .timeline
        .entries
        .iter()
        .position(|e| {
            e.kind == Kind::Activation && e.sends.first().is_some_and(|s| s.digest != digest)
        })
        .expect("a send of another payload");
    let shown = |vm: &ViewModel| match &vm.inspector {
        Inspector::Message(m) => (m.entry, m.payload.clone(), m.decoded.clone(), m.pending),
        _ => panic!("a message inspector"),
    };
    let choose = |vm: &mut ViewModel, entry| {
        vm.select(Selection::Message {
            entry,
            send: Some(0),
        });
    };
    choose(&mut vm, other);
    pump(&mut c, &mut vm);
    let alone = shown(&vm);
    assert_ne!(alone.1.as_ref(), Some(&first.0), "other bytes");
    choose(&mut vm, entry);
    choose(&mut vm, other);
    // Answer by answer: at no time does the message shown hold the other one's.
    loop {
        let out = vm.take_outbox();
        if out.is_empty() {
            break;
        }
        for m in out {
            for reply in c.handle(Envelope::new(m)) {
                vm.apply(&reply);
                let (at, payload, decoded, _) = shown(&vm);
                assert_eq!(at, other);
                assert!(payload.is_none() || payload == alone.1, "{payload:?}");
                assert!(decoded.is_none() || decoded == alone.2, "{decoded:?}");
            }
        }
    }
    assert_eq!(shown(&vm), alone);
    // Export the record and replay it: the comparison matches and the interventions apply.
    vm.confirm_export(ExportKind::RunRecord {
        trace: true,
        payloads: false,
    });
    let mut record = None;
    for m in vm.take_outbox() {
        for reply in c.handle(Envelope::new(m)) {
            if let Message::Answer(florn_control::Answer::Exported { bytes, .. }) = &reply {
                record = Some(bytes.clone());
            }
            vm.apply(&reply);
        }
    }
    let record = record.expect("exported");
    vm.replay(record);
    pump(&mut c, &mut vm);
    assert_eq!(vm.run.state, RunState::Paused);
    assert!(
        vm.interventions.is_empty(),
        "a new run: the list starts again"
    );
    assert_eq!(vm.kept.len(), 1, "the ended run's interventions are kept");
    vm.run();
    pump(&mut c, &mut vm);
    assert_eq!(vm.run.state, RunState::Ended);
    assert_eq!(vm.status.replay.as_deref(), Some("replay.matched"));
    assert!(vm.run.chain.is_some());
    // The replay applied the recorded intervention at its instant, and the list says so.
    assert_eq!(vm.interventions.len(), 1, "{:?}", vm.interventions);
    assert_eq!(vm.interventions[0].kind, "link");
    assert_eq!(vm.interventions[0].applied_at, vm.kept[0].applied_at);
}

#[test]
fn j2_the_triangle_authored_from_an_empty_draft_runs_to_the_runners_digest() {
    let mut c = controller();
    let mut vm = ViewModel::new();
    vm.connect();
    pump(&mut c, &mut vm);
    let s = shipped::dv_triangle(100);
    let hashes = s.hashes();
    let modules = s.modules();
    // The module is imported and admitted first (§3.9): its manifest is shown.
    let dv = modules.get("distance_vector").expect("the module").clone();
    vm.admit(dv.clone());
    let mut admitted = None;
    for m in vm.take_outbox() {
        for reply in c.handle(Envelope::new(m)) {
            if let Message::Answer(florn_control::Answer::Admitted { module, .. }) = &reply {
                admitted = Some(module.clone());
            }
            vm.apply(&reply);
        }
    }
    let admitted = admitted.expect("admitted");
    assert_eq!(admitted.kind, "distance-vector");
    assert!(admitted.tables.iter().any(|(t, f)| {
        t == "network"
            && f.iter()
                .any(|(k, v)| k == "protocol" && v == "distance-vector")
    }));
    // Place three routers, connect them, set a link's delay and loss.
    let d = &mut vm.draft;
    d.name.type_text("triangle");
    d.name.commit();
    d.end.type_text("3000ns");
    d.end.commit();
    d.add_module(florn_ui_model::draft::DraftModule {
        name: "distance_vector".into(),
        sha256: hashes["distance_vector"].clone(),
        contract: admitted.contract.clone(),
        summary: Some(admitted.clone()),
    });
    let r1 = d.place("distance_vector", "network/interface", 2).unwrap();
    let r2 = d.place("distance_vector", "network/interface", 2).unwrap();
    let r3 = d.place("distance_vector", "network/interface", 2).unwrap();
    for (id, _) in [(r1, 0), (r2, 0), (r3, 0)] {
        d.set_config(id, "period", "100ns");
        d.set_config(id, "infinity", "16");
    }
    let c0 = d.connect("network/link", &[(r1, 0), (r2, 0)]);
    let c1 = d.connect("network/link", &[(r2, 1), (r3, 0)]);
    let c2 = d.connect("network/link", &[(r3, 1), (r1, 1)]);
    for l in [c0, c1, c2] {
        d.set_attr(l, "delay", "2ns");
    }
    // Validation at the field: a bare number where a quantity goes is refused by the field
    // itself, before the Host sees it.
    let f = d.set_attr(c0, "delay", "5").unwrap();
    assert_eq!(f.problem, Some(florn_ui_model::fields::Problem::NeedsUnit));
    assert!(!f.is_valid());
    assert_eq!(d.problems(), 1);
    d.set_attr(c0, "delay", "2ns");
    d.set_attr(c0, "loss", "0.0");
    assert_eq!(d.problems(), 0);
    d.schedule("1000ns", c0, &[("enabled", "false")]);
    d.schedule("2000ns", c0, &[("enabled", "true")]);
    // A value the Host refuses comes back to its field, and the scenario cannot run.
    d.set_attr(c1, "delay", "2kg");
    vm.load_draft();
    pump(&mut c, &mut vm);
    assert!(!vm.draft.errors.is_empty(), "the Host refused");
    let delay = vm.draft.connections[1]
        .attrs
        .iter()
        .find(|f| f.name == "delay")
        .unwrap();
    assert!(
        !delay.errors.is_empty(),
        "the refusal is at the field: {:?}",
        vm.draft.errors
    );
    assert_eq!(vm.run.state, RunState::Invalid);
    vm.draft.set_attr(c1, "delay", "2ns");
    vm.load_draft();
    pump(&mut c, &mut vm);
    assert!(vm.draft.errors.is_empty(), "{:?}", vm.draft.errors);
    vm.load_module(dv);
    pump(&mut c, &mut vm);
    assert_eq!(vm.run.state, RunState::Ready);
    // The run converges, and the digest equals the runner's for the shipped scenario.
    vm.new_run(Some(1));
    pump(&mut c, &mut vm);
    vm.run();
    pump(&mut c, &mut vm);
    assert_eq!(vm.run.state, RunState::Ended);
    let runner = host::run(&shipped::dv_triangle(100));
    assert_eq!(vm.run.chain.as_deref(), Some(runner.chain_hex().as_str()));
}

#[test]
fn fields_keep_typed_text_across_refreshes_and_selection_sets_them() {
    let mut c = controller();
    let mut vm = ViewModel::new();
    open_triangle(&mut c, &mut vm);
    vm.select(Selection::Actor(2));
    pump(&mut c, &mut vm);
    let Inspector::Actor(a) = &mut vm.inspector else {
        panic!("an actor inspector");
    };
    let period = a.config.iter().position(|f| f.name == "period").unwrap();
    a.config[period].type_text("250n");
    // Selecting again sets the fields from the model (rule 39: only then).
    vm.select_step(0);
    let Inspector::Actor(a) = &vm.inspector else {
        panic!()
    };
    assert_eq!(a.summary.id, 2);
    assert_eq!(
        a.config[period].text, "100ns",
        "selecting sets the fields from the model"
    );
    let Inspector::Actor(a) = &mut vm.inspector else {
        panic!()
    };
    a.config[period].type_text("250n");
    // The Host answers the actor query meanwhile (a refresh): the typed text stays.
    pump(&mut c, &mut vm);
    let Inspector::Actor(a) = &vm.inspector else {
        panic!()
    };
    assert_eq!(
        a.config[period].text, "250n",
        "the answer did not write into the field"
    );
    assert!(a.config[period].dirty);
    // A language switch is the shell's; nothing of the typed text lives here to change.
    vm.select_step(1);
    let Inspector::Actor(a) = &vm.inspector else {
        panic!()
    };
    assert_eq!(a.summary.id, 3);
    assert_eq!(a.config[period].text, "100ns");
    // The scene draws the selection and the keyboard walks the list.
    vm.select_step(-1);
    assert_eq!(vm.selection, Selection::Actor(2));
    vm.select_step(2);
    assert_eq!(vm.selection, Selection::Actor(1));
    vm.set_speed(Pacing::TicksPerSecond(1_000));
    pump(&mut c, &mut vm);
    assert_eq!(vm.run.pacing, Pacing::TicksPerSecond(1_000));
}

/// A run paced in slices ends between two commands: the view model fetches the run's state
/// then, so that the digest and the end it shows are the run's own, not a stale answer's.
#[test]
fn a_paced_run_s_digest_is_fetched_when_it_ends() {
    let mut c = controller();
    let mut vm = ViewModel::new();
    open_triangle(&mut c, &mut vm);
    vm.new_run(Some(1));
    pump(&mut c, &mut vm);
    let stale = vm.run.chain.clone();
    vm.set_speed(Pacing::TicksPerSecond(1_000));
    vm.run();
    pump(&mut c, &mut vm);
    assert_eq!(vm.run.state, RunState::Running);
    while vm.run.state != RunState::Ended {
        for reply in c.pump(500) {
            vm.apply(&reply);
        }
        pump(&mut c, &mut vm);
    }
    let runner = host::run(&shipped::dv_triangle(100));
    assert_ne!(vm.run.chain, stale);
    assert_eq!(vm.run.chain.as_deref(), Some(runner.chain_hex().as_str()));
    assert_eq!(vm.run.ended.as_deref(), Some("end-reached"));
}

fn state_answer(state: RunState, records: u64, chain: &str) -> Message {
    Message::Answer(Answer::RunState(RunStateInfo {
        state,
        now: Some(At {
            tick: records,
            microstep: 0,
        }),
        handled: records,
        records,
        chain: Some(chain.into()),
        seed: Some(1),
        pacing: Pacing::Fastest,
        ended: (state == RunState::Ended).then(|| "end-reached".to_string()),
        reproducible: true,
        run_id: Some("run".into()),
        display: None,
    }))
}

fn ended_progress(records: u64) -> Message {
    Message::Progress(Progress {
        state: RunState::Ended,
        now: At {
            tick: records,
            microstep: 0,
        },
        handled: records,
        records,
    })
}

/// The run view never shows `ended` next to the digest of an earlier answer (RFC 005 rule 37;
/// the PR-38 follow-up): when a progress message or the `run.ended` notification announces the
/// end before the state answer, what only the answer carries is pending, an answer asked for
/// earlier is the view of its own point (never the end's), and the awaited answer fills it.
#[test]
fn an_ended_run_shows_no_digest_from_an_earlier_answer() {
    let mut vm = ViewModel::new();
    vm.apply(&state_answer(RunState::Running, 188, "stale"));
    assert_eq!(vm.run.chain.as_deref(), Some("stale"));
    assert!(!vm.run.answer_pending);

    // The end is announced by a progress message; the answer has not come.
    vm.apply(&ended_progress(1_438));
    assert_eq!(vm.run.state, RunState::Ended);
    assert_eq!(vm.run.chain, None, "pending, not the previous answer's");
    assert_eq!(vm.run.ended, None);
    assert!(vm.run.answer_pending);
    assert_eq!(vm.run.records, 1_438);
    // The model asked for the state, once.
    let asked = vm.take_outbox();
    assert_eq!(
        asked
            .iter()
            .filter(|m| matches!(m, Message::Query(Query::RunState)))
            .count(),
        1
    );

    // An answer asked for before the end was known arrives first. It describes an earlier point
    // and says so (state and counts together): the view is that point's, with that point's digest,
    // never `ended` next to it.
    vm.apply(&state_answer(RunState::Running, 188, "stale"));
    assert_ne!(
        (vm.run.state, vm.run.chain.as_deref()),
        (RunState::Ended, Some("stale"))
    );
    assert!(!vm.run.answer_pending);

    // The awaited answer fills what was pending.
    vm.apply(&ended_progress(1_438));
    vm.apply(&state_answer(RunState::Ended, 1_438, "final"));
    assert_eq!(vm.run.chain.as_deref(), Some("final"));
    assert_eq!(vm.run.ended.as_deref(), Some("end-reached"));
    assert!(!vm.run.answer_pending);

    // The same through the notification of the end (its reason is known, the digest is not).
    let mut vm = ViewModel::new();
    vm.apply(&state_answer(RunState::Running, 188, "stale"));
    let ended = Code::RunEnded.notification(Scope::run(), vec![Value::Enum("end-reached".into())]);
    vm.apply(&Message::Notification(ended));
    assert_eq!(vm.run.state, RunState::Ended);
    assert_eq!(vm.run.ended.as_deref(), Some("end-reached"));
    assert_eq!(vm.run.chain, None);
    assert!(vm.run.answer_pending);
    vm.apply(&state_answer(RunState::Ended, 1_438, "final"));
    assert_eq!(vm.run.chain.as_deref(), Some("final"));
    assert!(!vm.run.answer_pending);

    // A run that goes on after all (a progress message that is not the end) is not left pending.
    let mut vm = ViewModel::new();
    vm.apply(&state_answer(RunState::Running, 188, "stale"));
    vm.apply(&ended_progress(1_438));
    assert!(vm.run.answer_pending);
    vm.apply(&Message::Progress(Progress {
        state: RunState::Running,
        now: At {
            tick: 1_439,
            microstep: 0,
        },
        handled: 1_439,
        records: 1_439,
    }));
    assert!(!vm.run.answer_pending);
}

/// J4's first half: the scenario saved from the draft is the same scenario (the hash the
/// Host computes over its content), so that a run record of the original replays under it.
#[test]
fn a_saved_scenario_is_the_same_scenario() {
    let mut c = controller();
    let mut vm = ViewModel::new();
    open_triangle(&mut c, &mut vm);
    let original = vm.scenario.as_ref().unwrap().sha256.clone();
    let text = vm.draft.to_toml();
    let mut again = controller();
    let mut vm2 = ViewModel::new();
    vm2.connect();
    pump(&mut again, &mut vm2);
    vm2.open_scenario(text.into_bytes());
    pump(&mut again, &mut vm2);
    let saved = vm2
        .scenario
        .as_ref()
        .expect("the saved scenario loads")
        .sha256
        .clone();
    assert_eq!(saved, original, "{}", vm.draft.to_toml());
    // With per-port attributes and limits beyond the default too.
    let s = shipped::net_pair("saved-pair", 1_000, 50, 64, false)
        .link("network/link", &[(1, 0), (2, 0)], &[("delay", "\"2ns\"")])
        .per_port((1, 0), &[("cost", "3")])
        .limit("budget", "1000000");
    let mut c3 = controller();
    let mut vm3 = ViewModel::new();
    vm3.connect();
    pump(&mut c3, &mut vm3);
    vm3.open_scenario(s.text(&s.hashes()).into_bytes());
    pump(&mut c3, &mut vm3);
    let original = vm3.scenario.as_ref().unwrap().sha256.clone();
    let text = vm3.draft.to_toml();
    let mut c4 = controller();
    let mut vm4 = ViewModel::new();
    vm4.connect();
    pump(&mut c4, &mut vm4);
    vm4.open_scenario(text.clone().into_bytes());
    pump(&mut c4, &mut vm4);
    assert_eq!(
        vm4.scenario.as_ref().map(|x| x.sha256.clone()),
        Some(original),
        "{text}"
    );
}

/// J4 (AC-010): the scenario saved from the application reloads, and the run record of a
/// run with an intervention replays under it to the same digest.
#[test]
fn j4_the_saved_scenario_reloads_and_replays_the_saved_run() {
    let mut c = controller();
    let mut vm = ViewModel::new();
    open_triangle(&mut c, &mut vm);
    vm.new_run(Some(1));
    pump(&mut c, &mut vm);
    advance_to(&mut c, &mut vm, 500, 50);
    vm.set_link(1001, false);
    pump(&mut c, &mut vm);
    vm.run();
    pump(&mut c, &mut vm);
    assert_eq!(vm.run.state, RunState::Ended);
    let chain = vm.run.chain.clone();
    vm.confirm_export(ExportKind::RunRecord {
        trace: true,
        payloads: false,
    });
    let mut record = None;
    for m in vm.take_outbox() {
        for reply in c.handle(Envelope::new(m)) {
            if let Message::Answer(florn_control::Answer::Exported { bytes, .. }) = &reply {
                record = Some(bytes.clone());
            }
            vm.apply(&reply);
        }
    }
    let record = record.expect("exported");
    let saved = vm.draft.to_toml();
    // Reload the saved scenario, as a file, then replay the record under it.
    vm.open_scenario(saved.into_bytes());
    pump(&mut c, &mut vm);
    assert_eq!(vm.run.state, RunState::Ready, "{:?}", vm.notices);
    vm.replay(record);
    pump(&mut c, &mut vm);
    assert_eq!(
        vm.run.state,
        RunState::Paused,
        "{:?}",
        vm.notices
            .iter()
            .map(|n| n.notification.code.clone())
            .collect::<Vec<_>>()
    );
    vm.run();
    pump(&mut c, &mut vm);
    assert_eq!(vm.run.state, RunState::Ended);
    assert_eq!(vm.status.replay.as_deref(), Some("replay.matched"));
    assert_eq!(vm.run.chain, chain);
    assert_eq!(vm.interventions.len(), 1);
}

fn controller_with(options: florn_host::Options) -> C {
    Controller::new(
        host::engine(),
        Admission::default(),
        Box::new(FixedPlatform::default()),
        host::domains(),
        options,
    )
}

/// RFC 009 rules 19 and 8 through the view model (checklist C28, P1): a backward "Go to…" with
/// interventions after the instant waits for the person's word with the list of what it would
/// undo; afterwards the timeline ends at the instant, the intervention is listed as undone and
/// can be re-applied at its instant; the run continued to the end gives the plain digest when
/// nothing is re-applied, and the cut run's when it is.
#[test]
fn p1_going_back_asks_first_lists_the_undone_and_reapplies_them() {
    let s = shipped::dv_triangle(100);
    let mut plain = host::try_start(&s, host::options()).unwrap();
    plain.run_to_end();
    let mut cut = host::try_start(&s, host::options()).unwrap();
    cut.advance(florn_host::Advance::ToTick(1_500));
    cut.intervene_map(Some(1_500), 1001, &cut_content())
        .unwrap();
    cut.run_to_end();

    let mut c = controller_with(florn_host::Options {
        checkpoint_interval: 100,
        ..host::options()
    });
    let mut vm = ViewModel::new();
    open_triangle(&mut c, &mut vm);
    vm.new_run(Some(s.seed));
    pump(&mut c, &mut vm);
    advance_to(&mut c, &mut vm, 1_000, 100);
    // Asked at 1,000 for the instant 1,500: applied at its boundary (RFC 001 rule 34).
    vm.intervene(
        1001,
        "link",
        vec![("enabled".into(), florn_control::FieldValue::Boolean(false))],
        Some(1_500),
    );
    pump(&mut c, &mut vm);
    advance_to(&mut c, &mut vm, 2_200, 100);
    assert_eq!(vm.interventions.len(), 1);
    assert_eq!(vm.interventions[0].applied_at.map(|a| a.tick), Some(1_500));
    let rows_before = vm.timeline.entries.len();
    assert!(vm.timeline.entries.iter().any(|e| e.at.tick > 1_000));
    // Forward moves need no word; a backward move past the intervention does.
    assert!(vm.goto(2_300));
    pump(&mut c, &mut vm);
    assert!(!vm.goto(1_000), "asked first");
    let plan = vm.go_back.clone().expect("the plan");
    assert_eq!((plan.tick, plan.undone.len()), (1_000, 1));
    assert_eq!(plan.undone[0].kind, "link");
    vm.cancel_go_back();
    assert!(vm.go_back.is_none());
    assert!(!vm.goto(1_000));
    vm.confirm_go_back();
    pump(&mut c, &mut vm);
    assert!(
        vm.run.now.is_some_and(|a| a.tick <= 1_000),
        "{:?}",
        vm.run.now
    );
    assert_eq!(vm.interventions.len(), 0);
    assert_eq!(vm.undone.len(), 1, "listed as undone");
    assert_eq!(vm.undone[0].applied_at.map(|a| a.tick), Some(1_500));
    assert!(vm.timeline.entries.len() < rows_before);
    assert!(
        vm.timeline
            .entries
            .iter()
            .all(|e| e.record.is_none() || e.at.tick <= 1_000),
        "the timeline ends at the instant"
    );
    assert!(
        vm.topology.link(1001).is_none_or(|l| l.up),
        "the link is up again"
    );
    assert!(!vm.checkpoints.is_empty());
    // Nothing re-applied: the plain digest.
    vm.run();
    pump(&mut c, &mut vm);
    assert_eq!(vm.run.state, RunState::Ended);
    assert_eq!(vm.run.chain, Some(plain.chain_hex()));
    assert_eq!(vm.undone.len(), 1, "still offered");
    // Back again and re-applied at its instant: the cut run's digest.
    assert!(vm.goto(1_000), "nothing applied after the instant now");
    pump(&mut c, &mut vm);
    vm.reapply(0);
    pump(&mut c, &mut vm);
    assert_eq!((vm.undone.len(), vm.interventions.len()), (0, 1));
    assert_eq!(vm.interventions[0].requested_at, Some(1_500));
    vm.run();
    pump(&mut c, &mut vm);
    assert_eq!(vm.run.chain, Some(cut.chain_hex()));
    assert_eq!(vm.interventions[0].applied_at.map(|a| a.tick), Some(1_500));
}

fn cut_content() -> Vec<u8> {
    let mut m = florn_model::manifest::DomainMap::new();
    m.insert(
        "kind".into(),
        florn_model::manifest::DomainValue::Text("link".into()),
    );
    m.insert(
        "enabled".into(),
        florn_model::manifest::DomainValue::Boolean(false),
    );
    let mut e = florn_model::canonical::Encoder::default();
    florn_model::canonical::domain_map(&mut e, &m);
    e.finish()
}

/// RFC 009 rules 10 to 12 and 19 through the view model (P2): "Branch from here" keeps the
/// run's lists and names the parent; the parent's record arrives to be kept, not written out;
/// "Take a checkpoint now" lengthens the list; a checkpoint export is previewed by its kind.
#[test]
fn p2_a_branch_names_its_parent_and_keeps_the_lists() {
    let s = shipped::dv_triangle(100);
    let mut c = controller_with(florn_host::Options {
        checkpoint_interval: 0,
        ..host::options()
    });
    let mut vm = ViewModel::new();
    open_triangle(&mut c, &mut vm);
    vm.new_run(Some(s.seed));
    pump(&mut c, &mut vm);
    advance_to(&mut c, &mut vm, 800, 100);
    vm.set_link(1001, false);
    pump(&mut c, &mut vm);
    advance_to(&mut c, &mut vm, 1_200, 100);
    let kept_before = vm.checkpoints.len();
    vm.take_checkpoint();
    pump(&mut c, &mut vm);
    assert_eq!(vm.checkpoints.len(), kept_before + 1);
    vm.preview_export(ExportKind::Checkpoint {
        index: vm.checkpoints.len() as u32 - 1,
    });
    pump(&mut c, &mut vm);
    assert!(
        vm.preview
            .as_ref()
            .is_some_and(|p| p.kind == florn_control::FileKind::Checkpoint)
    );
    vm.confirm_pending_export();
    pump(&mut c, &mut vm);
    let file = vm.take_exported().expect("the checkpoint file");
    assert_eq!(file.kind, florn_control::FileKind::Checkpoint);
    assert!(!file.keep_only);
    let parent_id = vm.run.run_id.clone().unwrap();
    let rows = vm.timeline.entries.len();
    vm.branch();
    pump(&mut c, &mut vm);
    assert_ne!(vm.run.run_id, Some(parent_id.clone()));
    assert_eq!(
        vm.run.parent.as_ref().map(|(_, p)| p.as_str()),
        Some(parent_id.as_str())
    );
    assert!(
        vm.run
            .parent
            .as_ref()
            .is_some_and(|(t, _)| *t <= 1_200 && *t > 800)
    );
    assert_eq!(vm.interventions.len(), 1, "the parent's inputs stay listed");
    assert!(vm.kept.is_empty(), "not an ended run's");
    assert!(vm.timeline.entries.len() >= rows, "the trace stays");
    assert_eq!(vm.checkpoints.len(), 1, "the branch begins at its instant");
    let parent = vm.take_exported().expect("the parent's record");
    assert!(parent.keep_only, "kept in origin storage, not written out");
    assert!(parent.name.starts_with(&parent_id));
    assert!(
        florn_host::record::read(&parent.bytes)
            .unwrap()
            .run
            .ended
            .is_some()
    );
    vm.run();
    pump(&mut c, &mut vm);
    assert_eq!(vm.run.state, RunState::Ended);
}

/// RFC 009 rules 14, 16 and 17 through the view model: swapping asked for is said with the
/// counts; the files of origin storage are listed with an eviction as a notice; a module
/// admitted from a file carries both hashes.
#[test]
fn p4_swapping_is_said_and_the_files_of_storage_are_listed() {
    let s = shipped::dv_triangle(100);
    let mut c = controller_with(host::options());
    let mut vm = ViewModel::new();
    open_triangle(&mut c, &mut vm);
    let bytes = s.modules().into_values().next().unwrap();
    vm.admit(bytes);
    pump(&mut c, &mut vm);
    let m = vm.admitted.last().expect("admitted").clone();
    let admitted = vm
        .admitted_hash_of(&m.source_sha256)
        .expect("both hashes")
        .to_string();
    assert_ne!(admitted, m.source_sha256);
    assert_eq!(admitted.len(), 64);
    vm.set_residency(florn_control::Residency::Swap);
    vm.new_run(Some(s.seed));
    pump(&mut c, &mut vm);
    assert_eq!(vm.status.swapping, Some((3, 3)));
    vm.set_files(
        vec![florn_ui_model::StoredFile {
            kind: "module".into(),
            name: "dv.wasm".into(),
            key: "ab".into(),
            bytes: 10,
        }],
        10,
    );
    vm.evicted("run-record", "old.florn-run");
    assert_eq!(vm.files.len(), 1);
    assert!(
        vm.notices
            .iter()
            .any(|n| n.notification.code == "storage.evicted")
    );
}

/// From 0.4 the summary carries a built-in's name and the draft keeps the built-in (PR-52). A Host
/// that does not carry it (an older one: `builtin` is `None`) leaves the draft unable to take the
/// built-in, and a draft that dropped an actor is not the scenario it was made from: its manifest need not even load, for a
/// connection names the actor that is gone. So it is told, and it is not applied (safety before
/// function); the scenario that is loaded stays and runs as it was.
#[test]
fn a_draft_that_dropped_a_built_in_is_not_applied() {
    let blackhole = shipped::all()
        .into_iter()
        .find(|s| s.scenario.name == "net-blackhole")
        .unwrap()
        .scenario;
    let mut c = controller();
    let mut vm = ViewModel::new();
    vm.connect();
    pump(&mut c, &mut vm);
    vm.open_scenario(blackhole.text(&blackhole.hashes()).into_bytes());
    pump(&mut c, &mut vm);
    for bytes in blackhole.modules().into_values() {
        vm.load_module(bytes);
    }
    pump(&mut c, &mut vm);
    let mut summary = vm.scenario.clone().expect("the scenario is loaded");
    // This Host names the built-in: the draft keeps it and can be applied.
    assert!(vm.draft.dropped.is_empty() && vm.draft.can_apply());
    // An older Host's summary has no name for it.
    for a in &mut summary.actors {
        a.builtin = None;
    }
    vm.draft = florn_ui_model::Draft::from_scenario(&summary);
    let builtin: Vec<(u32, String)> = summary
        .actors
        .iter()
        .filter(|a| a.module.is_none())
        .map(|a| (a.id, a.name.clone()))
        .collect();
    assert_eq!(builtin.len(), 1, "net-blackhole has one built-in");
    assert_eq!(vm.draft.dropped, builtin, "the draft says which it dropped");
    assert!(!vm.draft.can_apply());
    // Applying sends nothing and changes nothing: the loaded scenario is still the Host's.
    vm.load_draft();
    assert!(vm.take_outbox().is_empty(), "nothing is sent");
    assert_eq!(
        vm.scenario.as_ref().map(|s| s.sha256.clone()),
        Some(summary.sha256.clone())
    );
    // The scenario still runs as it was.
    vm.new_run(Some(1));
    pump(&mut c, &mut vm);
    advance_to(&mut c, &mut vm, 100, 50);
    assert!(vm.topology.instant >= 100, "the run advanced");
    // A new scenario starts without the loss; so does a scenario without a built-in.
    vm.draft = florn_ui_model::Draft::new("scenario");
    assert!(vm.draft.dropped.is_empty() && vm.draft.can_apply());
    let mut c2 = controller();
    let mut vm2 = ViewModel::new();
    open_triangle(&mut c2, &mut vm2);
    assert!(vm2.draft.dropped.is_empty() && vm2.draft.can_apply());
    vm2.load_draft();
    assert!(!vm2.take_outbox().is_empty(), "a whole draft is applied");
}

#[test]
fn every_domains_event_class_is_named_as_a_delivery_or_not() {
    use florn_host::domain::Domain;
    use florn_ui_model::timeline::{DELIVERIES, NOT_DELIVERIES};
    let each: [Box<dyn Domain>; 3] = [
        Box::new(florn_domain_network::NetworkDomain::new()),
        Box::new(florn_domain_circuit::CircuitDomain::new(
            florn_domain_circuit::Limits::native(),
        )),
        Box::new(florn_domain_market::MarketDomain::new(Vec::new())),
    ];
    // The domains listed here are the ones the Host is built with.
    let mut held: Vec<&str> = host::domains().others("").iter().map(|d| d.name).collect();
    let mut listed: Vec<&str> = each.iter().map(|d| d.name()).collect();
    held.sort_unstable();
    listed.sort_unstable();
    assert_eq!(held, listed);
    // The core's three, then each domain's.
    let classes = ["control", "timer", "message"]
        .into_iter()
        .chain(each.iter().flat_map(|d| d.classes()).map(|(_, name)| name));
    let mut named = 0;
    for class in classes {
        let lists =
            usize::from(DELIVERIES.contains(&class)) + usize::from(NOT_DELIVERIES.contains(&class));
        assert_eq!(lists, 1, "{class} is named in {lists} of the two lists");
        named += 1;
    }
    assert_eq!(
        named,
        DELIVERIES.len() + NOT_DELIVERIES.len(),
        "a name no domain has"
    );
}
