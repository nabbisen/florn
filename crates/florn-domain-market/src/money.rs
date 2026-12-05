//! Money (RFC 015 rules 5 and 6): a price is a whole number of price steps, an integer, and its
//! text is that count times the price step, written by integer arithmetic.

use florn_model::{Decimal, Quantity};

/// The most decimal places of a price step, and the power of ten it may not exceed: a step an
/// inspection's scale holds exactly (a 64-bit multiplier and the decimal places).
const PLACES: i32 = 18;
const LARGEST: u128 = 1_000_000_000_000_000_000;

/// The ends of the range, as a person would write them.
pub(crate) const SMALLEST_STEP: &str = "0.000000000000000001";
pub(crate) const LARGEST_STEP: &str = "1000000000000000000";

/// An instrument's price step: a positive exact decimal of the instrument's currency.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PriceStep {
    /// As the scenario writes it (`0.01CR`): what a price is converted against.
    written: String,
    value: Decimal,
}

impl PriceStep {
    /// The step of a quantity already known to be in the instrument's currency; `None` when it
    /// is not above zero, has more than 18 decimal places or is above 10¹⁸.
    pub(crate) fn new(written: &str, q: &Quantity) -> Option<Self> {
        let value = q.number.normalised();
        if q.negative || value.mantissa == 0 || value.exponent < -PLACES || value.mantissa > LARGEST
        {
            return None;
        }
        let mut whole = value.mantissa;
        for _ in 0..value.exponent.max(0) {
            whole = whole.checked_mul(10).filter(|w| *w <= LARGEST)?;
        }
        Some(Self {
            written: written.trim().to_string(),
            value,
        })
    }

    /// The step as the scenario writes it.
    pub fn written(&self) -> &str {
        &self.written
    }

    /// The number of `steps` price steps, without the currency: `10050` steps of `0.01` are
    /// `100.5`.
    pub fn number(&self, steps: i64) -> String {
        // |steps| ≤ 2^63 and the mantissa ≤ 10^18: the product is below 2^127.
        let amount = Decimal {
            mantissa: u128::from(steps.unsigned_abs()) * self.value.mantissa,
            exponent: self.value.exponent,
        };
        let sign = if steps < 0 && amount.mantissa != 0 {
            "-"
        } else {
            ""
        };
        format!("{sign}{}", amount.normalised().shortest())
    }
}

#[cfg(test)]
mod tests;
