//! The trade history (RFC 017 rule 2): the `trade` reports of a window of the trace, on request.
//! A trade names the owner of each side, and **both may be one owner**: a flow trades with its own
//! orders (RFC 016 rule 8, as amended 2026-12-08), so the report then names one identity twice. No
//! view or table of the market assumes two: [`Trade::owners`] says which it is, and the shell
//! writes "itself" for the one (the word is the catalogue's).
use florn_control::message::{ScenarioSummary, TraceEntry};

use crate::market::VENUE;

/// The `trade` channel of the venue (RFC 015 rule 8).
pub const CHANNEL: u32 = 1;

/// The side of the incoming order (RFC 015 rule 8: 1 buy, 2 sell).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aggressor {
    Buy,
    Sell,
}

/// Who traded: two owners, or one that traded with itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owners {
    Two { buyer: u32, seller: u32 },
    One(u32),
}

/// One execution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trade {
    pub tick: u64,
    /// The price in whole steps and the lots.
    pub price: i64,
    pub quantity: u64,
    pub buyer: u32,
    pub seller: u32,
    pub aggressor: Aggressor,
}

impl Trade {
    /// A report's payload: price, quantity, buyer, seller, aggressor's side, eight bytes each.
    pub fn decode(tick: u64, payload: &[u8]) -> Option<Self> {
        let word = |i: usize| -> Option<[u8; 8]> { payload.get(8 * i..8 * i + 8)?.try_into().ok() };
        let aggressor = match u64::from_le_bytes(word(4)?) {
            1 => Aggressor::Buy,
            2 => Aggressor::Sell,
            _ => return None,
        };
        Some(Self {
            tick,
            price: i64::from_le_bytes(word(0)?),
            quantity: u64::from_le_bytes(word(1)?),
            buyer: u32::try_from(u64::from_le_bytes(word(2)?)).ok()?,
            seller: u32::try_from(u64::from_le_bytes(word(3)?)).ok()?,
            aggressor,
        })
    }

    pub fn owners(&self) -> Owners {
        if self.buyer == self.seller {
            Owners::One(self.buyer)
        } else {
            Owners::Two {
                buyer: self.buyer,
                seller: self.seller,
            }
        }
    }
}

/// The trades of a window of the trace, in order: the `trade` reports of the venue that carry
/// their payloads.
pub fn of_window(scenario: &ScenarioSummary, entries: &[TraceEntry]) -> Vec<Trade> {
    let Some(venue) = scenario
        .actors
        .iter()
        .find(|a| a.builtin.as_deref() == Some(VENUE))
        .map(|a| a.id)
    else {
        return Vec::new();
    };
    entries
        .iter()
        .filter_map(|e| match e {
            TraceEntry::Handled {
                at,
                target,
                reports,
                ..
            } if *target == venue => Some((at.tick, reports)),
            _ => None,
        })
        .flat_map(|(tick, reports)| {
            reports
                .iter()
                .filter(|r| r.channel == CHANNEL)
                .filter_map(move |r| Trade::decode(tick, r.payload.as_deref()?))
        })
        .collect()
}

/// An owner's name, or its identity as text for one the scenario does not name.
pub fn owner_name(scenario: &ScenarioSummary, id: u32) -> String {
    scenario
        .actors
        .iter()
        .find(|a| a.id == id)
        .map_or_else(|| id.to_string(), |a| a.name.clone())
}

#[cfg(test)]
mod tests;
