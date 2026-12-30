use super::*;

/// Three bars of a span of 10 with no trade in 20 to 30 (the case of the bars' tests).
///
/// | bar | covers   |
/// |-----|----------|
/// | 0   | 0 to 10  |
/// | 1   | 10 to 20 |
/// | 2   | 30 to 40 |
fn case() -> Vec<Bar> {
    [(0, 10), (10, 20), (30, 40)]
        .into_iter()
        .map(|(start, end)| Bar {
            start,
            end,
            open: 100,
            high: 101,
            low: 99,
            close: 100,
            volume: 1,
            trades: Some(1),
            approximate: false,
            in_progress: false,
        })
        .collect()
}

/// A run that is past every span the tests read, and not at its end.
const LATE: Clock = Clock {
    instant: Some(1_000),
    end: 10_000,
};

fn read(bars: &[Bar], span: u64, at: u64) -> Reading {
    reading(bars, span, LATE, at).expect("a reading")
}

#[test]
fn a_tick_in_a_bar_reads_that_bar_and_its_span() {
    let bars = case();
    for at in [10, 15, 19] {
        let r = read(&bars, 10, at);
        assert_eq!((r.from, r.to), (10, 20), "at {at}");
        assert_eq!(r.bar, Some(bars[1]));
    }
    // The span's end belongs to the next span: 20 is in the span with no trade.
    assert_eq!(read(&bars, 10, 9).bar, Some(bars[0]));
}

#[test]
fn a_span_with_no_trade_reads_as_the_span_and_not_as_the_bar_before_it() {
    let bars = case();
    let r = read(&bars, 10, 25);
    assert_eq!((r.from, r.to, r.bar), (20, 30, None));
    // After the last bar too: the span the run is in.
    let r = read(&bars, 10, 47);
    assert_eq!((r.from, r.to, r.bar), (40, 50, None));
}

/// The stops of the three bars with the run past them at 45: 0, 10, the empty 20 to 30, 30, and
/// the span in progress 40 to 50.
fn case_stops() -> Vec<Reading> {
    stops(&case(), 10, at(Some(45), 10_000), None, &[], None)
}

fn spans(stops: &[Reading]) -> Vec<(u64, u64, bool)> {
    stops
        .iter()
        .map(|s| (s.from, s.to, s.bar.is_some()))
        .collect()
}

#[test]
fn a_run_of_ended_spans_with_no_trade_is_one_stop_from_its_first_start_to_its_last_end() {
    assert_eq!(
        spans(&case_stops()),
        [
            (0, 10, true),
            (10, 20, true),
            (20, 30, false),
            (30, 40, true),
            (40, 50, false),
        ]
    );
    assert!(case_stops()[4].pending);
    // Many spans without a trade, before the first bar and after the last: one stop each.
    let late: Vec<Bar> = case()
        .into_iter()
        .map(|b| Bar {
            start: b.start + 1_000,
            end: b.end + 1_000,
            ..b
        })
        .collect();
    let all = stops(&late, 10, at(Some(5_000), 10_000), None, &[], None);
    assert_eq!(
        spans(&all),
        [
            (0, 1_000, false),
            (1_000, 1_010, true),
            (1_010, 1_020, true),
            (1_020, 1_030, false),
            (1_030, 1_040, true),
            (1_040, 5_000, false),
            (5_000, 5_010, false),
        ]
    );
}

#[test]
fn a_run_stops_where_what_can_be_said_of_its_spans_changes() {
    // No bar at all: spans ending by 35 are not held, those from the one holding 72 may lack
    // a bar, and between them there was no trade.
    let all = stops(&[], 10, at(Some(105), 10_000), Some(35), &[], Some(72));
    let said: Vec<_> = all
        .iter()
        .map(|s| (s.from, s.to, s.not_held, s.incomplete, s.pending))
        .collect();
    assert_eq!(
        said,
        [
            (0, 30, true, false, false),
            (30, 70, false, false, false),
            (70, 100, false, true, false),
            (100, 110, false, false, true),
        ]
    );
    assert!(stops(&[], 10, at(None, 100), None, &[], None).is_empty());
}

