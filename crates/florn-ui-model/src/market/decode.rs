//! A market message as the inspector shows it (OBS-006; RFC 017 rule 4). The domain decodes the
//! bytes of a message by the layouts of RFC 015 rule 12 and names each field; a price there is its
//! count of price steps, which only the instrument turns into money. **A price in the inspector is
//! an amount with the price step, `100.50 CR`, never a count of steps** (`10050`): the view model
//! writes it here, by decimal arithmetic, from the instrument the venue's inspection gives.
use crate::amount::amount_text;
use crate::market::Instrument;
use crate::market::text::{self, Phrase};

/// The protocol a market message is decoded by (the domain's name).
pub const PROTOCOL: &str = "market";

/// The fields whose value is one price in steps.
const PRICES: [&str; 3] = ["price", "min-price", "max-price"];
/// The fields whose value is a level, `<price> × <quantity>`, or `none`.
const LEVELS: [&str; 3] = ["bid", "ask", "last"];
/// The fields whose value is a quantity in lots.
const QUANTITIES: [&str; 4] = ["quantity", "remaining", "max-order", "max-position"];

/// A decoded message's fields with their quantities in words (RFC 017 rule 4: a quantity is a
/// whole number of lots with the word for lots): `say` writes a phrase in the person's language.
pub fn said(fields: &[(String, String)], say: impl Fn(&Phrase) -> String) -> Vec<(String, String)> {
    let lots = |v: &str| v.parse::<u64>().ok().map(|n| say(&text::lots(n)));
    fields
        .iter()
        .map(|(name, value)| {
            let text = if QUANTITIES.contains(&name.as_str()) {
                lots(value)
            } else if LEVELS.contains(&name.as_str()) {
                value
                    .split_once(" × ")
                    .and_then(|(price, quantity)| Some(format!("{price} × {}", lots(quantity)?)))
            } else {
                None
            };
            (name.clone(), text.unwrap_or_else(|| value.clone()))
        })
        .collect()
}

fn money(instrument: &Instrument, steps: &str) -> Option<String> {
    steps
        .parse::<i64>()
        .ok()
        .map(|n| amount_text(&instrument.money(n)))
}

/// The fields of a decoded message with its prices written as amounts. A value that is not a
/// count (`none`, a market order's price) is as it is.
pub fn priced(fields: &[(String, String)], instrument: &Instrument) -> Vec<(String, String)> {
    fields
        .iter()
        .map(|(name, value)| {
            let text = if PRICES.contains(&name.as_str()) {
                money(instrument, value)
            } else if LEVELS.contains(&name.as_str()) {
                value.split_once(" × ").and_then(|(price, quantity)| {
                    Some(format!("{} × {quantity}", money(instrument, price)?))
                })
            } else {
                None
            };
            (name.clone(), text.unwrap_or_else(|| value.clone()))
        })
        .collect()
}

#[cfg(test)]
mod tests;
