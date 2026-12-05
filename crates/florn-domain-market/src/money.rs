//! Money (RFC 015 rules 5 and 6): a price is a whole number of price steps, an integer, and its
//! text is that count times the price step, written by integer arithmetic.

use florn_control::message::Scale;
use florn_model::Quantity;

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
    /// The step as an inspection's scale, with the places it is written with.
    scale: Scale,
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
        let written = written.trim();
        // The places of the value: at most 18, by the check above.
        let least = value.exponent.min(0).unsigned_abs();
        // The places as written, which the value alone no longer says (`0.10`), as many as 18
        // places and the scale's 64 bits hold: only trailing zeros can be beyond them.
        let mut places = places_written(written.strip_suffix(q.unit.as_str())?)
            .clamp(least, PLACES.unsigned_abs());
        let digits = loop {
            let at = value.exponent + i32::try_from(places).ok()?;
            let digits = 10u128
                .checked_pow(u32::try_from(at).ok()?)
                .and_then(|p| value.mantissa.checked_mul(p))
                .and_then(|d| u64::try_from(d).ok());
            match digits {
                Some(d) => break d,
                None => places = places.checked_sub(1).filter(|p| *p >= least)?,
            }
        };
        Some(Self {
            written: written.to_string(),
            scale: Scale {
                digits,
                places: u8::try_from(places).ok()?,
            },
        })
    }

    /// The step as the scenario writes it.
    pub fn written(&self) -> &str {
        &self.written
    }

    /// The step as the scale of an inspection's amounts.
    pub fn scale(&self) -> Scale {
        self.scale
    }

    /// The number of `steps` price steps, without the currency, with the places of the step:
    /// `10050` steps of `0.01` are `100.50`.
    pub fn number(&self, steps: i64) -> String {
        self.scale.number(steps)
    }
}

/// The decimal places a number is written with: `2` for `0.10`, `0.5e-1` and `10e-2`.
fn places_written(number: &str) -> u32 {
    let (digits, exponent) = match number.split_once(['e', 'E']) {
        // An exponent beyond the type's is one the quantity's parser has refused.
        Some((d, e)) => (d, e.parse::<i64>().unwrap_or(0)),
        None => (number, 0),
    };
    let fraction = digits.split_once('.').map_or(0, |(_, f)| f.len());
    let places = i64::try_from(fraction)
        .unwrap_or(i64::MAX)
        .saturating_sub(exponent);
    u32::try_from(places.max(0)).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests;
