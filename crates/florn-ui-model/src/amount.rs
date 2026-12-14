//! Exact amounts as text (RFC 015 finding C-2 (d); RFC 017 rules 3 and 4): decimal arithmetic on
//! integers from the value to the digits, so that what is shown is what the domain holds. The text
//! is the same in every language: no grouping, a point before the decimals, and the unit's symbol
//! as the scenario writes it (RFC 007 rule 19).

use florn_control::message::{Amount, Scale};

/// `value` times `scale`, with as many decimals as the scale has places and its sign when it is
/// below zero: `10050` at `0.01` is `100.50`. The one writer of an amount, [`Scale::number`].
pub fn amount_number(value: i64, scale: Scale) -> String {
    scale.number(value)
}

/// The amount with its unit after it, when it has one: `100.50 CR`.
pub fn amount_text(amount: &Amount) -> String {
    let number = amount_number(amount.value, amount.scale);
    if amount.unit.is_empty() {
        number
    } else {
        format!("{number} {}", amount.unit)
    }
}

/// An amount as the inspector says it: a count of ticks is also said as a time in the run's tick
/// (`20000000 ticks (20 ms)`, RFC 014 rule 9), every other amount as `amount_text` says it.
pub fn amount_in_run(amount: &Amount, seconds_per_tick: f64) -> String {
    let text = amount_text(amount);
    if amount.unit == "ticks"
        && amount.scale
            == (Scale {
                digits: 1,
                places: 0,
            })
    {
        let seconds = amount.value as f64 * seconds_per_tick;
        format!("{text} ({})", crate::time::seconds_text(seconds))
    } else {
        text
    }
}

#[cfg(test)]
mod tests;
