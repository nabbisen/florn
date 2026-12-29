//! The bars of RFC 017 rules 1 and 3, worked by hand. The venue is actor 4, between a maker (2) and
//! a flow (7), so its place in id order is 1; the span is 10 ticks; a bar is reported at the end of
//! its span and covers the span before it.
use super::*;
use florn_control::At;
use florn_control::message::{
    ActorSummary, Amount, InspectCell, InspectField, InspectTable, InspectValue, Inspection,
    ReportEntry, Scale, ScenarioSummary, TraceEntry,
};

use crate::workspace::Drawn;

const VENUE: u32 = 4;
const SPAN: u64 = 10;
const PLACE: u16 = 1;

fn merged_bars(bars: &[Bar], column: u64, from: u64, to: u64) -> Vec<Bar> {
    candles(bars, column, SPAN, from, to)
        .into_iter()
        .map(|c| c.bar)
        .collect()
}

fn actor(id: u32, name: &str, builtin: Option<&str>) -> ActorSummary {
    ActorSummary {
        id,
        name: name.into(),
        module: builtin.is_none().then(|| name.into()),
        class: "default".into(),
        ports: Vec::new(),
        config: Vec::new(),
        builtin: builtin.map(Into::into),
    }
}

fn summary() -> ScenarioSummary {
    ScenarioSummary {
        name: "bars".into(),
        sha256: String::new(),
        tick: "1ns".into(),
        end: 100,
        tie: "by-identity".into(),
        seed: 1,
        actors: vec![
            actor(7, "flow", Some("market/flow")),
            actor(4, "venue", Some("market/venue")),
            actor(2, "maker", None),
        ],
        connections: Vec::new(),
        modules: Vec::new(),
        missing_modules: Vec::new(),
        domains: vec!["core".into(), "market".into()],
        changes: Vec::new(),
        classes: Vec::new(),
        limits: Vec::new(),
        tables: Vec::new(),
        views: String::new(),
    }
}

/// One bar: the report's tick, and open, high, low, close, volume.
type Report = (u64, [i64; 4], u64);

/// The reports of the case: three bars, with no trade in the span 20 to 30.
///
/// | bar | span     | open | high | low | close | volume | direction |
/// |-----|----------|-----:|-----:|----:|------:|-------:|-----------|
/// | 1   | 0 to 10  | 100  | 105  | 98  | 103   | 7      | rise      |
/// | 2   | 10 to 20 | 103  | 103  | 103 | 103   | 1      | unchanged |
/// | 3   | 30 to 40 | 103  | 104  | 90  | 91    | 30     | fall      |
const REPORTS: [Report; 3] = [
    (10, [100, 105, 98, 103], 7),
    (20, [103, 103, 103, 103], 1),
    (40, [103, 104, 90, 91], 30),
];

/// Every report of the case counts two trades (the hand-worked cases do not depend on it).
const TRADES_PER_REPORT: u64 = 2;

fn set_with(reports: &[Report]) -> SeriesSet {
    let mut set = SeriesSet::of(&summary(), &Drawn::MARKET);
    for (tick, [open, high, low, close], volume) in reports {
        for (index, value) in [
            (6, *open as f32),
            (7, *high as f32),
            (8, *low as f32),
            (9, *close as f32),
            (10, *volume as f32),
            (11, TRADES_PER_REPORT as f32),
        ] {
            assert!(set.display(PLACE, index, value, *tick));
        }
    }
    set
}

fn bar(start: u64, [open, high, low, close]: [i64; 4], volume: u64) -> Bar {
    Bar {
        start,
        end: start + SPAN,
        open,
        high,
        low,
        close,
        volume,
        trades: Some(TRADES_PER_REPORT),
        approximate: false,
        in_progress: false,
    }
}

fn bar_of_the_case(n: usize) -> Bar {
    let (tick, prices, volume) = REPORTS[n];
    bar(tick - SPAN, prices, volume)
}

fn amount(value: i64) -> InspectCell {
    InspectCell::Amount(Amount {
        value,
        scale: Scale {
            digits: 1,
            places: 0,
        },
        unit: String::new(),
    })
}

