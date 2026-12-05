//! An independent model of the flow (RFC 016 rule 10), written from the rule and not from the
//! domain's code: the stream of the domain whose owner is the flow's identity and whose purpose is
//! `flow`, the five draws in their order, the gap, and the model price shared by every flow in the
//! key order of their timers. What it says is what a flow attempts when nothing refuses it; the
//! cases take away what a halt or a limit refuses.
#![allow(dead_code)] // Each test file uses a part.

use florn_domain_market::wire::{Side, ToVenue};
use florn_kernel::{Stream, StreamKey};

use super::INSTRUMENT;

/// The flow's parameters (RFC 015 rule 14).
#[derive(Clone, Copy, Debug)]
pub struct Params {
    pub mean_gap: u64,
    pub max_offset: u64,
    pub max_size: u64,
    pub market_per_thousand: u64,
    pub max_walk: u64,
}

impl Params {
    /// Limit orders only, no walk: the quietest flow of a given gap.
    pub fn plain(mean_gap: u64) -> Self {
        Self {
            mean_gap,
            max_offset: 5,
            max_size: 4,
            market_per_thousand: 0,
            max_walk: 0,
        }
    }

    /// The `[actors.config]` lines of the flow.
    pub fn text(&self) -> String {
        format!(
            "mean-gap = \"{}ns\"\nmax-offset = {}\nmax-size = {}\n\
             market-orders-per-thousand = {}\nmax-walk = {}\n",
            self.mean_gap, self.max_offset, self.max_size, self.market_per_thousand, self.max_walk
        )
    }
}

/// What a flow decided at one timer, whether the venue would take it or not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attempt {
    pub tick: u64,
    pub side: Side,
    /// `None` for a market order.
    pub price: Option<i64>,
    pub quantity: u64,
}

impl Attempt {
    pub fn order(&self, client_id: u64) -> ToVenue {
        ToVenue::Order {
            instrument: INSTRUMENT,
            client_id,
            side: self.side,
            price: self.price,
            quantity: self.quantity,
        }
    }
}

/// The SDK's `below(n)` (RFC 001 rule 30), as the guest library has it: one draw is spent even
/// for a range of one.
pub fn below(stream: &mut Stream, n: u64) -> u64 {
    let threshold = n.wrapping_neg() % n;
    loop {
        let x = stream.next_u64();
        let m = u128::from(x) * u128::from(n);
        if (m as u64) >= threshold {
            return (m >> 64) as u64;
        }
    }
}

pub struct Flow {
    pub identity: u32,
    params: Params,
    stream: Stream,
    end: u64,
    /// The tick of the next timer, if one is set.
    pub next: Option<u64>,
}

/// The bounds of the kit's instrument, in price steps.
pub const MIN_PRICE: i64 = 1;
pub const MAX_PRICE: i64 = 100_000;
/// The model price a flow starts from: `100.00CR`.
pub const START: i64 = 10_000;

impl Flow {
    /// A flow at its start: the first gap is drawn and its timer set.
    pub fn new(seed: u64, identity: u32, params: Params, end: u64) -> Self {
        let mut stream = Stream::new(StreamKey::derive(seed, identity, "flow"));
        let gap = 1 + below(&mut stream, 2 * params.mean_gap - 1);
        Self {
            identity,
            params,
            stream,
            end,
            next: (gap < end).then_some(gap),
        }
    }

    /// Words drawn so far.
    pub fn drawn(&self) -> u64 {
        self.stream.drawn()
    }

    /// The flow's timer, handled: the five draws, then the gap.
    pub fn timer(&mut self, model: &mut i64) -> Attempt {
        let now = self.next.take().expect("a timer is set");
        let p = self.params;
        let w = below(&mut self.stream, 2 * p.max_walk + 1);
        let moved = *model + w as i64 - p.max_walk as i64;
        if (MIN_PRICE..=MAX_PRICE).contains(&moved) {
            *model = moved;
        }
        let m = below(&mut self.stream, 1000);
        let s = below(&mut self.stream, 2);
        let q = 1 + below(&mut self.stream, p.max_size);
        let d = 1 + below(&mut self.stream, p.max_offset);
        let side = if s == 0 { Side::Buy } else { Side::Sell };
        let price = (m >= p.market_per_thousand).then(|| match side {
            Side::Buy => *model - d as i64,
            Side::Sell => *model + d as i64,
        });
        let gap = 1 + below(&mut self.stream, 2 * p.mean_gap - 1);
        self.next = (now + gap < self.end).then_some(now + gap);
        Attempt {
            tick: now,
            side,
            price,
            quantity: q,
        }
    }
}

/// Every attempt of the flows up to the end, in the order of their timers (the tick, then the
/// flow's identity), with the model price they share; `shocks` set it at a tick before that
/// tick's timers (RFC 016 rule 9).
pub fn attempts(flows: &mut [Flow], shocks: &[(u64, i64)]) -> (Vec<(u32, Attempt)>, i64) {
    let mut model = START;
    let mut shocks = shocks.to_vec();
    shocks.sort();
    let mut shocks = shocks.into_iter().peekable();
    let mut out = Vec::new();
    loop {
        let Some(at) = flows
            .iter()
            .filter_map(|f| f.next.map(|t| (t, f.identity)))
            .min()
        else {
            return (out, model);
        };
        while let Some((_, price)) = shocks.next_if(|(tick, _)| *tick <= at.0) {
            model = price;
        }
        let flow = flows
            .iter_mut()
            .find(|f| f.identity == at.1)
            .expect("the flow");
        out.push((at.1, flow.timer(&mut model)));
    }
}

/// The attempts of one flow alone.
pub fn alone(seed: u64, identity: u32, params: Params, end: u64) -> Vec<Attempt> {
    let mut flows = [Flow::new(seed, identity, params, end)];
    attempts(&mut flows, &[])
        .0
        .into_iter()
        .map(|(_, a)| a)
        .collect()
}
