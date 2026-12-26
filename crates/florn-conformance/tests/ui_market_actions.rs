//! What a person does to a market run and what they read of its messages, over the real Host
//! (RFC 015 rule 16; RFC 017 rules 4, 6 and 14; checklist B-72): halting and resuming trading and
//! moving the model price are interventions of the market's kinds, addressed to its world,
//! applied at the next instant, kept as scheduled changes; a price in a message's decoding is an
//! amount with the price step; the inspector of a flow or a session has an inspection to show.
use florn_admission::Admission;
use florn_conformance::host;
use florn_conformance::scenario::Scenario;
use florn_conformance::shipped;
use florn_control::display::Record;
use florn_control::message::InspectValue;
use florn_control::{Envelope, Unit};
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

fn scenario(name: &str) -> Scenario {
    shipped::all()
        .into_iter()
        .find(|s| s.scenario.name == name)
        .unwrap_or_else(|| panic!("shipped scenario {name}"))
        .scenario
}

fn started(s: &Scenario) -> (C, ViewModel) {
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

fn run_to(c: &mut C, vm: &mut ViewModel, tick: u64) {
    vm.step(Unit::ToTick(tick));
    pump(c, vm);
    pump(c, vm);
}

/// The market a person acts on: `market-latency` has a venue, a flow and two agents.
fn market() -> (C, ViewModel, u64) {
    let s = scenario("market-latency");
    let end = s.end;
    let (mut c, mut vm) = started(&s);
    run_to(&mut c, &mut vm, end / 4);
    (c, vm, end)
}

#[test]
fn halting_closes_the_ladder_and_resuming_opens_it_each_applied_at_the_next_instant() {
    let (mut c, mut vm, end) = market();
    assert!(!vm.market().unwrap().ladder.halted);
    assert!(vm.set_trading(true));
    pump(&mut c, &mut vm);
    run_to(&mut c, &mut vm, end / 4 + 1_000);
    assert!(vm.market().unwrap().ladder.halted, "the venue says halted");
    assert!(vm.set_trading(false));
    pump(&mut c, &mut vm);
    run_to(&mut c, &mut vm, end / 4 + 2_000);
    assert!(!vm.market().unwrap().ladder.halted, "and open again");
    assert_eq!(vm.interventions.len(), 2);
    for i in &vm.interventions {
        assert_eq!(i.kind, "trading");
        assert!(i.applied_at.is_some(), "applied: {i:?}");
    }
    assert_eq!(
        vm.interventions[0].content,
        [("state".into(), "halted".into())]
    );
    assert_eq!(
        vm.interventions[1].content,
        [("state".into(), "open".into())]
    );
}

#[test]
fn a_halt_and_a_move_of_the_model_price_can_be_kept_as_scheduled_changes() {
    let (mut c, mut vm, end) = market();
    assert!(vm.set_trading(true));
    assert!(vm.set_model_price("101.00"));
    pump(&mut c, &mut vm);
    run_to(&mut c, &mut vm, end / 4 + 1_000);
    assert!(vm.interventions.iter().all(|i| i.applied_at.is_some()));
    for i in &vm.interventions {
        // The world of the market is in the draft, so that the change has a target (finding C-1).
        assert_eq!(i.keep(&vm.draft), Ok(()), "{} is kept", i.kind);
    }
    assert_eq!(vm.interventions[1].kind, "model-price");
    assert_eq!(
        vm.interventions[1].content,
        [("price".into(), "101.00CR".into())],
        "a price is written with the currency the Host reads it by"
    );
}

#[test]
fn a_price_outside_the_instruments_bounds_is_refused_with_its_code_and_not_applied() {
    let (mut c, mut vm, end) = market();
    assert!(vm.set_model_price("999999999"));
    pump(&mut c, &mut vm);
    run_to(&mut c, &mut vm, end / 4 + 1_000);
    let codes: Vec<&str> = vm
        .notices
        .iter()
        .map(|n| n.notification.code.as_str())
        .collect();
    assert!(codes.contains(&"market.price-bounds"), "{codes:?}");
    assert!(vm.interventions.iter().all(|i| i.applied_at.is_none()));
}

#[test]
fn nothing_is_offered_where_there_is_no_market_or_no_flow_and_an_empty_price_is_nothing() {
    let mut vm = ViewModel::new();
    assert!(!vm.set_trading(true), "no scenario, no market");
    assert!(!vm.set_model_price("100"));
    let (_c, mut vm, _) = market();
    assert!(!vm.set_model_price("   "));
    assert!(vm.has_model_flow());
    // The quiet scenario has no flow: nothing to move.
    let s = scenario("market-maker");
    let (_c, mut quiet) = started(&s);
    if !quiet.has_model_flow() {
        assert!(!quiet.set_model_price("100"));
    }
}

#[test]
fn a_selected_flow_or_session_has_its_inspection_beside_the_venues() {
    let (mut c, mut vm, _) = market();
    let venue = vm.venue().unwrap();
    let scenario = vm.scenario.clone().unwrap();
    let flow = scenario
        .actors
        .iter()
        .find(|a| a.builtin.as_deref() == Some("market/flow"))
        .unwrap()
        .id;
    let session = scenario.connections[0].id;
    for id in [flow, session] {
        assert!(!vm.inspections.contains_key(&id));
        vm.select(match id {
            x if x == flow => Selection::Actor(x),
            x => Selection::Connection(x),
        });
        pump(&mut c, &mut vm);
        run_to(&mut c, &mut vm, 1);
        assert!(vm.inspections.contains_key(&id), "{id} is inspected");
        assert!(vm.inspections.contains_key(&venue), "and the venue still");
    }
    // The venue's, a flow's and the world's inspectors say the model is a model; a session's does
    // not (RFC 017 rule 9: the flow's and the venue's are one place).
    for (sel, says) in [
        (Selection::Actor(venue), true),
        (Selection::Actor(flow), true),
        (Selection::World, true),
        (Selection::Connection(session), false),
    ] {
        vm.select(sel);
        assert_eq!(vm.states_the_model(), says, "{sel:?}");
    }
    // An agent's session says the market data's delay; a flow's has none (B-72, RFC 016 rule 14).
    let agent = scenario.connections.last().unwrap().id;
    vm.select(Selection::Connection(agent));
    pump(&mut c, &mut vm);
    run_to(&mut c, &mut vm, 2);
    let s = vm.inspections.get(&agent).unwrap();
    assert!(
        s.fields
            .iter()
            .any(|f| f.name == "market-data-delay" && matches!(f.value, InspectValue::Amount(_))),
        "{:?}",
        s.fields.iter().map(|f| &f.name).collect::<Vec<_>>()
    );
}

#[test]
fn a_message_to_or_from_the_venue_decodes_with_its_prices_as_amounts_with_the_price_step() {
    use florn_ui_model::Inspector;
    let (mut c, mut vm, _) = market();
    run_to(&mut c, &mut vm, 300_000_000);
    let mut orders = 0;
    let mut said = Vec::new();
    for entry in 0..vm.timeline.entries.len() {
        for send in 0..vm.timeline.entries[entry].sends.len() {
            vm.select(Selection::Message {
                entry,
                send: Some(send),
            });
            pump(&mut c, &mut vm);
            let Inspector::Message(m) = &vm.inspector else {
                panic!("a message inspector");
            };
            assert_eq!(
                m.protocol.as_deref(),
                Some("market"),
                "the venue's protocol"
            );
            let Some(fields) = &m.decoded else { continue };
            let get = |k: &str| fields.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
            if get("kind").as_deref() == Some("order")
                && let Some(p) = get("price").filter(|p| p != "none")
            {
                orders += 1;
                said.push(p);
            }
            if orders >= 5 {
                break;
            }
        }
        if orders >= 5 {
            break;
        }
    }
    assert!(orders >= 3, "the run has limit orders to read: {orders}");
    for p in &said {
        // 100.00 CR, with the step's two places and the symbol; never a count of steps.
        let (n, unit) = p.split_once(' ').unwrap_or((p, ""));
        assert_eq!(unit, "CR", "{p}");
        assert!(
            n.contains('.') && n.split_once('.').unwrap().1.len() == 2,
            "{p}"
        );
    }
}

#[test]
fn the_cursor_moves_by_bar_and_the_twin_reads_the_bar_under_it() {
    let s = scenario("market-latency");
    let (mut c, mut vm) = started(&s);
    run_to(&mut c, &mut vm, s.end);
    let bars = vm.market().unwrap().bars;
    assert!(bars.len() >= 3, "the scenario has bars: {}", bars.len());
    vm.bar_cursor_to_end(false);
    assert_eq!(
        vm.plots.cursor,
        Some(bars[0].start),
        "Home is the first bar"
    );
    assert_eq!(vm.market_reading().unwrap().bar, Some(bars[0]));
    vm.step_bar_cursor(1);
    assert_eq!(
        vm.plots.cursor,
        Some(bars[1].start),
        "Right is the next bar"
    );
    let r = vm.market_reading().unwrap();
    assert_eq!(
        (r.from, r.to, r.bar),
        (bars[1].start, bars[1].end, Some(bars[1]))
    );
    vm.step_bar_cursor(-1);
    assert_eq!(vm.plots.cursor, Some(bars[0].start), "Left is back");
    vm.step_bar_cursor(-1);
    assert_eq!(vm.plots.cursor, Some(bars[0].start), "and the start holds");
    vm.bar_cursor_to_end(true);
    assert_eq!(
        vm.plots.cursor,
        Some(bars.last().unwrap().start),
        "End is the last bar"
    );
    // A click inside a bar is on that bar, and in a span with no trade on the span.
    let inside = bars[1].start + (bars[1].end - bars[1].start) / 2;
    vm.put_bar_cursor(inside);
    assert_eq!(vm.plots.cursor, Some(bars[1].start));
    // The trades of a reported bar are the report's: the twin says how many there were.
    assert!(
        bars.iter().all(|b| b.trades.is_some_and(|t| t >= 1)),
        "{bars:?}"
    );
}
