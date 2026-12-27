//! The price bars of a market run (RFC 017 rules 1 and 3; FIN-008): what the chart draws as
//! candles. A bar is the venue's `bar` report of one span, drawn over the span it covers: reported
//! at the end of the span `(k + 1)·S`, it covers `k·S` to `(k + 1)·S` (RFC 016 rule 12). The bar in
//! progress is the venue's inspection, so that the chart is never a whole span behind the run, and
//! **at the end of a run the last span stays in progress** and is said to be.
//!
//! A bar comes from two paths that must agree: the display's `sample` records as they arrive (five
//! series, read here from [`SeriesSet`]) and, after the person has gone back past what the ring
//! holds, the reports of a window of the trace, decoded into the same series. Both are integers
//! carried as floats of 32 bits, which are the integers below 2^24; every price is below it
//! (RFC 015 rule 6), and a volume from it on is marked, never shown as exact (rule 3).
//!
//! Bars are merged **as bars** when a candle of one would be too narrow to read (RFC 017 rule 6):
//! the first open, the highest high, the lowest low, the last close, the volumes summed. Never the
//! minimum and the maximum of each field on its own, which has no meaning for an open or a close.
use std::collections::BTreeMap;

use florn_control::message::{InspectValue, Inspection};

use crate::market::cell_count;
use crate::series::SeriesSet;

/// The display's series indexes of a bar's open, high, low, close and volume (RFC 017 rule 1;
/// `Drawn::MARKET` declares them).
pub const SERIES: [u8; 5] = [6, 7, 8, 9, 10];

/// The display's series index of a bar's count of trades (RFC 017 rule 7's table says it): a
/// number the table shows and the chart does not draw.
pub const TRADES: u8 = 11;

/// A volume of this many lots or more is not exact on the display (2^24: a float of 32 bits holds
/// every integer below it), and is shown with "≈" (RFC 017 rule 3).
pub const EXACT_BELOW: u64 = 1 << 24;

/// Which way a bar moved, from its open to its close (RFC 017 rules 6 and 7: said by the shape,
/// hollow for a rise and filled for a fall, and by a word).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Rise,
    Fall,
    Unchanged,
}

/// One bar: the span `start` to `end` it covers, its prices in whole price steps and its volume in
/// lots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bar {
    pub start: u64,
    pub end: u64,
    pub open: i64,
    pub high: i64,
    pub low: i64,
    pub close: i64,
    pub volume: u64,
    /// The number of trades in the span, when it is known: the bar in progress has it from the
    /// inspection and a reported one from the display's sixth series.
    pub trades: Option<u64>,
    /// Some part of the volume came from a report of 2^24 lots or more, which the display's float
    /// of 32 bits does not hold exactly (RFC 017 rule 3): the volume is shown with "≈". Volumes
    /// each below 2^24 add up to an exact integer and are never marked, merged or not.
    pub approximate: bool,
    /// The span is not over: the bar is the venue's inspection, and its close may still move.
    pub in_progress: bool,
}

impl Bar {
    pub fn direction(&self) -> Direction {
        match self.close.cmp(&self.open) {
            std::cmp::Ordering::Greater => Direction::Rise,
            std::cmp::Ordering::Less => Direction::Fall,
            std::cmp::Ordering::Equal => Direction::Unchanged,
        }
    }

    /// The volume is shown with "≈" (RFC 017 rule 3): a report it was made of had 2^24 lots or
    /// more, where the display's float of 32 bits no longer holds every integer.
    pub fn volume_approximate(&self) -> bool {
        self.approximate
    }
}

/// The five samples of a report, by the tick it was reported at.
type Fields = [Option<f32>; 5];

/// The bars the venue has reported, in time order: each is five samples of one tick. A tick one of
/// the five lacks is not a bar (the five come from one report, so none is missing in a run; a
/// window that cuts a report is not a bar either).
pub fn closed(series: &SeriesSet, venue: u32, span: u64) -> Vec<Bar> {
    let counts: BTreeMap<u64, u64> = series
        .get(venue, TRADES)
        .map(|s| s.samples().map(|p| (p.tick, p.value as u64)).collect())
        .unwrap_or_default();
    let mut by: BTreeMap<u64, Fields> = BTreeMap::new();
    for (n, index) in SERIES.iter().enumerate() {
        let Some(s) = series.get(venue, *index) else {
            return Vec::new();
        };
        for sample in s.samples() {
            by.entry(sample.tick).or_default()[n] = Some(sample.value);
        }
    }
    by.into_iter()
        .filter_map(|(tick, f)| {
            let [Some(open), Some(high), Some(low), Some(close), Some(volume)] = f else {
                return None;
            };
            Some(Bar {
                start: tick.saturating_sub(span),
                end: tick,
                open: open as i64,
                high: high as i64,
                low: low as i64,
                close: close as i64,
                volume: volume as u64,
                trades: counts.get(&tick).copied(),
                approximate: volume as u64 >= EXACT_BELOW,
                in_progress: false,
            })
        })
        .collect()
}

