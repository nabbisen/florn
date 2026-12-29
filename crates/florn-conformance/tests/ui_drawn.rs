//! What the workspace says, held against the run (RFC 017 rules 1, 3 and 6): the chart read off
//! its scene against the venue's bar reports, the span readings against the instant, a message's
//! row against the send it delivered, and the take-down offers against what the Host accepts. The
//! Host, the view model and the scene are the real ones.
use florn_admission::Admission;
use florn_conformance::host;
use florn_conformance::scenario::Scenario;
use florn_control::display::Record;
use florn_control::message::{RunState, TraceEntry};
use florn_control::{Answer, Envelope, ExportKind, Message, Query, Severity, Unit};
use florn_host::Controller;
use florn_platform::FixedPlatform;
use florn_ui_model::inspector::MessageInspector;
use florn_ui_model::market::bars::Bar;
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
        // A tick the last price's label would cross has no number of its own.
        let written = || {
            axis.ticks
                .iter()
                .zip(&axis.texts)
                .filter(|(_, t)| !t.is_empty())
        };
        assert!(written().count() >= 2, "{step}: {:?}", axis.texts);
        for ((offset, _), text) in written() {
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

/// Selects a message of a timeline row and gives the inspector.
fn message(vm: &mut ViewModel, entry: usize, send: Option<usize>) -> MessageInspector {
    vm.select(Selection::Message { entry, send });
    let Inspector::Message(m) = &vm.inspector else {
        panic!("row {entry} opens no message at {send:?}")
    };
    m.clone()
}

/// Every row that an actor's message caused shows that message: the send its sender made under the
/// number the trace gives the arrival, at the instant it was made. Every row lists what its own
/// activation sent, each openable. `trace` is every record of the run, as the Host answered.
fn rows_show_their_messages(vm: &mut ViewModel, trace: &[TraceEntry], what: &str) {
    let mut sent = std::collections::BTreeMap::new();
    let (mut arrivals, mut own) = (0, 0);
    for (i, row) in vm.timeline.entries.clone().into_iter().enumerate() {
        let Some(record) = row.record else { continue };
        let TraceEntry::Handled {
            at,
            origin,
            seq,
            target,
            sends,
            ..
        } = &trace[record as usize]
        else {
            continue;
        };
        let from = sent.get(&(*origin, *seq)).cloned();
        assert_eq!(
            vm.timeline.is_arrival(&row),
            from.is_some(),
            "{what}: whether row {i} from {origin} to {target} is an arrival"
        );
        // By its class alone, for the row whose send a history does not hold.
        let mut bare = row.clone();
        bare.delivered = None;
        assert_eq!(
            vm.timeline.is_arrival(&bare),
            from.is_some(),
            "{what}: the class of row {i} from {origin} to {target}"
        );
        if let Some((digest, when)) = from {
            arrivals += 1;
            let m = message(vm, i, None);
            assert_eq!(
                (m.origin, m.send.map(|s| s.digest), m.at, m.sends.len()),
                (*origin, Some(digest), when, sends.len()),
                "{what}: row {i} from {origin} to {target}"
            );
        }
        for (n, s) in sends.iter().enumerate() {
            own += 1;
            let m = message(vm, i, Some(n));
            assert_eq!(
                (m.origin, m.send.map(|s| s.digest), m.at),
                (*target, Some(s.digest.clone()), *at),
                "{what}: send {n} of row {i}"
            );
            sent.insert((*target, s.seq), (s.digest.clone(), *at));
        }
    }
    assert!(arrivals > 20 && own > 20, "{what}: {arrivals} {own}");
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
    // The core's own messages.
    let (mut c, mut vm) = opened_file("echo-pair.toml");
    vm.new_run(Some(1));
    let mut replies = pump(&mut c, &mut vm);
    replies.extend(run_to(&mut c, &mut vm, 100));
    rows_show_their_messages(&mut vm, &records(&replies), "echo-pair");
}

/// `net-loss` whose receiver answers every frame, so that arrivals send and some of what they
/// send is lost.
fn lossy_echo() -> (C, ViewModel) {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenarios");
    let text = std::fs::read_to_string(format!("{root}/net-loss.toml")).expect("the scenario");
    let echoing = text.replace(
        "[actors.config]\necho = false\n",
        "[actors.config]\necho = true\n",
    );
    assert_ne!(echoing, text);
    // Frames take a while, so that some are on their way at any instant.
    let echoing = echoing.replace("loss = 0.1\n", "loss = 0.1\ndelay = \"20ns\"\n");
    let module = std::fs::read(format!("{root}/modules/net_echo.wasm")).expect("the module");
    opened(echoing.into_bytes(), vec![module])
}

#[test]
fn a_lost_message_is_opened_from_the_arrival_row_that_sent_it() {
    let (mut c, mut vm) = lossy_echo();
    vm.new_run(Some(1));
    let mut replies = pump(&mut c, &mut vm);
    replies.extend(run_to(&mut c, &mut vm, 2_000));
    let trace = records(&replies);
    // The frames of `a2`'s that `a1` handled: what is not among them was lost.
    let arrived: std::collections::BTreeSet<u64> = trace
        .iter()
        .filter_map(|t| match t {
            TraceEntry::Handled {
                origin: 2,
                seq,
                target: 1,
                ..
            } => Some(*seq),
            _ => None,
        })
        .collect();
    let mut opened = 0;
    for (i, row) in vm.timeline.entries.clone().into_iter().enumerate() {
        if row.target != 2 || !vm.timeline.is_arrival(&row) {
            continue;
        }
        // Long enough before the run stopped that it would have arrived.
        if row.at.tick > 1_500 {
            continue;
        }
        for (n, s) in row.sends.iter().enumerate() {
            if arrived.contains(&s.seq) {
                continue;
            }
            let own = message(&mut vm, i, None);
            assert_eq!(
                own.origin, 1,
                "the row's own message is the one that arrived"
            );
            assert!(own.sends.contains(s), "the lost message is listed");
            let m = message(&mut vm, i, Some(n));
            assert_eq!((m.origin, m.send.as_ref()), (2, Some(s)));
            opened += 1;
        }
    }
    assert!(opened > 5, "{opened}");
}

#[test]
fn an_arrival_of_a_message_sent_before_the_checkpoint_says_so() {
    let (mut c, mut vm) = lossy_echo();
    vm.new_run(Some(1));
    pump(&mut c, &mut vm);
    run_to(&mut c, &mut vm, 2_000);
    vm.take_checkpoint();
    pump(&mut c, &mut vm);
    vm.preview_export(ExportKind::Checkpoint {
        index: vm.checkpoints.len() as u32 - 1,
    });
    pump(&mut c, &mut vm);
    vm.confirm_pending_export();
    pump(&mut c, &mut vm);
    let file = vm.take_exported().expect("the checkpoint file");
    let (mut c, mut vm) = lossy_echo();
    vm.load_checkpoint(file.bytes);
    pump(&mut c, &mut vm);
    run_to(&mut c, &mut vm, 2_400);
    let (mut unknown, mut sending) = (0, 0);
    for (i, row) in vm.timeline.entries.clone().into_iter().enumerate() {
        if !vm.timeline.is_arrival(&row) || row.delivered.is_some() {
            continue;
        }
        let m = message(&mut vm, i, None);
        assert_eq!(
            (m.arrival, m.send, m.pending),
            (true, None, false),
            "row {i}"
        );
        assert_eq!(m.sends, row.sends, "row {i}");
        unknown += 1;
        if !row.sends.is_empty() {
            sending += 1;
        }
    }
    assert!(unknown > 0 && sending > 0, "{unknown} {sending}");
}

/// Whether the Host refused what the model just asked.
fn refused(c: &mut C, vm: &mut ViewModel) -> bool {
    pump(c, vm)
        .iter()
        .any(|m| matches!(m, Message::Notification(n) if n.severity == Severity::Error))
}

#[test]
fn a_trace_window_the_host_has_nothing_for_is_not_asked_again_at_once() {
    let (mut c, mut vm) = lossy_echo();
    vm.new_run(Some(1));
    pump(&mut c, &mut vm);
    vm.step(Unit::ToTick(500));
    let mut asked = 0;
    for _ in 0..20 {
        for m in vm.take_outbox() {
            if matches!(m, Message::Query(Query::TraceWindow { .. })) {
                asked += 1;
                vm.apply(&Message::Answer(Answer::TraceWindow(Vec::new())));
                continue;
            }
            for reply in c.handle(Envelope::new(m)) {
                vm.apply(&reply);
            }
        }
    }
    assert!((1..=3).contains(&asked), "{asked}");
    assert!(vm.take_outbox().is_empty());
}

/// Over every scenario that is shipped, so that a built-in the view model's rule misses fails here.
#[test]
fn take_down_is_offered_where_the_host_takes_it_and_nowhere_else() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenarios");
    let mut names: Vec<String> = std::fs::read_dir(root)
        .expect("the scenarios")
        .map(|e| {
            e.expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .filter(|n| n.ends_with(".toml") && n != "digests.toml")
        .collect();
    names.sort();
    assert!(names.len() > 40, "{}", names.len());
    let mut offered = 0;
    let mut withheld = 0;
    for what in &names {
        let (mut c, mut vm) = opened_file(what);
        vm.new_run(Some(1));
        pump(&mut c, &mut vm);
        assert_eq!(vm.run.state, RunState::Paused, "{what}");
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

/// A second in the ticks of a market whose tick is 1 ns.
const SEC: u64 = 1_000_000_000;

/// A market of one flow with bars of one second, for 400 s: a run that is long against the
/// window the plots start with.
fn seconds() -> Scenario {
    let mut m = market(Vec::new());
    m.flow = true;
    m.flow_config = "mean-gap = \"200000000ns\"\nmarket-orders-per-thousand = 300\n".to_string();
    m.bar_span = SEC;
    m.end = 400 * SEC;
    m.scenario()
}

/// Whether the chart draws a wick for the bar of one second that starts at `start`: at its own
/// middle, to the pixel, or, where a candle holds several bars, within that candle's column.
fn second_drawn(scene: &Scene, vm: &ViewModel, start: u64) -> bool {
    let vp = vm.plots.viewport;
    let second = vp.x_of(start + SEC) - vp.x_of(start);
    let reach = if second >= 8.0 {
        1.0
    } else {
        // A column is 8 pixels or a little more.
        2.0 * 8.0
    };
    let middle = (vp.x_of(start) + vp.x_of(start + SEC)) / 2.0;
    flat(&scene.items).into_iter().any(|i| match i {
        Item::Lines { segments, stroke } if !stroke.dashed => segments
            .iter()
            .any(|s| s[0] == s[2] && (s[0] - middle).abs() <= reach),
        _ => false,
    })
}

/// The starts of the bars reported by the instant `at` that begin in the window, and whether
/// the chart draws each.
fn drawn_in_window(vm: &ViewModel, reported: &[(u64, [u64; 7])], at: u64) -> Vec<u64> {
    let scene = florn_ui_scene::candles::market(vm);
    let from = vm.plots.viewport.from;
    let held: Vec<u64> = reported
        .iter()
        .filter(|(tick, b)| *tick < at && b[0] >= from)
        .map(|(_, b)| b[0])
        .collect();
    for start in &held {
        assert!(
            second_drawn(&scene, vm, *start),
            "at {at}: the bar at {start} is not drawn"
        );
    }
    held
}

#[test]
fn while_the_run_advances_the_chart_holds_its_latest_bars_and_fit_shows_the_whole_run() {
    let s = seconds();
    let reported = bars(&host::run(&s));
    assert!(reported.len() > 300, "{}", reported.len());
    let first = reported[0].1[0];
    let by = |at: u64| reported.iter().filter(|(tick, _)| *tick < at).count();
    let (mut c, mut vm) = opened_market(&s);
    // The size the shell gives the canvas, before any run: the axis is in bars already.
    vm.plots.viewport.size = Point {
        x: 1_200.0,
        y: 500.0,
    };
    vm.refollow();
    assert!(
        vm.plots.viewport.span >= 100 * SEC,
        "{:?}",
        vm.plots.viewport
    );
    vm.new_run(Some(s.seed));
    pump(&mut c, &mut vm);

    // Nothing is asked for: the window follows. It ends with the span in progress, once the run
    // is long enough to fill it.
    for at in [3 * SEC + SEC / 2, 151 * SEC + SEC / 3, 300 * SEC + SEC / 5] {
        run_to(&mut c, &mut vm, at);
        let end = ((at / SEC + 1) * SEC).max(vm.plots.viewport.span);
        assert_eq!(vm.plots.viewport.to(), end - 1, "at {at}");
        let held = drawn_in_window(&vm, &reported, at);
        assert!(held.len() >= by(at).min(100), "at {at}: {}", held.len());
        assert_eq!(held.last(), reported[..by(at)].last().map(|(_, b)| &b[0]));
    }
    assert!(vm.plots.viewport.from > 100 * SEC, "not the whole run");

    // Fit: the whole run, and the whole of it as it goes on.
    vm.fit_whole();
    assert_eq!(
        drawn_in_window(&vm, &reported, 300 * SEC + SEC / 5).first(),
        Some(&first)
    );
    run_to(&mut c, &mut vm, 350 * SEC);
    let held = drawn_in_window(&vm, &reported, 350 * SEC);
    assert_eq!(held.len(), by(350 * SEC), "every bar so far");

    // "Follow the run": the latest again.
    vm.follow_latest();
    assert!(vm.plots.viewport.from > 100 * SEC);
    drawn_in_window(&vm, &reported, 350 * SEC);

    // A zoom releases the window, which then stays as the run goes on.
    let [x, _, w, _] = vm.plots.viewport.area();
    vm.plots.viewport.zoom_at(x + w / 2.0, 2.0);
    let kept = (vm.plots.viewport.from, vm.plots.viewport.span);
    run_to(&mut c, &mut vm, 370 * SEC);
    assert_eq!((vm.plots.viewport.from, vm.plots.viewport.span), kept);

    // Followed again, a run that ends is shown whole.
    vm.follow_latest();
    run_to(&mut c, &mut vm, s.end);
    let held = drawn_in_window(&vm, &reported, s.end + 1);
    assert_eq!(held.len(), reported.len(), "the whole run");
    // A display batch of an earlier instant read late does not move the window back.
    vm.follow_latest();
    let whole = (vm.plots.viewport.from, vm.plots.viewport.span);
    let mut late = c.take_display();
    for r in &mut late {
        if let Record::Instant { tick, .. } = r {
            *tick = s.end / 2;
        }
    }
    vm.display(&late);
    assert_eq!((vm.plots.viewport.from, vm.plots.viewport.span), whole);
}

#[test]
fn a_span_before_the_checkpoint_a_run_came_from_is_not_held_and_not_a_span_with_no_trade() {
    let s = seconds();
    let reported = bars(&host::run(&s));
    let (mut c, mut vm) = opened_market(&s);
    vm.new_run(Some(s.seed));
    pump(&mut c, &mut vm);
    let taken = 100 * SEC + SEC / 2;
    run_to(&mut c, &mut vm, taken);
    vm.take_checkpoint();
    pump(&mut c, &mut vm);
    vm.preview_export(ExportKind::Checkpoint {
        index: vm.checkpoints.len() as u32 - 1,
    });
    pump(&mut c, &mut vm);
    vm.confirm_pending_export();
    pump(&mut c, &mut vm);
    let file = vm.take_exported().expect("the checkpoint file");
    let (mut c, mut vm) = opened_market(&s);
    vm.plots.viewport.size = Point {
        x: 1_200.0,
        y: 500.0,
    };
    vm.load_checkpoint(file.bytes);
    pump(&mut c, &mut vm);
    run_to(&mut c, &mut vm, 150 * SEC);
    let m = vm.market().expect("a market");
    for k in 0..100 {
        let r = m.reading(k * SEC).expect("a reading");
        assert!(r.bar.is_none() && r.not_held, "the span at {k} s: {r:?}");
    }
    // From there on the chart holds the run: its bars are drawn, and a span without one had
    // no trade.
    for k in 101..149 {
        let r = m.reading(k * SEC).expect("a reading");
        let traded = reported.iter().any(|(_, b)| b[0] == k * SEC);
        assert_eq!(
            (r.bar.is_some(), r.not_held),
            (traded, false),
            "{k} s: {r:?}"
        );
    }
    assert!(
        drawn_in_window(
            &vm,
            &reported
                .iter()
                .filter(|(t, _)| *t > taken)
                .cloned()
                .collect::<Vec<_>>(),
            150 * SEC
        )
        .len()
            > 20
    );
}

#[test]
fn after_a_move_back_the_fill_reads_backward_and_stops_when_the_bars_ring_is_full() {
    // More bars than a series keeps: spans of 1 ms with an order about every 0.2 ms, for 12 s.
    const MS: u64 = SEC / 1_000;
    let mut m = market(Vec::new());
    m.flow = true;
    m.flow_config = "mean-gap = \"200000ns\"\nmarket-orders-per-thousand = 500\n".to_string();
    m.bar_span = MS;
    m.end = 12 * SEC;
    let s = m.scenario();
    // Back past everything the ring holds at the end.
    let back = 6 * SEC + SEC / 2;

    // What a run that stops at the instant holds.
    let (mut c, mut fresh) = opened_market(&s);
    fresh.new_run(Some(s.seed));
    pump(&mut c, &mut fresh);
    run_to(&mut c, &mut fresh, back);
    let venue = fresh.market_world().expect("a market");
    assert!(venue > 0);
    let want = fresh.market().expect("a market").bars;
    assert!(want.len() >= 4_000, "the ring is full: {}", want.len());

    let (mut c, mut vm) = opened_market(&s);
    vm.new_run(Some(s.seed));
    pump(&mut c, &mut vm);
    run_to(&mut c, &mut vm, s.end);
    let records = vm.run.records;
    vm.goto(back);
    // The windows asked for, and whether the last bars are there after the first of them.
    let mut windows = Vec::new();
    let mut latest_at_once = None;
    loop {
        let out = vm.take_outbox();
        if out.is_empty() {
            break;
        }
        for message in out {
            if let Message::Query(Query::TraceWindow { from, .. }) = &message
                && vm.filling()
            {
                windows.push(*from);
            }
            for reply in c.handle(Envelope::new(message)) {
                let window = matches!(reply, Message::Answer(Answer::TraceWindow(_)));
                vm.apply(&reply);
                if window && vm.filling() && latest_at_once.is_none() {
                    let bars = vm.market().expect("a market").bars;
                    let closed = |b: &&Bar| !b.in_progress;
                    latest_at_once =
                        Some(bars.iter().rev().find(closed) == want.iter().rev().find(closed));
                }
            }
        }
    }
    assert!(!vm.filling());
    assert!(windows.len() > 1, "{windows:?} of {records}");
    assert!(
        windows.windows(2).all(|w| w[1] < w[0]),
        "backward: {windows:?}"
    );
    assert!(
        *windows.last().unwrap() > 0,
        "the trace's beginning is not read: {windows:?} of {records}"
    );
    assert_eq!(latest_at_once, Some(true), "the latest bars come first");
    let held = vm.market().expect("a market").bars;
    assert_eq!(held.len(), want.len());
    assert_eq!(held, want);
}

#[test]
fn the_arrows_reach_every_stretch_with_no_trade_and_read_it_once() {
    let s = sparse();
    let reported = bars(&host::run(&s));
    let traded = |from: u64| reported.iter().any(|(_, b)| b[0] == from);
    let (mut c, mut vm) = opened_market(&s);
    vm.new_run(Some(s.seed));
    pump(&mut c, &mut vm);
    run_to(&mut c, &mut vm, END);
    // From the last stop to the first, by the left arrow.
    vm.bar_cursor_to_end(true);
    let mut rows = Vec::new();
    loop {
        let at = vm.plots.cursor.expect("a cursor");
        let row = vm
            .market()
            .expect("a market")
            .reading(at)
            .expect("a reading");
        if rows.last() == Some(&row) {
            break;
        }
        rows.push(row);
        vm.step_bar_cursor(-1);
    }
    rows.reverse();
    // The rows follow one another from the start, each a bar's span or a run with no trade.
    assert_eq!(rows[0].from, 0);
    let mut runs = 0;
    let mut long = 0;
    for (i, row) in rows.iter().enumerate() {
        if i > 0 {
            let before = &rows[i - 1];
            assert_eq!(before.to, row.from, "{before:?} then {row:?}");
            assert!(
                before.bar.is_some() || row.bar.is_some() || row.pending,
                "two rows for one stretch: {before:?} then {row:?}"
            );
        }
        if row.bar.is_some() {
            assert_eq!(row.to - row.from, SPAN, "{row:?}");
        } else if !row.pending {
            assert!(!row.incomplete && !row.not_held, "{row:?}");
            for from in (row.from..row.to).step_by(SPAN as usize) {
                assert!(!traded(from), "a span that traded, at {from}: {row:?}");
            }
            runs += 1;
            long += usize::from(row.to - row.from > SPAN);
        }
    }
    for k in 0..END / SPAN - 1 {
        assert!(
            rows.iter().any(|r| r.from <= k * SPAN
                && k * SPAN < r.to
                && r.bar.is_some() == traded(k * SPAN)),
            "no row for the span at {}",
            k * SPAN
        );
    }
    assert!(runs > 0 && long > 0, "{runs} runs, {long} of several spans");
}

#[test]
fn the_whole_run_is_from_tick_0_though_the_first_trade_is_later() {
    const HALF: u64 = 5 * END;
    let s = late();
    let reported = bars(&host::run(&s));
    let first = reported[0].1[0];
    assert!(
        first >= 2 * SPAN,
        "a first trade after spans with none: {first}"
    );
    // Fit while the run goes on, and the window a run is left with at its end.
    let (mut c, mut vm) = opened_market(&s);
    vm.new_run(Some(s.seed));
    pump(&mut c, &mut vm);
    run_to(&mut c, &mut vm, HALF);
    vm.fit_whole();
    assert_eq!(vm.plots.viewport.from, 0, "fitted");
    run_to(&mut c, &mut vm, HALF + 3 * SPAN);
    assert_eq!(vm.plots.viewport.from, 0, "and it stays fitted");
    assert!(vm.plots.viewport.to() >= HALF + 3 * SPAN);
    vm.follow_latest();
    run_to(&mut c, &mut vm, s.end);
    assert_eq!(vm.run.state, RunState::Ended);
    assert_eq!(vm.plots.viewport.from, 0, "a run that ended is shown whole");
}

/// A flow that trades rarely and starts late: its mean gap is many spans.
fn late() -> Scenario {
    let mut m = market(Vec::new());
    m.flow = true;
    m.flow_config = "mean-gap = \"2500ns\"\nmarket-orders-per-thousand = 300\n".to_string();
    m.bar_span = SPAN;
    m.end = 10 * END;
    m.scenario()
}
