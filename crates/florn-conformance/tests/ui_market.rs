//! The market's view model over the real Host (RFC 017 rules 1 to 7; checklist B-71): each drawn
//! bar is its `bar` report and covers its span, merged bars keep the first open and the last close,
//! the bar in progress is what the trades since the last report make and equals the inspection also
//! at the end, a faulted row says "faulted" and its time, and the timeline of a market run shows
//! what happened to the market first. The bars' independent source is the trace: the reports and
//! trades the venue committed, decoded here and not by the view model.
use florn_admission::Admission;
use florn_conformance::host;
use florn_conformance::scenario::Scenario;
use florn_conformance::shipped;
use florn_control::display::Record;
use florn_control::message::{InspectCell, InspectValue, TraceEntry};
use florn_control::{Answer, Envelope, Message, Query, RunState, Unit};
use florn_host::Controller;
use florn_platform::FixedPlatform;
use florn_ui_model::market::bars::{self, Bar};
use florn_ui_model::market::filter;
use florn_ui_model::market::profit::Profit;
use florn_ui_model::market::text;
use florn_ui_model::series::SeriesSet;
use florn_ui_model::timeline::Kind;
use florn_ui_model::workspace::{Drawn, PanelKind, SceneKind};
use florn_ui_model::{Inspector, Selection, ViewModel};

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

/// The scenario opened in a fresh controller and view model, with a run started and not advanced.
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

/// Run to `tick` (the run ends there if it is the scenario's end) and let the view model ask for
/// what it shows.
fn run_to(c: &mut C, vm: &mut ViewModel, tick: u64) {
    vm.step(Unit::ToTick(tick));
    pump(c, vm);
    pump(c, vm);
}

/// Every trace entry of the run, in the pieces `trace-window` answers.
fn trace(c: &mut C, records: u64) -> Vec<TraceEntry> {
    let mut all = Vec::new();
    let mut from = 0;
    while from < records {
        let count = (records - from).min(u64::from(Query::MAX_WINDOW)) as u32;
        for m in c.handle(Envelope::new(Message::Query(Query::TraceWindow {
            from,
            count,
        }))) {
            if let Message::Answer(Answer::TraceWindow(entries)) = m {
                from += entries.len() as u64;
                all.extend(entries);
            }
        }
    }
    all
}

fn word(bytes: &[u8], at: usize) -> i64 {
    i64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}

/// The venue's reports of one channel in the trace: the tick and the payload.
fn reports(entries: &[TraceEntry], venue: u32, channel: u32) -> Vec<(u64, Vec<u8>)> {
    entries
        .iter()
        .filter_map(|e| match e {
            TraceEntry::Handled {
                at,
                target,
                reports,
                ..
            } if *target == venue => Some((at.tick, reports)),
            _ => None,
        })
        .flat_map(|(tick, rs)| {
            rs.iter()
                .filter(move |r| r.channel == channel)
                .filter_map(move |r| Some((tick, r.payload.clone()?)))
        })
        .collect()
}

fn venue_of(vm: &ViewModel) -> u32 {
    vm.venue().expect("a venue")
}

/// The scenario's bar span in ticks, as the model has it.
fn span(vm: &ViewModel) -> u64 {
    vm.market().unwrap().span
}

/// The closed bars as the `bar` reports of the trace say them.
fn reported(entries: &[TraceEntry], venue: u32, span: u64) -> Vec<Bar> {
    reports(entries, venue, 2)
        .into_iter()
        .map(|(tick, b)| {
            // The report says its own start: the span it covers is the one before its tick.
            assert_eq!(
                word(&b, 0) as u64,
                tick - span,
                "a bar covers the span before its report"
            );
            Bar {
                start: word(&b, 0) as u64,
                end: tick,
                open: word(&b, 8),
                high: word(&b, 16),
                low: word(&b, 24),
                close: word(&b, 32),
                volume: word(&b, 40) as u64,
                trades: Some(word(&b, 48) as u64),
                approximate: false,
                in_progress: false,
            }
        })
        .collect()
}

#[test]
fn the_markets_workspace_is_the_chart_the_ladder_and_the_table() {
    let (_, vm) = started(&scenario("market-maker"));
    assert_eq!(
        vm.workspace.scenes,
        [SceneKind::Market, SceneKind::Topology]
    );
    assert_eq!(vm.workspace.panels, [PanelKind::Ladder, PanelKind::Profit]);
    assert_eq!(vm.workspace.drawn, Drawn::MARKET);
}

