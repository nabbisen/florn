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

#[test]
fn a_tick_in_a_bar_reads_that_bar_and_its_span() {
    let bars = case();
    for at in [10, 15, 19] {
        let r = reading(&bars, 10, at);
        assert_eq!((r.from, r.to), (10, 20), "at {at}");
        assert_eq!(r.bar, Some(bars[1]));
    }
    // The span's end belongs to the next span: 20 is in the span with no trade.
    assert_eq!(reading(&bars, 10, 9).bar, Some(bars[0]));
}

#[test]
fn a_span_with_no_trade_reads_as_the_span_and_not_as_the_bar_before_it() {
    let bars = case();
    let r = reading(&bars, 10, 25);
    assert_eq!((r.from, r.to, r.bar), (20, 30, None));
    // After the last bar too: the span the run is in.
    let r = reading(&bars, 10, 47);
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