#[test]
fn a_span_that_ends_at_a_tick_of_a_range_never_read_again_is_not_held() {
    let said = |held, unheld: &[(u64, u64)], incomplete| -> Vec<(u64, u64, bool, bool)> {
        stops(&[], 10, at(Some(105), 10_000), held, unheld, incomplete)
            .iter()
            .filter(|s| !s.pending)
            .map(|s| (s.from, s.to, s.not_held, s.incomplete))
            .collect()
    };
    // Ticks 35 to 72: the spans that end at 40, 50, 60 and 70.
    assert_eq!(
        said(None, &[(35, 72)], Some(90)),
        [
            (0, 30, false, false),
            (30, 70, true, false),
            (70, 90, false, false),
            (90, 100, false, true),
        ]
    );
    // A span ends at its last tick: one that ends at the range's first is in it.
    assert_eq!(
        said(None, &[(40, 70)], None),
        [
            (0, 30, false, false),
            (30, 70, true, false),
            (70, 100, false, false)
        ]
    );
    // Beside what the chart does not hold anyway, and overlapping the incomplete: one run of
    // each, not held before incomplete.
    assert_eq!(
        said(Some(30), &[(40, 60)], Some(20)),
        [(0, 60, true, false), (60, 100, false, true)]
    );
    // A range within one span's ticks, before it ends: no span ends there.
    assert_eq!(said(None, &[(41, 49)], None), [(0, 100, false, false)]);
}

#[test]
fn the_arrows_move_by_one_stop_and_a_run_without_trades_is_one() {
    let s = case_stops();
    assert_eq!(moved(&s, 0, 1), Some(10));
    assert_eq!(moved(&s, 10, 1), Some(20), "the gap is a stop");
    assert_eq!(moved(&s, 20, 1), Some(30));
    assert_eq!(moved(&s, 30, -1), Some(20));
    assert_eq!(moved(&s, 20, -1), Some(10));
    // From the middle of a bar, a step is to its neighbour, not to its own start.
    assert_eq!(moved(&s, 15, 1), Some(20));
    assert_eq!(moved(&s, 15, -1), Some(0));
    assert_eq!(moved(&s, 25, 1), Some(30));
    assert_eq!(moved(&s, 25, -1), Some(10));
}

#[test]
fn the_ends_hold_and_a_page_is_as_many_stops_as_asked() {
    let s = case_stops();
    assert_eq!(moved(&s, 40, 1), Some(40));
    assert_eq!(moved(&s, 0, -1), Some(0));
    assert_eq!(moved(&s, 0, 2), Some(20));
    assert_eq!(moved(&s, 0, 50), Some(40));
    assert_eq!(moved(&s, 35, -2), Some(10));
    assert_eq!(moved(&[], 0, 1), None);
    assert_eq!(moved(&s, 0, 0), None);
}

#[test]
fn home_and_end_are_the_first_and_the_last_stop() {
    let s = case_stops();
    assert_eq!(end_of(&s, false), Some(0));
    assert_eq!(end_of(&s, true), Some(40));
    assert_eq!(end_of(&[], true), None);
}

fn at(instant: Option<u64>, end: u64) -> Clock {
    Clock { instant, end }
}

#[test]
fn nothing_is_said_before_a_run_or_after_its_instant() {
    let bars = case();
    assert_eq!(reading(&bars, 10, at(None, 100), 0), None);
    assert_eq!(reading(&bars, 10, at(None, 100), 15), None);
    assert_eq!(reading(&[], 10, at(Some(42), 100), 43), None);
    assert_eq!(reading(&[], 10, at(Some(42), 100), 90), None);
}

#[test]
fn the_span_holding_the_instant_is_in_progress_and_an_ended_one_has_no_trade() {
    // At 42 the span 40 to 50 holds the instant; 20 to 30 has ended without a trade.
    let bars = case();
    for tick in [40, 42] {
        let r = reading(&bars, 10, at(Some(42), 100), tick).unwrap();
        assert_eq!((r.from, r.to, r.pending), (40, 50, true), "at {tick}");
    }
    let r = reading(&bars, 10, at(Some(42), 100), 25).unwrap();
    assert!(r.bar.is_none() && !r.pending, "{r:?}");
    // The instant on a boundary: the span that ends there is over, the next one holds it.
    let r = reading(&[], 10, at(Some(40), 100), 35).unwrap();
    assert!(!r.pending);
    let r = reading(&[], 10, at(Some(40), 100), 40).unwrap();
    assert_eq!((r.from, r.pending), (40, true));
}

#[test]
fn at_the_end_of_the_run_the_last_span_is_still_in_progress() {
    // The span the end falls in is never reported (RFC 016 rule 12): the cursor at the end reads
    // it, and it is not "no trade".
    let r = reading(&[], 10, at(Some(100), 100), 100).unwrap();
    assert_eq!((r.from, r.to, r.pending), (90, 100, true));
    let r = reading(&[], 10, at(Some(100), 100), 85).unwrap();
    assert!(!r.pending, "an earlier span has ended");
    // A run stopped early, by a fault: the span holding its instant stays in progress.
    let r = reading(&[], 10, at(Some(33), 100), 33).unwrap();
    assert_eq!((r.from, r.pending), (30, true));
}