/// The bar in progress, from the venue's inspection (its `bar` table: the span's start, then open,
/// high, low, close, volume, trades): none while the span has no trade.
pub fn in_progress(venue: &Inspection, span: u64) -> Option<Bar> {
    let table = venue
        .fields
        .iter()
        .find_map(|f| match (&*f.name, &f.value) {
            ("bar", InspectValue::Table(t)) => Some(t),
            _ => None,
        })?;
    let cells = table.rows.first()?;
    let n = |i: usize| cells.get(i).and_then(cell_count);
    let start = u64::try_from(n(0)?).ok()?;
    Some(Bar {
        start,
        end: start.saturating_add(span),
        open: n(1)?,
        high: n(2)?,
        low: n(3)?,
        close: n(4)?,
        volume: u64::try_from(n(5)?).ok()?,
        trades: n(6).and_then(|t| u64::try_from(t).ok()),
        approximate: u64::try_from(n(5)?).ok()? >= EXACT_BELOW,
        in_progress: true,
    })
}

/// The bars of the run: the closed ones and, after them, the one in progress. A span the venue
/// has reported is never also in progress (the inspection may be a step behind the report).
pub fn all(series: &SeriesSet, venue: u32, span: u64, inspection: Option<&Inspection>) -> Vec<Bar> {
    let mut bars = closed(series, venue, span);
    let last = bars.last().map(|b| b.start);
    if let Some(live) = inspection.and_then(|i| in_progress(i, span))
        && last.is_none_or(|l| live.start > l)
    {
        bars.push(live);
    }
    bars
}

/// The least a candle's column is, in pixels: its body is then wide enough to show a hollow
/// inside (RFC 017 rule 6: 3 pixels within the outline).
pub const COLUMN_PX: u32 = 8;

/// A candle: a bar, or several merged as one, and the stretch of the run its column covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Candle {
    pub bar: Bar,
    /// The column covers `from` to `to`, `to` exclusive.
    pub from: u64,
    pub to: u64,
}

/// How long a stretch of the run one candle covers, so that its column is at least
/// [`COLUMN_PX`] wide in a window of `window` ticks over `pixels` pixels: a whole number of bar
/// spans.
pub fn column_ticks(span: u64, window: u64, pixels: usize) -> u64 {
    let span = span.max(1);
    let spans = (u128::from(COLUMN_PX) * u128::from(window))
        .div_ceil(pixels.max(1) as u128 * u128::from(span));
    u64::try_from(spans.max(1) * u128::from(span)).unwrap_or(u64::MAX)
}

/// The candles of the bars that reach the window `from` to `to`, a column of `column` ticks each,
/// for bars of `span` ticks. A column of one span is its bar's own. A longer one begins at a
/// multiple of its length, so that the candles stay as they are while the window slides; bars
/// that begin in one column are merged as bars (the first open, the highest high, the lowest
/// low, the last close, the volumes summed; the bar covers from the first's start to the last's
/// end). A column the window cuts at an edge would be too narrow: its bars join the whole column
/// beside it, which then reaches the edge.
pub fn candles(bars: &[Bar], column: u64, span: u64, from: u64, to: u64) -> Vec<Candle> {
    let column = column.max(1);
    let merged = column > span.max(1);
    let end = to.saturating_add(1);
    // The first and the last column the window holds whole; with none, one column of the window.
    let first = from.div_ceil(column);
    let last = (end / column).checked_sub(1).filter(|&l| l >= first);
    let index = |start: u64| match last {
        Some(last) => (start / column).clamp(first, last),
        None => first,
    };
    let extent = |i: u64, b: &Bar| {
        if !merged {
            return (b.start, b.end);
        }
        match last {
            Some(last) => (
                if i == first { from } else { i * column },
                if i == last {
                    end
                } else {
                    (i + 1).saturating_mul(column)
                },
            ),
            None => (from, end),
        }
    };
    let mut out: Vec<(u64, Candle)> = Vec::new();
    for b in bars.iter().filter(|b| b.end > from && b.start <= to) {
        let i = if merged { index(b.start) } else { b.start };
        match out.last_mut() {
            Some((at, c)) if *at == i => {
                let m = &mut c.bar;
                m.end = b.end;
                m.high = m.high.max(b.high);
                m.low = m.low.min(b.low);
                m.close = b.close;
                m.volume = m.volume.saturating_add(b.volume);
                m.approximate |= b.approximate;
                m.trades = m.trades.zip(b.trades).map(|(a, b)| a.saturating_add(b));
                m.in_progress = b.in_progress;
            }
            _ => {
                let (from, to) = extent(i, b);
                out.push((i, Candle { bar: *b, from, to }));
            }
        }
    }
    out.into_iter().map(|(_, c)| c).collect()
}

#[cfg(test)]
mod tests;