/// The venue's inspection with the bar in progress: start 40, open 91, high 95, low 91, close 94,
/// volume 5, three trades. (The amounts are in whole steps here; the scale is the domain's.)
fn inspection(bar: Option<[i64; 7]>) -> Inspection {
    Inspection {
        id: VENUE,
        kind: "builtin".into(),
        fields: vec![InspectField {
            name: "bar".into(),
            value: InspectValue::Table(InspectTable {
                columns: ["start", "open", "high", "low", "close", "volume", "trades"]
                    .map(String::from)
                    .to_vec(),
                rows: bar
                    .into_iter()
                    .map(|b| b.into_iter().map(amount).collect())
                    .collect(),
            }),
        }],
    }
}

#[test]
fn each_drawn_bar_is_its_report_and_covers_the_span_before_it() {
    let bars = closed(&set_with(&REPORTS), VENUE, SPAN);
    assert_eq!(
        bars,
        [bar_of_the_case(0), bar_of_the_case(1), bar_of_the_case(2)]
    );
    // Bar 1 covers 0 to 10: reported at 10, the end of its span.
    assert_eq!((bars[0].start, bars[0].end), (0, 10));
}

#[test]
fn a_span_without_a_trade_has_no_bar_and_the_gap_is_not_filled() {
    let bars = closed(&set_with(&REPORTS), VENUE, SPAN);
    assert!(
        bars.iter().all(|b| b.end <= 20 || b.start >= 30),
        "nothing covers 20 to 30: {bars:?}"
    );
}

#[test]
fn a_bar_says_rise_fall_or_unchanged_from_its_open_and_close() {
    let bars = closed(&set_with(&REPORTS), VENUE, SPAN);
    let way: Vec<_> = bars.iter().map(Bar::direction).collect();
    assert_eq!(
        way,
        [Direction::Rise, Direction::Unchanged, Direction::Fall]
    );
}

#[test]
fn a_series_missing_from_the_scenario_gives_no_bars() {
    let mut none = summary();
    none.actors.retain(|a| a.id != VENUE);
    let set = SeriesSet::of(&none, &Drawn::MARKET);
    assert_eq!(closed(&set, VENUE, SPAN), []);
}

#[test]
fn the_bar_in_progress_is_the_inspections_and_covers_the_span_that_begins_at_its_start() {
    let got = in_progress(&inspection(Some([40, 91, 95, 91, 94, 5, 3])), SPAN);
    assert_eq!(
        got,
        Some(Bar {
            start: 40,
            end: 50,
            open: 91,
            high: 95,
            low: 91,
            close: 94,
            volume: 5,
            trades: Some(3),
            approximate: false,
            in_progress: true
        })
    );
    // A span with no trade yet has no row, so no bar.
    assert_eq!(in_progress(&inspection(None), SPAN), None);
}

#[test]
fn the_bar_in_progress_follows_the_closed_ones_and_the_last_span_stays_in_progress_at_the_end() {
    let all = all(
        &set_with(&REPORTS),
        VENUE,
        SPAN,
        Some(&inspection(Some([40, 91, 95, 91, 94, 5, 3]))),
    );
    assert_eq!(all.len(), 4);
    assert!(all[..3].iter().all(|b| !b.in_progress));
    assert!(all[3].in_progress);
    // Without an inspection (it is not here yet) the closed bars are all there is.
    assert_eq!(
        all_closed_only(),
        [bar_of_the_case(0), bar_of_the_case(1), bar_of_the_case(2)]
    );
}

fn all_closed_only() -> Vec<Bar> {
    all(&set_with(&REPORTS), VENUE, SPAN, None)
}

#[test]
fn a_bar_in_progress_that_a_report_has_closed_is_not_drawn_twice() {
    // The inspection is read after the report: the span starting at 30 is both closed (reported
    // at 40) and, if the inspection is a step behind, still "in progress". The closed one wins.
    let behind = inspection(Some([30, 103, 104, 90, 91, 30, 4]));
    let all = all(&set_with(&REPORTS), VENUE, SPAN, Some(&behind));
    assert_eq!(all.len(), 3);
    assert!(all.iter().all(|b| !b.in_progress));
}