#[test]
fn each_drawn_bar_is_its_bar_report_and_covers_the_span_before_it() {
    let s = scenario("market-latency");
    let (mut c, mut vm) = started(&s);
    run_to(&mut c, &mut vm, s.end);
    assert_eq!(vm.run.state, RunState::Ended);
    let entries = trace(&mut c, vm.run.records);
    let want = reported(&entries, venue_of(&vm), span(&vm));
    assert!(want.len() >= 3, "the scenario has bars: {}", want.len());
    let closed: Vec<Bar> = vm
        .market()
        .unwrap()
        .bars
        .into_iter()
        .filter(|b| !b.in_progress)
        .collect();
    assert_eq!(closed, want);
}

#[test]
fn the_bars_rebuilt_from_the_trace_are_the_live_ones() {
    let s = scenario("market-latency");
    let (mut c, mut vm) = started(&s);
    run_to(&mut c, &mut vm, s.end);
    let entries = trace(&mut c, vm.run.records);
    let summary = vm.scenario.clone().unwrap();
    let mut rebuilt = SeriesSet::of(&summary, &Drawn::MARKET);
    rebuilt.backfill(&entries);
    let venue = venue_of(&vm);
    assert_eq!(
        bars::closed(&rebuilt, venue, span(&vm)),
        bars::closed(&vm.series, venue, span(&vm))
    );
}

#[test]
fn bars_merged_keep_the_first_open_the_last_close_the_extremes_and_the_volume() {
    let s = scenario("market-latency");
    let (mut c, mut vm) = started(&s);
    run_to(&mut c, &mut vm, s.end);
    let entries = trace(&mut c, vm.run.records);
    let want = reported(&entries, venue_of(&vm), span(&vm));
    let merged = bars::candles(&want, s.end + 1, 1, 0, s.end)
        .into_iter()
        .map(|c| c.bar)
        .collect::<Vec<_>>();
    assert!(want.len() >= 2, "bars to merge");
    assert_eq!(merged.len(), 1);
    let m = merged[0];
    assert_eq!(
        (m.open, m.close),
        (want[0].open, want.last().unwrap().close)
    );
    assert_eq!(m.high, want.iter().map(|b| b.high).max().unwrap());
    assert_eq!(m.low, want.iter().map(|b| b.low).min().unwrap());
    assert_eq!(m.volume, want.iter().map(|b| b.volume).sum::<u64>());
}

/// The bar in progress as the trades since the last report make it: the span of the last trade,
/// when no `bar` report has closed it.
fn in_progress_from(entries: &[TraceEntry], venue: u32, span: u64) -> Option<Bar> {
    let closed_to = reports(entries, venue, 2)
        .last()
        .map_or(0, |(tick, _)| *tick);
    let trades: Vec<(u64, i64, i64)> = reports(entries, venue, 1)
        .into_iter()
        .filter(|(tick, _)| *tick >= closed_to)
        .map(|(tick, b)| (tick, word(&b, 0), word(&b, 8)))
        .collect();
    let (first, last) = (trades.first()?, trades.last()?);
    let start = first.0 / span * span;
    assert_eq!(last.0 / span * span, start, "one span is open at a time");
    Some(Bar {
        start,
        end: start + span,
        open: first.1,
        high: trades.iter().map(|t| t.1).max()?,
        low: trades.iter().map(|t| t.1).min()?,
        close: last.1,
        volume: trades.iter().map(|t| t.2 as u64).sum(),
        trades: Some(trades.len() as u64),
        approximate: false,
        in_progress: true,
    })
}

#[test]
fn the_bar_in_progress_is_what_the_trades_since_the_last_report_make_at_every_stop_and_at_the_end()
{
    let s = scenario("market-maker");
    let (mut c, mut vm) = started(&s);
    let mut seen = 0;
    for part in 1..=8u64 {
        run_to(&mut c, &mut vm, s.end / 8 * part);
        let entries = trace(&mut c, vm.run.records);
        let want = in_progress_from(&entries, venue_of(&vm), span(&vm));
        let got = vm
            .market()
            .unwrap()
            .bars
            .into_iter()
            .find(|b| b.in_progress);
        assert_eq!(got, want, "at part {part} of 8");
        seen += usize::from(got.is_some());
    }
    assert_eq!(vm.run.state, RunState::Ended);
    // The last span is not closed by a report at the end of the run, and is said to be in progress
    // when the run ended inside it: either way it is what the trades say, as asserted above.
    assert!(seen > 0, "a bar is in progress at some stop of the run");
}

