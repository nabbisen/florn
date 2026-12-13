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
use crate::market::bars::Direction;
use crate::market::profit::Profit;
use crate::time::time_text;

/// The sentence of a quantity by its plural form (RFC 007 rules 15 and 16: whole sentences, no
/// plural formed by concatenation): the key of the form one has, `.one` for exactly one and
/// `.other` for any other count. The catalogue holds both forms in both languages (Japanese says
/// the same in each), so that the two files keep one set of keys.
pub fn plural(key: &'static str, n: u64) -> &'static str {
    const FORMS: [(&str, &str, &str); 3] = [
        ("market.lots", "market.lots.one", "market.lots.other"),
        (
            "market.position.long",
            "market.position.long.one",
            "market.position.long.other",
        ),
        (
            "market.position.short",
            "market.position.short.one",
            "market.position.short.other",
        ),
    ];
    let (_, one, other) = FORMS
        .iter()
        .find(|(base, _, _)| *base == key)
        .copied()
        .unwrap_or((key, key, key));
    if n == 1 { one } else { other }
}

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

    /// The values as the shell puts them into the sentence: a value named `time` holds a tick and
    /// is written as an instant, in the unit its size calls for, for a run whose tick is
    /// `seconds_per_tick` long (RFC 017 rule 6: "its time"); every other value is as it is.
    pub fn said(&self, seconds_per_tick: f64) -> Vec<(&'static str, String)> {
        self.values
            .iter()
            .map(|(name, value)| match (*name, value.parse::<u64>()) {
                ("time", Ok(tick)) => (*name, time_text(tick, seconds_per_tick)),
                _ => (*name, value.clone()),
            })
            .collect()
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
    Phrase::new(plural("market.lots", n)).with("n", n.to_string())
}

/// A position: its sign and a word, zero included.
pub fn position(lots: i64) -> Phrase {
    let (key, n) = match lots {
        0 => ("market.position.flat", "0".to_string()),
        l if l > 0 => (
            plural("market.position.long", l.unsigned_abs()),
            format!("+{l}"),
        ),
        l => (
            plural("market.position.short", l.unsigned_abs()),
            l.to_string(),
        ),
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

/// A volume in lots, with "≈" before it when a report it was made of had 2^24 lots or more
/// (RFC 017 rule 3: exact or marked, never marked when it is exact): `approximate` is the bar's
/// flag, and a sum of volumes each below 2^24 is an exact integer.
pub fn volume(lots: u64, approximate: bool) -> Phrase {
    let n = if approximate {
        format!("≈{lots}")
    } else {
        lots.to_string()
    };
    Phrase::new(plural("market.lots", lots)).with("n", n)
}

/// The way a bar moved, in a word (rule 7: never by colour alone).
pub fn direction(d: Direction) -> Phrase {
    Phrase::new(match d {
        Direction::Rise => "market.direction.rise",
        Direction::Fall => "market.direction.fall",
        Direction::Unchanged => "market.direction.unchanged",
    })
}

/// A faulted row's word and its time. The value `time` is a tick, which [`Phrase::said`] writes as
/// the shell writes every instant: at a tick of one nanosecond a fault at one minute is `60 s`,
/// not "tick 60000000000".
pub fn faulted(tick: u64) -> Phrase {
    Phrase::new("market.faulted").with("time", tick.to_string())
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
pub const KEYS: [&str; 26] = [
    "market.lots.one",
    "market.lots.other",
    "market.position.long.one",
    "market.position.long.other",
    "market.position.short.one",
    "market.position.short.other",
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
    "market.series.trades",
];

#[cfg(test)]
mod tests;
