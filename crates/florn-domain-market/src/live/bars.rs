//! Price bars (RFC 016 rule 12; FIN-008): the aggregate of the trades of one span, closed by the
//! venue's timer at the span's end. A span without a trade has no bar, and the span that holds
//! the end is never closed.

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
}
