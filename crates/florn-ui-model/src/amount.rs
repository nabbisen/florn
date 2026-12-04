//! Exact amounts as text (RFC 015 finding C-2 (d); RFC 017 rules 3 and 4): decimal arithmetic on
//! integers from the value to the digits, so that what is shown is what the domain holds. The text
//! is the same in every language: no grouping, a point before the decimals, and the unit's symbol
//! as the scenario writes it (RFC 007 rule 19).

use florn_control::message::{Amount, Scale};

/// `value` times `scale`, with as many decimals as the scale has places and its sign when it is
/// below zero: `10050` at `0.01` is `100.50`.
pub fn amount_number(value: i64, scale: Scale) -> String {
    // 2^63 times less than 2^64 fits 128 bits.
    let product = u128::from(value.unsigned_abs()) * u128::from(scale.digits);
    let places = usize::from(scale.places);
    let digits = format!("{product:0>width$}", width = places + 1);
    let (whole, decimals) = digits.split_at(digits.len() - places);
    let sign = if value < 0 && product != 0 { "-" } else { "" };
    if decimals.is_empty() {
        format!("{sign}{whole}")
    } else {
        format!("{sign}{whole}.{decimals}")
    }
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

#[cfg(test)]
mod tests;
