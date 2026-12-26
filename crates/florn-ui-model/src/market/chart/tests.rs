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

#[test]
fn the_arrows_move_by_one_bar_and_cross_a_gap_to_the_next_bar() {
    let bars = case();
    assert_eq!(moved(&bars, 0, 1), Some(10));
    assert_eq!(moved(&bars, 10, 1), Some(30), "the gap is not a stop");
    assert_eq!(moved(&bars, 30, -1), Some(10));
    assert_eq!(moved(&bars, 10, -1), Some(0));
    // From the middle of a bar, a step is to its neighbour, not to its own start.
    assert_eq!(moved(&bars, 15, 1), Some(30));
    assert_eq!(moved(&bars, 15, -1), Some(0));
    // From the gap, the nearest bar each way.
    assert_eq!(moved(&bars, 25, 1), Some(30));
    assert_eq!(moved(&bars, 25, -1), Some(10));
}

#[test]
fn the_ends_hold_and_a_page_is_as_many_bars_as_asked() {
    let bars = case();
    assert_eq!(moved(&bars, 30, 1), Some(30));
    assert_eq!(moved(&bars, 0, -1), Some(0));
    assert_eq!(moved(&bars, 0, 2), Some(30));
    assert_eq!(moved(&bars, 0, 50), Some(30));
    assert_eq!(moved(&bars, 35, -2), Some(0));
    assert_eq!(moved(&[], 0, 1), None);
    assert_eq!(moved(&bars, 0, 0), None);
}

#[test]
fn home_and_end_are_the_first_and_the_last_bar() {
    let bars = case();
    assert_eq!(end_of(&bars, false), Some(0));
    assert_eq!(end_of(&bars, true), Some(30));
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
