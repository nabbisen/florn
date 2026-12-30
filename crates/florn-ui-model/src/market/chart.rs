//! The chart's keyboard cursor and its twin table (RFC 017 rule 7). The chart is one Tab stop; the
//! arrow keys move the cursor **by one stop** (Home and End to the ends, the page keys by the
//! window); a table beside it lists what is at the cursor and is what a screen reader reads. A stop
//! is a bar, or a run of ended spans without a trade, or the span in progress when it has no
//! trade yet. A bar's row says the time it covers, from and to, its open, high, low and close,
//! its volume and its trades, and the way it moved in words. A run's row says "no trade" and the
//! span it covers, from the first's start to the last's end, never a repeated price (rule 3); a
//! run stops where what can be said of its spans changes (not held, or not yet known).
//!
//! The cursor is a tick, the plots' own (`vm.plots.cursor`, which the chart draws as its line): a
//! stop's cursor is the tick it begins at, and the instant of the run when the person has put it
//! nowhere. Moving is by the bars the view has, not merged ones, so that the keys visit what the
//! venue reported however many columns the chart merges them into.
//!
//! **Nothing is said of a span that has not begun** (rule 3): before a run there is no reading,
//! and none for a tick after the run's instant; the span that holds the instant is in progress,
//! never "no trade", which is said only of a span that has ended. The span that holds the
//! scenario's end is never reported (RFC 016 rule 12): at the end it is the last span, still in
//! progress.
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
    /// The span holds the run's instant (or the scenario's end, once the run is there) and has no
    /// trade yet: it is in progress, and not a span with no trade (rule 3).
    pub pending: bool,
}

/// Where the run is, as the span rules need it: its instant, none before a run, and the
/// scenario's end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clock {
    pub instant: Option<u64>,
    pub end: u64,
}

impl Clock {
    /// The tick a cursor at `at` reads: the run's last tick when it stands at or past the end of
    /// a run that reached it, else `at`. None before a run and for a tick after the instant.
    pub fn tick_of(&self, at: u64) -> Option<u64> {
        let now = self.instant?;
        if now >= self.end && at >= self.end {
            return Some(self.end.saturating_sub(1));
        }
        (at <= now).then_some(at)
    }

    /// Whether a span ending (exclusive) at `to` is over: the instant has reached it, and it is
    /// not the span the scenario's end falls in, which no event closes.
    pub fn ended(&self, to: u64) -> bool {
        self.instant.is_some_and(|now| to <= now && to < self.end)
    }
}

/// The bar whose span holds `at`.
fn covering(bars: &[Bar], at: u64) -> Option<usize> {
    bars.iter().position(|b| b.start <= at && at < b.end)
}

/// What is at `at`: the bar that covers it, else the span of `span` ticks it lies in; nothing
/// for a tick the clock says nothing of.
pub fn reading(bars: &[Bar], span: u64, clock: Clock, at: u64) -> Option<Reading> {
    let at = clock.tick_of(at)?;
    Some(match covering(bars, at) {
        Some(i) => Reading {
            from: bars[i].start,
            to: bars[i].end,
            bar: Some(bars[i]),
            incomplete: false,
            not_held: false,
            pending: false,
        },
        None => {
            let span = span.max(1);
            let from = at / span * span;
            let to = from.saturating_add(span);
            Reading {
                from,
                to,
                bar: None,
                incomplete: false,
                not_held: false,
                pending: !clock.ended(to),
            }
        }
    })
}

/// Where the cursor can stop, oldest first: every bar; every run of ended spans without a trade
/// of which the same can be said; and the span in progress, when no bar covers it. Nothing
/// before a run, and nothing after its instant (rule 3). `held_from`, `unheld` and
/// `incomplete_from` are [`MarketView`]'s. It costs what the bars and the unheld ranges cost,
/// however many spans a run of them holds.
pub fn stops(
    bars: &[Bar],
    span: u64,
    clock: Clock,
    held_from: Option<u64>,
    unheld: &[(u64, u64)],
    incomplete_from: Option<u64>,
) -> Vec<Reading> {
    let Some(now) = clock.instant else {
        return Vec::new();
    };
    let span = span.max(1);
    // The end of the last span that has ended: a span ends at a multiple of the span.
    let ended = now.min(clock.end.saturating_sub(1)) / span * span;
    // Spans ending at or before `held` are not held, nor those that end at a tick of an unheld
    // range (here by their starts); spans from `unknown` on may lack a bar.
    let held = held_from.map_or(0, |h| h / span * span);
    let gone: Vec<(u64, u64)> = unheld
        .iter()
        .map(|&(a, b)| (a.div_ceil(span).saturating_sub(1) * span, b / span * span))
        .filter(|(a, b)| a < b)
        .collect();
    let unknown = incomplete_from.map_or(u64::MAX, |f| (f / span * span).max(held));
    let empty = |out: &mut Vec<Reading>, mut from: u64, to: u64| {
        while from < to {
            let in_gone = gone.iter().find(|(a, b)| (*a..*b).contains(&from));
            let not_held = from < held || in_gone.is_some();
            // Where what can be said of the spans next changes.
            let change = if from < held {
                held
            } else if let Some(&(_, end)) = in_gone {
                end
            } else {
                let next = gone.iter().map(|g| g.0).filter(|&a| a > from).min();
                let limit = if from < unknown { unknown } else { u64::MAX };
                next.map_or(limit, |a| a.min(limit))
            };
            let end = to.min(change);
            let incomplete = !not_held && from >= unknown;
            match out.last_mut() {
                Some(r)
                    if r.bar.is_none()
                        && r.to == from
                        && r.not_held == not_held
                        && r.incomplete == incomplete =>
                {
                    r.to = end;
                }
                _ => out.push(Reading {
                    from,
                    to: end,
                    bar: None,
                    incomplete,
                    not_held,
                    pending: false,
                }),
            }
            from = end;
        }
    };
    let mut out = Vec::new();
    let mut next = 0;
    for b in bars {
        empty(&mut out, next, b.start.min(ended));
        out.push(Reading {
            from: b.start,
            to: b.end,
            bar: Some(*b),
            incomplete: false,
            not_held: false,
            pending: false,
        });
        next = b.end;
    }
    empty(&mut out, next, ended);
    if let Some(current) = clock
        .tick_of(now)
        .filter(|&t| covering(bars, t).is_none())
        .and_then(|t| reading(&[], span, clock, t))
        .filter(|r| r.pending)
    {
        out.push(current);
    }
    out
}

