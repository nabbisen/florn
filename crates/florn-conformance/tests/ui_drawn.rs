//! What the workspace says, held against the run (RFC 017 rules 1, 3 and 6): the chart read off
//! its scene against the venue's bar reports, the span readings against the instant, a message's
//! row against the send it delivered, and the take-down offers against what the Host accepts. The
//! Host, the view model and the scene are the real ones.
use florn_admission::Admission;
use florn_conformance::host;
use florn_conformance::scenario::Scenario;
use florn_control::display::Record;
use florn_control::message::TraceEntry;
use florn_control::{Answer, Envelope, Message, Severity, Unit};
use florn_host::Controller;
use florn_platform::FixedPlatform;
use florn_ui_model::topology::Point;
use florn_ui_model::{Inspector, Selection, ViewModel};
use florn_ui_scene::{Item, Scene};

mod market_kit;
use market_kit::*;

type C = Controller<florn_engine_wasmtime::WasmtimeEngine>;

const SPAN: u64 = 1_000;
const END: u64 = 20 * SPAN;

/// A market of one flow at the price step given; a gap of `gap` ns between its orders.
fn scenario(step: &'static str, gap: u64) -> Scenario {
    let mut m = market(vec![shipped(
        "taker",
        "t0",
        100,
        "period = \"700ns\"\nsize = 1\n",
    )]);
    m.flow = true;
    m.flow_config = format!("mean-gap = \"{gap}ns\"\n");
    m.bar_span = SPAN;
    m.end = END;
    m.step = step;
    m.scenario()
}

/// A flow alone that trades rarely, so that spans pass with no trade.
fn sparse() -> Scenario {
    let mut m = market(Vec::new());
    m.flow = true;
    m.flow_config = "mean-gap = \"900ns\"\nmarket-orders-per-thousand = 300\n".to_string();
    m.bar_span = SPAN;
    m.end = END;
    m.scenario()
}

/// Deliver the model's messages; what the Host replied.
fn pump(c: &mut C, vm: &mut ViewModel) -> Vec<Message> {
    let mut replies = Vec::new();
    for _ in 0..100_000 {
        let out = vm.take_outbox();
        if out.is_empty() {
            return replies;
        }
        for m in out {
            for reply in c.handle(Envelope::new(m)) {
                vm.apply(&reply);
                replies.push(reply);
            }
            let batch: Vec<Record> = c.take_display();
            if !batch.is_empty() {
                vm.display(&batch);
            }
        }
    }
    panic!("the model's messages do not end");
}

/// The scenario open in a model over a Host, before any run.
fn opened(text: Vec<u8>, modules: Vec<Vec<u8>>) -> (C, ViewModel) {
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
    vm.open_scenario(text);
    pump(&mut c, &mut vm);
    for bytes in modules {
        vm.load_module(bytes);
    }
    pump(&mut c, &mut vm);
    (c, vm)
}

fn opened_market(s: &Scenario) -> (C, ViewModel) {
    opened(
        s.text(&s.hashes()).into_bytes(),
        s.modules().into_values().collect(),
    )
}

/// A shipped scenario file with the shipped modules, before any run.
fn opened_file(name: &str) -> (C, ViewModel) {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenarios");
    let text = std::fs::read(format!("{root}/{name}")).expect("the scenario");
    let modules = std::fs::read_dir(format!("{root}/modules"))
        .expect("the modules")
        .map(|e| e.expect("an entry").path())
        .filter(|p| p.extension().is_some_and(|x| x == "wasm"))
        .filter(|p| {
            let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
            String::from_utf8_lossy(&text).contains(&format!("[modules.{stem}]"))
        })
        .map(|p| std::fs::read(p).expect("a module"))
        .collect();
    opened(text, modules)
}

fn run_to(c: &mut C, vm: &mut ViewModel, tick: u64) -> Vec<Message> {
    vm.step(Unit::ToTick(tick));
    let mut replies = pump(c, vm);
    replies.extend(pump(c, vm));
    replies
}

fn chart(vm: &mut ViewModel) -> Scene {
    vm.plots.viewport.size = Point {
        x: 1_200.0,
        y: 500.0,
    };
    vm.plots.viewport.follow = true;
    vm.fit_plots();
    florn_ui_scene::candles::market(vm)
}

fn flat(items: &[Item]) -> Vec<&Item> {
    items
        .iter()
        .flat_map(|i| match i {
            Item::Clip { items, .. } => flat(items),
            other => vec![other],
        })
        .collect()
}

/// The vertical stroke in the middle of the span that starts at `start`: its top and bottom.
fn wick(scene: &Scene, vm: &ViewModel, start: u64) -> Option<(f32, f32)> {
    let vp = vm.plots.viewport;
    let middle = (vp.x_of(start) + vp.x_of(start + SPAN)) / 2.0;
    flat(&scene.items).into_iter().find_map(|i| match i {
        Item::Lines { segments, stroke } if !stroke.dashed => segments
            .iter()
            .find(|s| s[0] == s[2] && (s[0] - middle).abs() < 0.5)
            .map(|s| (s[1].min(s[3]), s[1].max(s[3]))),
        _ => None,
    })
}