#[test]
fn before_the_first_trade_every_profit_is_no_price_yet() {
    let s = scenario("market-maker");
    let (mut c, mut vm) = started(&s);
    run_to(&mut c, &mut vm, 0);
    let m = vm.market().unwrap();
    assert!(m.bars.is_empty() && m.last_price.is_none());
    for row in m.profit.agents.iter().chain(&m.profit.flows) {
        assert_eq!(row.profit, Profit::NoPriceYet, "{}", row.owner);
    }
    assert!(!m.profit.agents.is_empty());
}

#[test]
fn a_faulted_agents_row_says_faulted_and_its_time_and_keeps_its_position_and_profit() {
    let s = scenario("agent-fault");
    let (mut c, mut vm) = started(&s);
    run_to(&mut c, &mut vm, s.end);
    let entries = trace(&mut c, vm.run.records);
    let fault_at = entries
        .iter()
        .find_map(|e| match e {
            TraceEntry::Fault { at, .. } => Some(at.tick),
            _ => None,
        })
        .expect("an agent faults");
    let table = vm.market().unwrap().profit;
    let faulted: Vec<_> = table
        .agents
        .iter()
        .filter(|r| r.faulted.is_some())
        .collect();
    assert_eq!(faulted.len(), 1, "{table:?}");
    assert_eq!(faulted[0].faulted, Some(fault_at));
    // Its row at the fault is its row at the end.
    let (mut c2, mut vm2) = started(&s);
    run_to(&mut c2, &mut vm2, fault_at + 1);
    let then = vm2.market().unwrap().profit;
    let at = |t: &florn_ui_model::market::profit::Table| {
        t.agents
            .iter()
            .find(|r| r.owner == faulted[0].owner)
            .map(|r| (r.position, r.faulted, r.profit.clone()))
            .unwrap()
    };
    assert_eq!(
        at(&then),
        (
            faulted[0].position,
            Some(fault_at),
            faulted[0].profit.clone()
        )
    );
}

#[test]
fn the_flows_are_the_models_rows_below_the_agents() {
    let s = scenario("market-maker");
    let (mut c, mut vm) = started(&s);
    run_to(&mut c, &mut vm, s.end);
    let table = vm.market().unwrap().profit;
    let summary = vm.scenario.clone().unwrap();
    let kind = |owner: &str| {
        summary
            .actors
            .iter()
            .find(|a| a.name == owner)
            .and_then(|a| a.builtin.clone())
    };
    assert!(!table.agents.is_empty());
    for r in &table.agents {
        assert_ne!(
            kind(&r.owner).as_deref(),
            Some("market/flow"),
            "{}",
            r.owner
        );
    }
    for r in &table.flows {
        assert_eq!(
            kind(&r.owner).as_deref(),
            Some("market/flow"),
            "{}",
            r.owner
        );
    }
}

#[test]
fn the_timeline_of_a_market_run_shows_what_happened_to_the_market_and_the_orders_are_a_filter_away()
{
    let s = scenario("market-shock");
    let (mut c, mut vm) = started(&s);
    run_to(&mut c, &mut vm, s.end);
    assert_eq!(vm.timeline.filter, filter::default_filter());
    let all = &vm.timeline.entries;
    assert!(
        all.iter().any(|e| e.kind == Kind::Activation),
        "the run has activations"
    );
    let shown = vm.timeline.visible();
    assert!(!shown.is_empty(), "a changes and warnings row at least");
    for i in shown {
        assert!(
            filter::DEFAULT_KINDS.contains(&all[i].kind),
            "{:?} is shown by default",
            all[i].kind
        );
    }
    // One filter away: the orders and the venue's answers are all there.
    let mut asked = vm.timeline.clone();
    asked.filter.kinds = filter::ON_REQUEST.to_vec();
    assert!(
        asked
            .visible()
            .iter()
            .any(|&i| asked.entries[i].kind == Kind::Activation)
    );
}

/// The notices of a run's timeline by their code: what the list shows by default, and what is all
/// there (the orders and the venue's answers are a filter away).
fn notice_rows(vm: &ViewModel, code: &str) -> (Vec<String>, Vec<String>) {
    let t = &vm.timeline;
    let shown = t
        .visible()
        .into_iter()
        .map(|i| &t.entries[i])
        .filter(|e| e.code == code)
        .map(|e| format!("{}: {}", e.at.tick, e.detail))
        .collect();
    let all = t
        .entries
        .iter()
        .filter(|e| e.code == code)
        .map(|e| format!("{}: {}", e.at.tick, e.detail))
        .collect();
    (shown, all)
}