/// The start of the stop `steps` stops from `at`, forward when positive: from within a stop, its
/// neighbour. The ends hold: a step past the last stop stays on it. None when there is none.
pub fn moved(stops: &[Reading], at: u64, steps: i64) -> Option<u64> {
    if stops.is_empty() || steps == 0 {
        return None;
    }
    let n = usize::try_from(steps.unsigned_abs()).unwrap_or(usize::MAX);
    let last = stops.len() - 1;
    let target = if steps > 0 {
        // The first stop that begins after `at`, then n - 1 more.
        let first = stops.iter().position(|s| s.from > at);
        first.map_or(last, |i| i.saturating_add(n - 1).min(last))
    } else {
        match stops.iter().position(|s| s.from <= at && at < s.to) {
            Some(i) => i.saturating_sub(n),
            None => stops
                .iter()
                .rposition(|s| s.to <= at)
                .map_or(0, |i| i.saturating_sub(n - 1)),
        }
    };
    Some(stops[target].from)
}

/// The first or the last stop's start.
pub fn end_of(stops: &[Reading], last: bool) -> Option<u64> {
    if last { stops.last() } else { stops.first() }.map(|s| s.from)
}

impl MarketView {
    /// Where the cursor can stop in this market ([`stops`]).
    pub fn stops(&self) -> Vec<Reading> {
        stops(
            &self.bars,
            self.span,
            self.clock,
            self.held_from,
            &self.unheld,
            self.incomplete_from,
        )
    }

    /// What is at `at` in this market: the stop that holds it, so that a span with no trade
    /// reads as the whole run of them it lies in. Nothing before a run or after its instant.
    pub fn reading(&self, at: u64) -> Option<Reading> {
        let at = self.clock.tick_of(at)?;
        self.stops()
            .into_iter()
            .find(|s| s.from <= at && at < s.to)
            .or_else(|| reading(&self.bars, self.span, self.clock, at))
    }

    /// The span in progress: the venue's bar in progress, else the span holding the run's
    /// instant. None before a run.
    pub fn current_span(&self) -> Option<(u64, u64)> {
        // The venue's inspection may lag the instant: a bar it gave in progress whose span is over
        // is not the current one.
        if let Some(b) = self
            .bars
            .last()
            .filter(|b| b.in_progress && !self.clock.ended(b.end))
        {
            return self.clock.instant.map(|_| (b.start, b.end));
        }
        let at = self.clock.tick_of(self.clock.instant?)?;
        let r = reading(&[], self.span, self.clock, at)?;
        r.pending.then_some((r.from, r.to))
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
        self.market()?.reading(self.chart_cursor())
    }

    /// The cursor `steps` stops on (Left and Right), the window released to show it. The ends
    /// hold.
    pub fn step_bar_cursor(&mut self, steps: i64) {
        let at = self.chart_cursor();
        if let Some(stops) = self.market().map(|m| m.stops())
            && let Some(t) = moved(&stops, at, steps)
        {
            self.put_stop(&stops, t);
        }
    }

    /// The cursor on the stop that begins at `t`: a run of spans with no trade that reaches into
    /// the window from before it is read where the window begins, and the window stays.
    fn put_stop(&mut self, stops: &[Reading], t: u64) {
        let from = self.plots.viewport.from;
        let reaches_in = stops
            .iter()
            .any(|s| s.from == t && s.bar.is_none() && s.from < from && s.to > from);
        self.plots.put_cursor(if reaches_in { from } else { t });
    }

    /// The cursor to what is under a tick (a click or a touch on the chart): the bar that covers
    /// it, or the run of spans with no trade it lies in. The window does not move for it.
    pub fn put_bar_cursor(&mut self, tick: u64) {
        let from = self
            .market()
            .and_then(|m| m.reading(tick))
            .map_or(tick, |r| r.from);
        self.plots.put_cursor(from.max(self.plots.viewport.from));
    }

    /// The cursor to the first or the last stop (Home and End).
    pub fn bar_cursor_to_end(&mut self, last: bool) {
        if let Some(stops) = self.market().map(|m| m.stops())
            && let Some(t) = end_of(&stops, last)
        {
            self.put_stop(&stops, t);
        }
    }

    /// The cursor by a window (Page up and Page down): as many stops as the window holds, one at
    /// the least.
    pub fn page_bar_cursor(&mut self, forward: bool) {
        let at = self.chart_cursor();
        let (from, to) = (self.plots.viewport.from, self.plots.viewport.to());
        let Some(stops) = self.market().map(|m| m.stops()) else {
            return;
        };
        let held = stops
            .iter()
            .filter(|s| s.to > from && s.from <= to)
            .count()
            .max(1) as i64;
        if let Some(t) = moved(&stops, at, if forward { held } else { -held }) {
            self.put_stop(&stops, t);
        }
    }
}

#[cfg(test)]
mod tests;