#[test]
fn the_drawn_chart_says_what_the_venue_reported_for_three_price_steps() {
    for (step, value) in [("5CR", 5.0), ("0.05CR", 0.05), ("0.25CR", 0.25)] {
        let s = scenario(step, 150);
        let (mut c, mut vm) = opened_market(&s);
        vm.new_run(Some(s.seed));
        pump(&mut c, &mut vm);
        run_to(&mut c, &mut vm, END);
        let reported = bars(&host::run(&s));
        assert!(reported.len() > 10, "{step}: {}", reported.len());
        let scene = chart(&mut vm);
        let in_progress = vm
            .market()
            .expect("a market")
            .bars
            .iter()
            .filter(|b| b.in_progress)
            .count();
        assert_eq!(
            scene.description.series,
            reported.len() + in_progress,
            "{step}: every bar is in the window"
        );
        // Every bar the venue reported is drawn, the first and the last with them.
        for (_, b) in &reported {
            assert!(
                wick(&scene, &vm, b[0]).is_some(),
                "{step}: the bar at {}",
                b[0]
            );
        }
        // The axis, read off a drawn bar whose high and low the trace gives.
        let (_, b) = reported
            .iter()
            .max_by_key(|(_, b)| b[2] - b[3])
            .expect("a bar");
        let (high, low) = (b[2] as f32, b[3] as f32);
        assert!(high > low, "{step}: a bar with a range");
        let (y_high, y_low) = wick(&scene, &vm, b[0]).expect("its wick");
        let axis = flat(&scene.items)
            .into_iter()
            .find_map(|i| match i {
                Item::Axis(a) if !a.horizontal && a.unit == "CR" => Some(a),
                _ => None,
            })
            .expect("the price axis");
        assert!(axis.ticks.len() >= 2 && axis.texts.len() == axis.ticks.len());
        for ((offset, _), text) in axis.ticks.iter().zip(&axis.texts) {
            let y = axis.origin.y - offset;
            let steps = low + (y_low - y) / (y_low - y_high) * (high - low);
            let said: f64 = text.parse().expect("an amount");
            assert!(
                (said - f64::from(steps.round()) * value).abs() < 1e-9,
                "{step}: the tick at {steps} steps says {text}"
            );
        }
    }
}

/// The ticks the cursor is put at, the boundaries with them.
fn cursor_ticks() -> impl Iterator<Item = u64> {
    (0..=END).step_by(250)
}

#[test]
fn no_trade_is_said_only_of_a_span_that_has_ended_with_none() {
    let s = sparse();
    let reported = bars(&host::run(&s));
    let traded = |from: u64| reported.iter().any(|(_, b)| b[0] == from);
    assert!(
        (0..END / SPAN - 1).any(|k| !traded(k * SPAN)),
        "the flow leaves a span without a trade"
    );
    let (mut c, mut vm) = opened_market(&s);
    // Before a run nothing is said of any span.
    for at in cursor_ticks() {
        assert_eq!(vm.market().expect("a market").reading(at), None, "at {at}");
    }
    assert!(words(&chart(&mut vm)).is_empty(), "before a run");
    vm.new_run(Some(s.seed));
    pump(&mut c, &mut vm);
    let mut no_trade = 0;
    for now in [500, 1_000, 4_321, 7_000, 12_999, END] {
        run_to(&mut c, &mut vm, now);
        let now = vm.run.now.expect("an instant").tick;
        let m = vm.market().expect("a market");
        for at in cursor_ticks() {
            let r = m.reading(at);
            if at > now {
                assert_eq!(r, None, "after the instant {now}: {at}");
                continue;
            }
            let r = r.expect("a reading");
            if r.bar.is_some() {
                continue;
            }
            if r.pending {
                assert!(r.to > now || r.to >= END, "{r:?} at {now}");
            } else {
                no_trade += 1;
                assert!(r.to <= now && r.to < END, "not ended at {now}: {r:?}");
                assert!(!traded(r.from), "it traded: {r:?}");
            }
        }
        // The span in progress says so on the chart, at its place.
        let scene = chart(&mut vm);
        let said = words(&scene);
        let [(at, _)] = said[..] else {
            panic!("one label at {now}: {said:?}")
        };
        let from = now.min(END - 1) / SPAN * SPAN;
        let vp = vm.plots.viewport;
        assert!(
            at.x >= vp.x_of(from) - 40.0 && at.x <= vp.x_of(from + SPAN) + 40.0,
            "at {now}: {} for the span at {from}",
            at.x
        );
    }
    assert!(no_trade > 0, "the check saw a span with no trade");
}