#[test]
fn bars_merged_into_one_column_are_the_first_open_the_highest_high_the_lowest_low_the_last_close_and_the_volumes_summed()
 {
    let bars = all(
        &set_with(&REPORTS),
        VENUE,
        SPAN,
        Some(&inspection(Some([40, 91, 95, 91, 94, 5, 3]))),
    );
    // The window 0 to 49 in one column: one bar of the whole.
    let merged = merged_bars(&bars, 50, 0, 49);
    assert_eq!(
        merged,
        [Bar {
            start: 0,
            end: 50,
            open: 100,
            high: 105,
            low: 90,
            close: 94,
            volume: 7 + 1 + 30 + 5,
            // Three reports of two trades and the bar in progress's three.
            trades: Some(2 + 2 + 2 + 3),
            approximate: false,
            in_progress: true
        }]
    );
}

#[test]
fn two_columns_split_the_bars_by_where_each_begins() {
    let bars = all(
        &set_with(&REPORTS),
        VENUE,
        SPAN,
        Some(&inspection(Some([40, 91, 95, 91, 94, 5, 3]))),
    );
    // 50 ticks in 2 columns of 25: bars 1 and 2 begin at 0 and 10, bar 3 at 30 and the one in
    // progress at 40.
    let merged = merged_bars(&bars, 25, 0, 49);
    assert_eq!(merged.len(), 2);
    assert_eq!(
        merged[0],
        Bar {
            start: 0,
            end: 20,
            open: 100,
            high: 105,
            low: 98,
            close: 103,
            volume: 8,
            trades: Some(4),
            approximate: false,
            in_progress: false
        }
    );
    assert_eq!(
        merged[1],
        Bar {
            start: 30,
            end: 50,
            open: 103,
            high: 104,
            low: 90,
            close: 94,
            volume: 35,
            trades: Some(2 + 3),
            approximate: false,
            in_progress: true
        }
    );
}

#[test]
fn bars_that_each_have_their_own_column_are_not_merged() {
    let bars = closed(&set_with(&REPORTS), VENUE, SPAN);
    // 50 columns for 50 ticks: one tick each.
    assert_eq!(merged_bars(&bars, 1, 0, 49), bars);
}

#[test]
fn a_merge_is_not_the_extremes_of_each_field_on_its_own() {
    // The two bars of a column: the first opens at 10 and closes at 20; the second opens at 5 and
    // closes at 8. Merged as a bar: open 10 (the first's), close 8 (the last's), neither of which
    // is the minimum or the maximum of its field over the two.
    let a = bar(0, [10, 25, 10, 20], 1);
    let b = bar(10, [5, 9, 3, 8], 1);
    let m = merged_bars(&[a, b], 20, 0, 19);
    assert_eq!((m[0].open, m[0].close), (10, 8));
    assert_eq!((m[0].high, m[0].low), (25, 3));
}

#[test]
fn only_the_bars_that_reach_the_window_are_kept() {
    let bars = closed(&set_with(&REPORTS), VENUE, SPAN);
    // A window from 12 to 35 touches bar 2 (10 to 20) and bar 3 (30 to 40), not bar 1 (0 to 10).
    let got = merged_bars(&bars, 1, 12, 35);
    assert_eq!(got, [bars[1], bars[2]]);
}

#[test]
fn a_volume_from_two_to_the_24th_is_marked_and_one_below_it_is_not() {
    let report = |volume: u64| closed(&set_with(&[(20, [1, 2, 0, 1], volume)]), VENUE, SPAN);
    assert!(!report((1 << 24) - 1)[0].volume_approximate());
    assert!(report(1 << 24)[0].volume_approximate());
    assert!(!report(5)[0].volume_approximate());
}

#[test]
fn a_merged_volume_is_marked_only_when_a_part_merged_in_was() {
    // Two bars of 2^23 each sum to 2^24, an exact integer: not marked (RFC 017 rule 3).
    let part = |start: u64, volume: u64, approximate: bool| Bar {
        volume,
        approximate,
        ..bar(start, [10, 12, 9, 11], 0)
    };
    let sum = merged_bars(
        &[part(0, 1 << 23, false), part(10, 1 << 23, false)],
        20,
        0,
        19,
    );
    assert_eq!(
        (sum[0].volume, sum[0].volume_approximate()),
        (1 << 24, false)
    );
    // A part that had 2^24 lots or more marks the sum, whatever order the parts come in.
    for parts in [
        [part(0, 1 << 24, true), part(10, 1, false)],
        [part(0, 1, false), part(10, 1 << 24, true)],
    ] {
        let m = merged_bars(&parts, 20, 0, 19);
        assert_eq!(m.len(), 1);
        assert!(m[0].volume_approximate());
    }
}

