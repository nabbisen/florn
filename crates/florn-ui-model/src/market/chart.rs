//! The chart's keyboard cursor and its twin table (RFC 017 rule 7). The chart is one Tab stop; the
//! arrow keys move the cursor **by one bar** (Home and End to the ends, the page keys by the
//! window); a table beside it lists the bar at the cursor and is what a screen reader reads: the
//! time it covers, from and to, its open, high, low and close, its volume and its trades, and the
//! way it moved in words. A span with no trade is a row that says so and the span it covers,
//! never a repeated price (rule 3).
//!
//! The cursor is a tick, the plots' own (`vm.plots.cursor`, which the chart draws as its line): a
//! bar's cursor is the tick its span begins at, and the instant of the run when the person has put
//! it nowhere. Moving is by the bars the view has, not merged ones, so that the keys visit what
//! the venue reported however many columns the chart merges them into.
use crate::ViewModel;
use crate::market::bars::Bar;
use crate::market::view::MarketView;

/// What is at the cursor: the span it is in and the bar of that span, if the span had a trade.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    /// The span covers `from` to `to`, `to` exclusive.
    pub from: u64,
    pub to: u64,
    /// The bar of the span: none for a span with no trade (the row says "no trade").
    pub bar: Option<Bar>,
    /// The span has no bar and the display dropped samples from before its end on (RFC 017 rule
    /// 3): it is not known to be a span with no trade, and the row does not say it is.
    pub incomplete: bool,
    /// The span has no bar and ends before the oldest the chart holds, whose series have let
    /// older samples go (RFC 017 rule 3; RFC 014 rule 4's ring): not known to be a span with no
    /// trade, and the row says that the chart does not hold it. It comes before `incomplete`.
    pub not_held: bool,
}

/// The bar whose span holds `at`.
fn covering(bars: &[Bar], at: u64) -> Option<usize> {
    bars.iter().position(|b| b.start <= at && at < b.end)
}

/// What is at `at`: the bar that covers it, else the span of `span` ticks it lies in.
pub fn reading(bars: &[Bar], span: u64, at: u64) -> Reading {
    match covering(bars, at) {
        Some(i) => Reading {
            from: bars[i].start,
            to: bars[i].end,
            bar: Some(bars[i]),
            incomplete: false,
            not_held: false,
        },
        None => {
            let span = span.max(1);
            let from = at / span * span;
            Reading {
                from,
                to: from.saturating_add(span),
                bar: None,
                incomplete: false,
                not_held: false,
            }
        }
    }
}

/// The start of the bar `steps` bars from `at`, forward when positive: from a bar, its neighbour;
/// from a span with no trade, the nearest bar in that direction. The ends hold: a step past the
/// last bar stays on it. None when there is no bar.
pub fn moved(bars: &[Bar], at: u64, steps: i64) -> Option<u64> {
    if bars.is_empty() || steps == 0 {
        return None;
    }
    let n = steps.unsigned_abs() as usize;
    let last = bars.len() - 1;
    let target = if steps > 0 {
        // The first bar that begins after `at`, then n - 1 more.
        let first = bars.iter().position(|b| b.start > at);
        first.map_or(last, |i| (i + n - 1).min(last))
    } else {
        // The last bar that ends at or before `at`, or the one before the bar `at` is in.
        let before = match covering(bars, at) {
            Some(i) => i.checked_sub(1),
            None => bars.iter().rposition(|b| b.end <= at),
        };
        before.map_or(0, |i| i.saturating_sub(n - 1))
    };
    Some(bars[target].start)
}

/// The first or the last bar's start.
pub fn end_of(bars: &[Bar], last: bool) -> Option<u64> {
    if last { bars.last() } else { bars.first() }.map(|b| b.start)
}

impl MarketView {
    /// What is at `at` in this market.
    pub fn reading(&self, at: u64) -> Reading {
        let mut r = reading(&self.bars, self.span, at);
        r.not_held = r.bar.is_none() && self.held_from.is_some_and(|h| r.to <= h);
        r.incomplete =
            r.bar.is_none() && !r.not_held && self.incomplete_from.is_some_and(|f| r.to > f);
        r
    }
}

impl ViewModel {
    /// Where the chart's cursor is: where the person put it, else the run's instant.
    fn chart_cursor(&self) -> u64 {
        self.plots
            .cursor
            .unwrap_or_else(|| self.run.now.map_or(0, |a| a.tick))
    }

    /// What the twin table reads: the span at the chart's cursor.
    pub fn market_reading(&self) -> Option<Reading> {
        Some(self.market()?.reading(self.chart_cursor()))
    }

    /// The cursor `steps` bars on (Left and Right), the window released to show it. The ends hold.
    pub fn step_bar_cursor(&mut self, steps: i64) {
        let at = self.chart_cursor();
        if let Some(t) = self.market().and_then(|m| moved(&m.bars, at, steps)) {
            self.plots.put_cursor(t);
        }
    }

    /// The cursor to the span under a tick (a click or a touch on the chart): the start of the bar
    /// that covers it, or of the span with no trade it lies in.
    pub fn put_bar_cursor(&mut self, tick: u64) {
        let from = self.market().map_or(tick, |m| m.reading(tick).from);
        self.plots.put_cursor(from);
    }

    /// The cursor to the first or the last bar (Home and End).
    pub fn bar_cursor_to_end(&mut self, last: bool) {
        if let Some(t) = self.market().and_then(|m| end_of(&m.bars, last)) {
            self.plots.put_cursor(t);
        }
    }

    /// The cursor by a window (Page up and Page down): as many bars as the window holds, one at
    /// the least.
    pub fn page_bar_cursor(&mut self, forward: bool) {
        let at = self.chart_cursor();
        let (from, to) = (self.plots.viewport.from, self.plots.viewport.to());
        let Some(m) = self.market() else { return };
        let held = m
            .bars
            .iter()
            .filter(|b| b.end > from && b.start <= to)
            .count()
            .max(1) as i64;
        if let Some(t) = moved(&m.bars, at, if forward { held } else { -held }) {
            self.plots.put_cursor(t);
        }
    }
}

#[cfg(test)]
mod tests;
