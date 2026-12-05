//! Price bars (RFC 016 rule 12; FIN-008): the aggregate of the trades of one span, closed by the
//! venue's timer at the span's end. A span without a trade has no bar, and the span that holds
//! the end is never closed.

use florn_model::canonical::{Decoder, Encoder};

/// The bar of the span in progress, once it has a trade.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Bar {
    pub open: i64,
    pub high: i64,
    pub low: i64,
    pub close: i64,
    pub volume: u64,
    pub trades: u64,
}

#[derive(Clone, Debug)]
pub(crate) struct Bars {
    span: u64,
    end: u64,
    /// The first tick of the span in progress.
    pub start: u64,
    pub current: Option<Bar>,
}

impl Bars {
    pub fn new(span: u64, end: u64) -> Self {
        Self {
            span,
            end,
            start: 0,
            current: None,
        }
    }

    pub fn trade(&mut self, price: i64, quantity: u64) {
        let bar = self.current.get_or_insert(Bar {
            open: price,
            high: price,
            low: price,
            close: price,
            volume: 0,
            trades: 0,
        });
        bar.high = bar.high.max(price);
        bar.low = bar.low.min(price);
        bar.close = price;
        bar.volume = bar.volume.saturating_add(quantity);
        bar.trades = bar.trades.saturating_add(1);
    }

    /// The span in progress is over: its `bar` report (RFC 015 rule 8), if it had a trade, and
    /// the next span.
    pub fn close(&mut self) -> Option<Vec<u8>> {
        let start = self.start;
        self.start = start.saturating_add(self.span);
        let bar = self.current.take()?;
        let mut out = Vec::with_capacity(56);
        out.extend_from_slice(&start.to_le_bytes());
        for price in [bar.open, bar.high, bar.low, bar.close] {
            out.extend_from_slice(&price.to_le_bytes());
        }
        out.extend_from_slice(&bar.volume.to_le_bytes());
        out.extend_from_slice(&bar.trades.to_le_bytes());
        Some(out)
    }

    /// The delay of the timer that closes the span in progress, from its start; none when the
    /// span ends at or after the end, where no event is handled.
    pub fn next(&self) -> Option<u64> {
        let closes = self.start.checked_add(self.span)?;
        (closes < self.end).then_some(self.span)
    }

    /// Rule 16: the first tick of the span in progress and its bar.
    pub fn write(&self, e: &mut Encoder) {
        e.u64(self.start);
        e.option(self.current, |e, bar| {
            for price in [bar.open, bar.high, bar.low, bar.close] {
                e.i64(price);
            }
            e.u64(bar.volume);
            e.u64(bar.trades);
        });
    }

    /// What `write` wrote: the span in progress starts at a multiple of the span, before the
    /// end, and a bar holds its prices between its low and its high.
    pub fn read(&self, d: &mut Decoder<'_>) -> Option<(u64, Option<Bar>)> {
        let start = d.u64()?;
        let bar = d.option(|d| {
            Some(Bar {
                open: d.i64()?,
                high: d.i64()?,
                low: d.i64()?,
                close: d.i64()?,
                volume: d.u64()?,
                trades: d.u64()?,
            })
        })?;
        if start.checked_rem(self.span) != Some(0) || start >= self.end {
            return None;
        }
        if let Some(b) = bar {
            let inside = |p: i64| (b.low..=b.high).contains(&p);
            if b.trades == 0 || !inside(b.open) || !inside(b.close) {
                return None;
            }
        }
        Some((start, bar))
    }
}