#[test]
fn a_move_back_takes_the_bars_from_that_instant_on() {
    let mut set = set_with(&REPORTS);
    set.truncate_from(25, 0);
    assert_eq!(
        closed(&set, VENUE, SPAN),
        [bar_of_the_case(0), bar_of_the_case(1)]
    );
}

fn entry(tick: u64, [open, high, low, close]: [i64; 4], volume: u64) -> TraceEntry {
    let mut payload = (tick - SPAN).to_le_bytes().to_vec();
    for p in [open, high, low, close] {
        payload.extend_from_slice(&p.to_le_bytes());
    }
    payload.extend_from_slice(&volume.to_le_bytes());
    payload.extend_from_slice(&TRADES_PER_REPORT.to_le_bytes());
    TraceEntry::Handled {
        at: At { tick, microstep: 0 },
        class: 10,
        origin: VENUE,
        seq: 0,
        target: VENUE,
        metered: 0,
        draws: 0,
        effects: 1,
        sends: Vec::new(),
        reports: vec![ReportEntry {
            seq: 0,
            channel: 2,
            len: payload.len() as u32,
            payload: Some(payload),
        }],
    }
}

#[test]
fn the_bars_rebuilt_from_the_trace_equal_the_live_ones() {
    let live = closed(&set_with(&REPORTS), VENUE, SPAN);
    // The second path (RFC 017 rule 1): the same bars from a window of the trace, as when the
    // person has gone back past what the ring holds.
    let mut rebuilt = SeriesSet::of(&summary(), &Drawn::MARKET);
    let window: Vec<TraceEntry> = REPORTS.iter().map(|(t, p, v)| entry(*t, *p, *v)).collect();
    rebuilt.backfill(&window);
    assert_eq!(closed(&rebuilt, VENUE, SPAN), live);
}

#[test]
fn the_series_the_view_reads_are_the_ones_the_domain_declares() {
    let declared: Vec<u8> = Drawn::MARKET.builtins.iter().map(|b| b.index).collect();
    assert_eq!(declared, [SERIES.as_slice(), &[TRADES]].concat());
}

#[test]
fn a_column_is_whole_spans_at_least_the_minimum_wide() {
    // 100 bars of 10 over 800 pixels: 8 pixels each, unmerged. Over 799, two spans a column.
    assert_eq!(column_ticks(10, 1_000, 800), 10);
    assert_eq!(column_ticks(10, 1_000, 799), 20);
    assert_eq!(column_ticks(10, 10_000, 800), 100);
    assert_eq!(column_ticks(10, 5, 800), 10, "never under one span");
}

#[test]
fn a_column_the_window_cuts_is_narrower_and_holds_only_its_own_bars() {
    let bars: Vec<Bar> = (0..10).map(|k| bar(k * 10, [10, 12, 9, 11], 1)).collect();
    // Columns of 30 over 0 to 99: whole ones at 0, 30 and 60, and 90 to 100 cut short.
    let got = candles(&bars, 30, SPAN, 0, 99);
    let said: Vec<_> = got.iter().map(|c| (c.from, c.to, c.bar.volume)).collect();
    assert_eq!(said, [(0, 30, 3), (30, 60, 3), (60, 90, 3), (90, 100, 1)]);
    // A window that begins inside a column.
    let got = candles(&bars, 30, SPAN, 20, 89);
    let said: Vec<_> = got.iter().map(|c| (c.from, c.to, c.bar.volume)).collect();
    assert_eq!(said, [(20, 30, 1), (30, 60, 3), (60, 90, 3)]);
    // A window that holds no whole column, within one, is one column.
    let got = candles(&bars, 300, SPAN, 0, 99);
    assert_eq!((got.len(), got[0].from, got[0].to), (1, 0, 100));
    // A column of one span is its bar's own, at an edge too.
    let got = candles(&bars, SPAN, SPAN, 5, 24);
    let said: Vec<_> = got.iter().map(|c| (c.from, c.to)).collect();
    assert_eq!(said, [(0, 10), (10, 20), (20, 30)]);
}
