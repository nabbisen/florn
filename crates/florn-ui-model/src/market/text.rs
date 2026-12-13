//! The market's numbers as words (RFC 017 rule 4; RFC 007 rule 19). Money is **text made by
//! integer arithmetic** in the instrument's currency, with the symbol untranslated and no float on
//! the way: `100.50 CR`, never `10050`. A quantity is a whole number of lots with the word for
//! lots. A position and a profit and loss **always carry their sign and a word**: `+12 lots
//! (long)`, `-3 lots (short)`, `0 lots (flat)`, `+40.00 CR (gain)`, `-12.50 CR (loss)`,
//! `0.00 CR (even)`. A volume from 2^24 lots is written with "≈" before it.
//!
//! The model decides no word. A [`Phrase`] is the key of a sentence of the catalogue
//! (`label.<key>`, English and Japanese) and the values to put into its `{placeholders}`; the
//! numbers inside are language-independent (no grouping, a full stop before the decimals, an ASCII
//! `-`), so a copied value reads as a number elsewhere. Words that stand alone, such as the rise of
//! a bar, are phrases with no values.
use florn_control::message::Amount;

use crate::amount::amount_number;
use crate::market::bars::{Direction, EXACT_BELOW};
use crate::market::profit::Profit;

/// A sentence of the catalogue with its values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Phrase {
    /// The catalogue's `label.` key without the prefix.
    pub key: &'static str,
    pub values: Vec<(&'static str, String)>,
}

impl Phrase {
    fn new(key: &'static str) -> Self {
        Self {
            key,
            values: Vec::new(),
        }
    }

    fn with(mut self, name: &'static str, value: String) -> Self {
        self.values.push((name, value));
        self
    }
}

/// An amount with its unit and its sign: `+40.00 CR` for a gain, `-12.50 CR`, `0.00 CR`.
pub fn signed_money(a: &Amount) -> String {
    let number = amount_number(a.value, a.scale);
    let signed = if a.value > 0 {
        format!("+{number}")
    } else {
        number
    };
    if a.unit.is_empty() {
        signed
    } else {
        format!("{signed} {}", a.unit)
    }
}

/// A whole number of lots: `12 lots`.
pub fn lots(n: u64) -> Phrase {
    Phrase::new("market.lots").with("n", n.to_string())
}

/// A position: its sign and a word, zero included.
pub fn position(lots: i64) -> Phrase {
    let (key, n) = match lots {
        0 => ("market.position.flat", "0".to_string()),
        l if l > 0 => ("market.position.long", format!("+{l}")),
        l => ("market.position.short", l.to_string()),
    };
    Phrase::new(key).with("n", n)
}

/// A profit and loss: the signed amount and a word, zero included; "no price yet" before the first
/// trade, never zero.
pub fn profit(p: &Profit) -> Phrase {
    match p {
        Profit::NoPriceYet => Phrase::new("market.profit.none"),
        Profit::Amount(a) => {
            let key = match a.value {
                0 => "market.profit.even",
                v if v > 0 => "market.profit.gain",
                _ => "market.profit.loss",
            };
            Phrase::new(key).with("amount", signed_money(a))
        }
    }
}

/// A volume in lots, with "≈" before it from 2^24 on (RFC 017 rule 3).
pub fn volume(lots: u64) -> Phrase {
    let n = if lots >= EXACT_BELOW {
        format!("≈{lots}")
    } else {
        lots.to_string()
    };
    Phrase::new("market.lots").with("n", n)
}

/// The way a bar moved, in a word (rule 7: never by colour alone).
pub fn direction(d: Direction) -> Phrase {
    Phrase::new(match d {
        Direction::Rise => "market.direction.rise",
        Direction::Fall => "market.direction.fall",
        Direction::Unchanged => "market.direction.unchanged",
    })
}

/// A faulted row's word and its time.
pub fn faulted(tick: u64) -> Phrase {
    Phrase::new("market.faulted").with("tick", tick.to_string())
}

/// The bar in progress (rule 1): its label in the chart and its table.
pub fn in_progress() -> Phrase {
    Phrase::new("market.bar.in-progress")
}

/// A span with no trade: a row of the twin table (rule 3).
pub fn no_trade() -> Phrase {
    Phrase::new("market.bar.no-trade")
}

/// The heading of the flows' rows (rule 6): the model's own, not an agent's.
pub fn flows_heading() -> Phrase {
    Phrase::new("market.flows.heading")
}

/// The trading state when it is halted (rule 6).
pub fn halted() -> Phrase {
    Phrase::new("market.halted")
}

/// A trade between an owner and itself (RFC 016 rule 8): the owner's name.
pub fn itself(owner: &str) -> Phrase {
    Phrase::new("market.trade.itself").with("owner", owner.to_string())
}

/// Every key the market's phrases use: the catalogue holds each in both languages.
pub const KEYS: [&str; 22] = [
    "market.lots",
    "market.position.long",
    "market.position.short",
    "market.position.flat",
    "market.profit.gain",
    "market.profit.loss",
    "market.profit.even",
    "market.profit.none",
    "market.direction.rise",
    "market.direction.fall",
    "market.direction.unchanged",
    "market.faulted",
    "market.bar.in-progress",
    "market.bar.no-trade",
    "market.flows.heading",
    "market.halted",
    "market.trade.itself",
    "market.series.open",
    "market.series.high",
    "market.series.low",
    "market.series.close",
    "market.series.volume",
];

#[cfg(test)]
mod tests;