#[test]
fn the_default_timeline_of_the_lab_shows_the_order_a_halt_refused_and_not_the_cancels_a_fill_overtook()
 {
    let s = scenario("market-lab");
    let (mut c, mut vm) = started(&s);
    // The lab's own halt at 120 s refuses none at the shipped seed; a person halting at 151 s
    // (the guide's time) finds the slow follower's order on its way (`market_lab_story.rs`).
    run_to(&mut c, &mut vm, 151_000_000_000);
    assert!(vm.set_trading(true));
    pump(&mut c, &mut vm);
    run_to(&mut c, &mut vm, 161_000_000_000);
    assert!(vm.set_trading(false));
    pump(&mut c, &mut vm);
    run_to(&mut c, &mut vm, s.end);
    let (shown, all) = notice_rows(&vm, filter::REJECTED);
    // One order refused for the halt, which the default shows; the cancels a fill overtook (the
    // maker's, unavoidable with latency) are in the whole list and not in the default.
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert!(
        shown[0].contains("request=order reason=halted"),
        "{shown:?}"
    );
    assert!(all.len() > shown.len(), "{all:?}");
    assert!(
        all.iter()
            .filter(|r| !shown.contains(r))
            .all(|r| r.contains("request=cancel reason=order-unknown")),
        "{all:?}"
    );
}

#[test]
fn the_default_timeline_of_a_malformed_layout_shows_every_refusal() {
    let s = scenario("bad-layout");
    let (mut c, mut vm) = started(&s);
    run_to(&mut c, &mut vm, s.end);
    let (shown, all) = notice_rows(&vm, filter::REJECTED);
    assert!(all.len() >= 12, "{all:?}");
    assert_eq!(
        shown, all,
        "none of them is a cancel of an order that is gone"
    );
    assert!(
        shown.iter().all(|r| r.contains("reason=malformed")),
        "{shown:?}"
    );
}

/// RFC 017 rule 11: a text of the market's inspection is a word of a fixed set, which the
/// catalogue has, or a name the scenario declares (`owner`, `instrument`), shown as written.
#[test]
fn every_text_of_the_markets_inspections_is_a_word_or_a_name() {
    let mut seen = std::collections::BTreeSet::new();
    for name in ["market-lab", "market-maker", "agent-fault"] {
        let s = scenario(name);
        for tick in [1, s.end / 2, s.end] {
            let (mut c, mut vm) = started(&s);
            run_to(&mut c, &mut vm, tick);
            let summary = vm.scenario.clone().unwrap();
            let ids = summary
                .actors
                .iter()
                .map(|a| a.id)
                .chain(summary.connections.iter().map(|c| c.id))
                .chain(vm.market_world());
            for id in ids {
                for m in c.handle(Envelope::new(Message::Query(Query::Inspect { id }))) {
                    let Message::Answer(Answer::Inspection(Some(i))) = m else {
                        continue;
                    };
                    let mut texts = Vec::new();
                    for f in i.fields {
                        match f.value {
                            InspectValue::Text(t) => texts.push((f.name, t)),
                            InspectValue::Table(table) => {
                                for row in table.rows {
                                    for (column, cell) in table.columns.iter().zip(row) {
                                        if let InspectCell::Text(t) = cell {
                                            texts.push((column.clone(), t));
                                        }
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    for (field, text) in texts {
                        if field == "owner" || field == "instrument" || text.is_empty() {
                            continue;
                        }
                        assert!(
                            text::inspected_word(&field, &text).is_some(),
                            "{name}: {field} = {text:?} has no word"
                        );
                        seen.insert(field);
                    }
                }
            }
        }
    }
    // (A flow holds no order without a limit price at these instants; `price` is in the unit test.)
    for field in ["kind", "trading", "state", "side", "last-reason"] {
        assert!(seen.contains(field), "no {field} was inspected: {seen:?}");
    }
}

#[test]
fn the_venues_reports_have_no_layout_and_are_not_listed_and_an_agents_are() {
    let s = scenario("market-maker");
    let (mut c, mut vm) = started(&s);
    run_to(&mut c, &mut vm, s.end);
    let summary = vm.scenario.clone().unwrap();
    let mut listed = 0;
    for a in &summary.actors {
        vm.select(Selection::Actor(a.id));
        pump(&mut c, &mut vm);
        let Inspector::Actor(i) = &vm.inspector else {
            panic!("{}: an actor's inspector", a.name);
        };
        for r in &i.reports {
            assert!(
                !r.name.is_empty() && !r.fields.is_empty(),
                "{}: {r:?}",
                a.name
            );
        }
        if a.builtin.is_some() {
            assert!(i.reports.is_empty(), "{}", a.name);
        }
        listed += i.reports.len();
    }
    assert!(listed > 0, "an agent's report is listed");
}
