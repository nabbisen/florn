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
use crate::market::actions::{MODEL_PRICE, TRADING};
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

/// The fields and columns of a market inspection that are quantities in lots.
const IN_LOTS: [&str; 6] = [
    "quantity",
    "last-quantity",
    "volume",
    "max-order",
    "max-position",
    "max-size",
];

/// What the inspector says of a number of the market's inspection beyond its digits (rule 4): a
/// position and a profit and loss carry their sign and a word, a quantity the word for lots. None
/// for any other field or column: a price or an amount of money is written as it is, and a count
/// is a count.
pub fn inspected(name: &str, a: &Amount) -> Option<Phrase> {
    match name {
        "position" => Some(position(a.value)),
        "profit-and-loss" => Some(profit(&Profit::Amount(a.clone()))),
        n if IN_LOTS.contains(&n) => u64::try_from(a.value).ok().map(lots),
        _ => None,
    }
}

/// The words of the market's inspections: the field or a table's column, the value the market
/// declares there as one of a fixed set, and the key of its word. **No other text is a word**: an
/// `owner` and an `instrument` are names the scenario declares, and are shown as written (RFC 017
/// rule 11), so that an agent named `open` stays `open` in every language.
pub const WORDS: [(&str, &str, &str); 20] = [
    ("kind", "venue", "inspect.word.venue"),
    ("kind", "session", "inspect.word.session"),
    ("kind", "flow", "inspect.word.flow"),
    ("kind", "market", "inspect.word.market"),
    ("trading", "open", "inspect.word.open"),
    ("trading", "halted", "inspect.word.halted"),
    ("state", "faulted", "inspect.word.faulted"),
    ("state", "cancel-sent", "inspect.word.cancel-sent"),
    ("state", "in-flight", "inspect.word.in-flight"),
    ("state", "resting", "inspect.word.resting"),
    ("side", "buy", "inspect.word.buy"),
    ("side", "sell", "inspect.word.sell"),
    ("side", "bid", "inspect.word.bid"),
    ("side", "ask", "inspect.word.ask"),
    ("price", "market", "inspect.word.market"),
    ("last-reason", "halted", "inspect.reason.halted"),
    ("last-reason", "price-bound", "inspect.reason.price-bound"),
    (
        "last-reason",
        "position-limit",
        "inspect.reason.position-limit",
    ),
    ("last-reason", "cash-range", "inspect.reason.cash-range"),
    ("last-reason", "in-flight", "inspect.reason.in-flight"),
];

/// What the inspector says of a text of the market's inspection: the word of a value of a fixed
/// set, or that a session has no price to be valued at. None for any other, which is shown as
/// written.
pub fn inspected_word(name: &str, text: &str) -> Option<Phrase> {
    if name == "profit-and-loss" {
        return (text == "no price yet").then(|| profit(&Profit::NoPriceYet));
    }
    WORDS
        .iter()
        .find(|(field, value, _)| *field == name && *value == text)
        .map(|(_, _, key)| Phrase::new(key))
}

/// What an intervention or a scheduled change of the market does, in words (RFC 015 rule 16):
/// `kind` as the Host names it, `content` its fields as written. A view that was not told the
/// fields says what kind of change it is. None for a kind that is not the market's.
pub fn change(kind: &str, content: &[(String, String)]) -> Option<Phrase> {
    let of = |name: &str| {
        content
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    };
    match kind {
        TRADING => Some(Phrase::new(match of("state") {
            Some("halted") => "market.did.halt",
            Some("open") => "market.did.resume",
            _ => "market.did.trading",
        })),
        MODEL_PRICE => Some(match of("price") {
            Some(p) => Phrase::new("market.did.model-price").with("price", spaced(p)),
            None => Phrase::new("market.did.model-price.unsaid"),
        }),
        _ => None,
    }
}

/// A price as it was written, `110.00CR`, with the space a price is shown with.
fn spaced(price: &str) -> String {
    match price.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')) {
        Some(i) if i > 0 => format!("{} {}", &price[..i], price[i..].trim_start()),
        _ => price.to_string(),
    }
}

/// Every key the market's phrases use: the catalogue holds each in both languages.
pub const KEYS: [&str; 31] = [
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
    "market.did.halt",
    "market.did.resume",
    "market.did.trading",
    "market.did.model-price",
    "market.did.model-price.unsaid",
];

#[cfg(test)]
mod tests;
