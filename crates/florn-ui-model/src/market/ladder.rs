//! The book ladder (RFC 017 rules 2 and 6): the best five price levels of each side with their
//! quantity, sells above and buys below, the spread between them and the trading state. It is
//! the tables `bids` and `asks` of the venue's inspection (RFC 016 rule 14), read as they stand
//! and never recomputed, so the ladder, the profit and loss table and the inspector always show
//! the same digits. The number of orders at a level is in the full depth, on request, not here.
use florn_control::message::{InspectValue, Inspection};

use crate::market::{cell_count, field};

/// The levels each side shows (RFC 017 rule 6; its first open question is whether five suffice).
pub const BEST: usize = 5;

/// One price level: the price in whole steps and the lots resting there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Level {
    pub price: i64,
    pub quantity: u64,
}

/// The ladder.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ladder {
    /// The asks as they are drawn, from the farthest from the market down to the best: sells
    /// above, so the best ask is the last row and the best bid the first of `buys`.
    pub sells: Vec<Level>,
    /// The bids, from the best down.
    pub buys: Vec<Level>,
    /// The best ask less the best bid, in whole steps, when both sides have a level.
    pub spread: Option<i64>,
    /// Trading is halted (the word is the shell's).
    pub halted: bool,
}

fn side(inspection: &Inspection, name: &str) -> Vec<Level> {
    let Some(InspectValue::Table(t)) = field(inspection, name) else {
        return Vec::new();
    };
    t.rows
        .iter()
        .take(BEST)
        .filter_map(|row| {
            Some(Level {
                price: cell_count(row.first()?)?,
                quantity: u64::try_from(cell_count(row.get(1)?)?).ok()?,
            })
        })
        .collect()
}

impl Ladder {
    /// The ladder of the venue's inspection: the best levels of each side, best first, as the
    /// venue lists them.
    pub fn of(venue: &Inspection) -> Self {
        let buys = side(venue, "bids");
        let mut sells = side(venue, "asks");
        let spread = match (sells.first(), buys.first()) {
            (Some(ask), Some(bid)) => Some(ask.price.saturating_sub(bid.price)),
            _ => None,
        };
        // The best ask is nearest the spread, so it is drawn last.
        sells.reverse();
        let halted =
            matches!(field(venue, "trading"), Some(InspectValue::Text(t)) if t == "halted");
        Self {
            sells,
            buys,
            spread,
            halted,
        }
    }

    /// Both sides are empty: nothing rests on the book.
    pub fn is_empty(&self) -> bool {
        self.sells.is_empty() && self.buys.is_empty()
    }
}

#[cfg(test)]
mod tests;