fn words(scene: &Scene) -> Vec<(Point, &'static str)> {
    flat(&scene.items)
        .into_iter()
        .filter_map(|i| match i {
            Item::Words { words, .. } => Some(words.clone()),
            _ => None,
        })
        .flatten()
        .collect()
}

/// Every row that an actor's message caused shows that message: the send its sender made under the
/// number the trace gives the arrival. `trace` is every record of the run, as the Host answered.
fn rows_show_their_messages(vm: &mut ViewModel, trace: &[TraceEntry], what: &str) {
    let mut sent = std::collections::BTreeMap::new();
    let mut arrivals = 0;
    for (i, row) in vm.timeline.entries.clone().into_iter().enumerate() {
        let Some(record) = row.record else { continue };
        let TraceEntry::Handled {
            origin,
            seq,
            target,
            sends,
            ..
        } = &trace[record as usize]
        else {
            continue;
        };
        if let Some(digest) = sent.get(&(*origin, *seq)) {
            arrivals += 1;
            vm.select(Selection::Message { entry: i, send: 0 });
            let Inspector::Message(m) = &vm.inspector else {
                panic!("{what}: row {i} opens no message")
            };
            assert_eq!(
                (m.origin, &m.send.digest),
                (*origin, digest),
                "{what}: row {i} from {origin} to {target}"
            );
        }
        for s in sends {
            sent.insert((*target, s.seq), s.digest.clone());
        }
    }
    assert!(arrivals > 20, "{what}: {arrivals}");
}

/// The run's records, from the windows the Host answered.
fn records(replies: &[Message]) -> Vec<TraceEntry> {
    replies
        .iter()
        .filter_map(|m| match m {
            Message::Answer(Answer::TraceWindow(e)) => Some(e.clone()),
            _ => None,
        })
        .flatten()
        .collect()
}

#[test]
fn a_message_row_shows_the_message_it_delivered() {
    let s = scenario("0.01CR", 150);
    let (mut c, mut vm) = opened_market(&s);
    vm.new_run(Some(s.seed));
    let mut replies = pump(&mut c, &mut vm);
    replies.extend(run_to(&mut c, &mut vm, 3 * SPAN));
    rows_show_their_messages(&mut vm, &records(&replies), "market");
    let (mut c, mut vm) = opened_file("ospf-lab.toml");
    vm.new_run(Some(1));
    let mut replies = pump(&mut c, &mut vm);
    // Three seconds of its time (the tick is a nanosecond): hellos, adjacencies and floods.
    replies.extend(run_to(&mut c, &mut vm, 3_000_000_000));
    rows_show_their_messages(&mut vm, &records(&replies), "ospf-lab");
}

/// Whether the Host refused what the model just asked.
fn refused(c: &mut C, vm: &mut ViewModel) -> bool {
    pump(c, vm)
        .iter()
        .any(|m| matches!(m, Message::Notification(n) if n.severity == Severity::Error))
}

#[test]
fn take_down_is_offered_where_the_host_takes_it_and_nowhere_else() {
    let market_run = {
        let s = scenario("0.01CR", 150);
        let (c, mut vm) = opened_market(&s);
        vm.new_run(Some(s.seed));
        ("market", c, vm)
    };
    let file = |name: &'static str| {
        let (c, mut vm) = opened_file(name);
        vm.new_run(Some(1));
        (name, c, vm)
    };
    let mut offered = 0;
    let mut withheld = 0;
    for (what, mut c, mut vm) in [market_run, file("ospf-lab.toml"), file("cps-link.toml")] {
        pump(&mut c, &mut vm);
        let s = vm.scenario.clone().expect("a scenario");
        let elements = s
            .actors
            .iter()
            .map(|a| Selection::Actor(a.id))
            .chain(s.connections.iter().map(|c| Selection::Connection(c.id)));
        for e in elements {
            let offers = vm.offers_down(e);
            match e {
                Selection::Actor(id) => vm.set_node(id, false),
                Selection::Connection(id) => vm.set_link(id, false),
                _ => unreachable!(),
            }
            assert_eq!(offers, !refused(&mut c, &mut vm), "{what}: {e:?}");
            if offers {
                offered += 1;
            } else {
                withheld += 1;
            }
        }
    }
    assert!(offered > 0 && withheld > 0, "{offered} {withheld}");
}

#[test]
fn before_the_first_run_no_actor_is_said_to_have_faulted() {
    for name in ["ospf-lab.toml", "market-lab.toml"] {
        let (mut c, mut vm) = opened_file(name);
        let actors = vm.scenario.as_ref().expect("a scenario").actors.clone();
        for a in actors {
            vm.select(Selection::Actor(a.id));
            pump(&mut c, &mut vm);
            let Inspector::Actor(shown) = &vm.inspector else {
                panic!("{name}: {} has no inspector", a.name)
            };
            assert!(shown.alive, "{name}: {}", a.name);
        }
    }
}
