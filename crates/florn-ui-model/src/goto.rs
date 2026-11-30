//! The target of "Go to…" (RFC 009 rule 19): a number of ticks, or a time with its unit (`1s`,
//! `250ms`), read as RFC 004 rule 23 reads a quantity and converted as rule 25 converts a time: by
//! exact decimal arithmetic, to a whole number of the scenario's ticks, or refused at the field.
//!
//! The view model depends on the control interface only, so the conversion is written here, in
//! integers; a test of this crate compares it with the core's own (`florn_model::Quantity`) over a
//! table of texts, so that the two cannot drift.

/// Why a target is refused at the field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    /// Nothing was written.
    Empty,
    /// Not a number of ticks and not a time with a time unit (`s`, `ms`, `us`, `ns`, `ps`, `fs`).
    NotATime,
    /// A number with a point or an exponent but no unit: `1.5` is not a count of ticks.
    NeedsUnit,
    /// A time that is not a whole number of ticks of this scenario (`1.5ns` at a tick of `1ns`).
    NotWholeTicks,
    /// More than the 64 bits of ticks a run can have, or a number too long to read.
    OutOfRange,
}

/// The largest magnitude of a normalised exponent that is accepted (the core's `MAX_EXPONENT`).
const MAX_EXPONENT: i64 = 1000;

/// The exponent of a time unit in femtoseconds (RFC 004 rule 25).
fn unit_exponent(unit: &str) -> Option<i64> {
    Some(match unit {
        "s" => 15,
        "ms" => 12,
        "us" | "µs" => 9,
        "ns" => 6,
        "ps" => 3,
        "fs" => 0,
        _ => return None,
    })
}

/// The tick `1ns`, `1ps` or `1fs` as the exponent of its length in femtoseconds.
fn tick_exponent(tick: &str) -> Option<i64> {
    match tick {
        "1ns" => Some(6),
        "1ps" => Some(3),
        "1fs" => Some(0),
        _ => None,
    }
}

/// The tick a person asked for: `text` is a count of ticks or a time, `tick` is the scenario's tick
/// length as written (`1ns`).
pub fn target_ticks(text: &str, tick: &str) -> Result<u64, Problem> {
    let t = text.trim();
    if t.is_empty() {
        return Err(Problem::Empty);
    }
    // Only digits: a count of ticks, as before.
    if t.bytes().all(|b| b.is_ascii_digit()) {
        return t.parse::<u64>().map_err(|_| Problem::OutOfRange);
    }
    let tick_exp = tick_exponent(tick).ok_or(Problem::NotATime)?;
    let bytes = t.as_bytes();
    // The number: digits with at most one point, then an exponent only when a digit follows it.
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    let int_end = i;
    let mut frac = "";
    if i < bytes.len() && bytes[i] == b'.' {
        let start = i + 1;
        let mut j = start;
        while j < bytes.len() && bytes[j].is_ascii_digit() {
            j += 1;
        }
        frac = &t[start..j];
        i = j;
    }
    let int = &t[..int_end];
    if int.is_empty() && frac.is_empty() {
        return Err(Problem::NotATime);
    }
    let mut exp: i64 = 0;
    if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
        let mut j = i + 1;
        let negative = j < bytes.len() && bytes[j] == b'-';
        if j < bytes.len() && (bytes[j] == b'-' || bytes[j] == b'+') {
            j += 1;
        }
        let start = j;
        while j < bytes.len() && bytes[j].is_ascii_digit() {
            j += 1;
        }
        if j > start {
            let magnitude = t[start..j]
                .bytes()
                .fold(0i64, |v, b| (v * 10 + i64::from(b - b'0')).min(1 << 40));
            exp = if negative { -magnitude } else { magnitude };
            i = j;
        }
    }
    let unit = &t[i..];
    if unit.is_empty() {
        return Err(Problem::NeedsUnit);
    }
    let unit_exp = unit_exponent(unit).ok_or(Problem::NotATime)?;
    let digits = format!("{int}{frac}");
    let mut mantissa: u128 = digits.parse().map_err(|_| Problem::OutOfRange)?;
    let mut exponent = exp - frac.len() as i64;
    if mantissa == 0 {
        return Ok(0);
    }
    while mantissa.is_multiple_of(10) {
        mantissa /= 10;
        exponent += 1;
    }
    if exponent.abs() > MAX_EXPONENT {
        return Err(Problem::OutOfRange);
    }
    // The value in ticks is mantissa × 10^shift: whole when shift is not below zero.
    let shift = exponent + unit_exp - tick_exp;
    if shift < 0 {
        return Err(Problem::NotWholeTicks);
    }
    let mut v = mantissa;
    for _ in 0..shift {
        v = v.checked_mul(10).ok_or(Problem::OutOfRange)?;
    }
    u64::try_from(v).map_err(|_| Problem::OutOfRange)
}

#[cfg(test)]
mod tests;
