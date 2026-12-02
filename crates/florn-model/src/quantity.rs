//! Quantities: one token, a decimal number followed by a unit (RFC 004 §4). Time is converted to
//! ticks with exact decimal arithmetic (rule 25); bytes with binary units (rule 26); every other
//! unit belongs to a domain (rule 27). A number is written back in its shortest form (RFC 001
//! rule 63): the canonical encoding writes the number text produced by [`Decimal::shortest`].

use std::fmt;

/// The tick length a scenario declares (RFC 001 rule 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TickLength {
    Ns,
    Ps,
    Fs,
}

impl TickLength {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "1ns" => Some(Self::Ns),
            "1ps" => Some(Self::Ps),
            "1fs" => Some(Self::Fs),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ns => "1ns",
            Self::Ps => "1ps",
            Self::Fs => "1fs",
        }
    }
    /// The tick length in femtoseconds, as a power of ten.
    /// The exponent of the tick's length in femtoseconds: `ns` is 6, `ps` 3, `fs` 0.
    pub fn femto_exponent(self) -> u32 {
        match self {
            Self::Ns => 6,
            Self::Ps => 3,
            Self::Fs => 0,
        }
    }
    pub fn as_quantity(self) -> (String, String) {
        ("1".into(), self.as_str()[1..].into())
    }
}

/// An exact decimal: `mantissa × 10^exponent`, with the mantissa free of trailing zeros when
/// normalised. Large enough for every duration a scenario can express (RFC 001 rule 2's longest run
/// at 1 fs is 5.1 hours = 1.8 × 10¹⁹ fs; u128 holds 3.4 × 10³⁸).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decimal {
    pub mantissa: u128,
    pub exponent: i32,
}

/// Why a decimal is refused. Crate-internal: the public parsers say `None` or `Malformed`, and the
/// manifest parser asks for the reason to name the field with the right code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DecimalRefusal {
    /// Not a decimal.
    Malformed,
    /// A decimal whose exponent, once normalised, lies beyond [`Decimal::MAX_EXPONENT`], or whose
    /// digits do not fit the mantissa.
    OutOfRange,
}

/// A value in units of a power of ten: see [`Decimal::scaled`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scaled {
    Whole(u128),
    /// Digits below the unit.
    Fraction,
    /// Whole, but beyond a `u128`.
    TooLarge,
}

impl Decimal {
    /// The largest magnitude of a normalised exponent that is accepted (SEC-005: nothing is
    /// allocated from a number the input chose). A decimal is at most 39 digits of mantissa and an
    /// exponent of this size, so its shortest text is at most about 1,050 characters. The range of
    /// a 64-bit float, the widest thing a quantity is converted to, is within 330.
    pub const MAX_EXPONENT: i32 = 1000;

    /// Parse `123`, `0.5`, `1e-3`, `2.5E6`. No sign, no spaces, at least one digit. `None` for
    /// a text that is no decimal, for one whose exponent is beyond [`Self::MAX_EXPONENT`] and for
    /// one of more than 39 significant digits (the mantissa is a `u128`).
    pub fn parse(text: &str) -> Option<Self> {
        Self::parse_classified(text).ok()
    }

    pub(crate) fn parse_classified(text: &str) -> Result<Self, DecimalRefusal> {
        use DecimalRefusal::{Malformed, OutOfRange};
        let (num, exp_text) = match text.find(['e', 'E']) {
            Some(i) => (&text[..i], Some(&text[i + 1..])),
            None => (text, None),
        };
        if num.is_empty() {
            return Err(Malformed);
        }
        let (int, frac) = match num.find('.') {
            Some(i) => (&num[..i], &num[i + 1..]),
            None => (num, ""),
        };
        if (int.is_empty() && frac.is_empty())
            || !int.bytes().all(|b| b.is_ascii_digit())
            || !frac.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(Malformed);
        }
        // The exponent as written, saturated: its digits may be any number of them, and a value
        // far beyond the bound is out of range, not malformed.
        let exp: i64 = match exp_text {
            None => 0,
            Some(t) => {
                let (negative, digits) = match t.as_bytes().first() {
                    Some(b'-') => (true, &t[1..]),
                    Some(b'+') => (false, &t[1..]),
                    _ => (false, t),
                };
                if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(Malformed);
                }
                let magnitude = digits
                    .bytes()
                    .fold(0i64, |v, b| (v * 10 + i64::from(b - b'0')).min(1 << 40));
                if negative { -magnitude } else { magnitude }
            }
        };
        // The digits are all decimal digits here, so the only way to fail is to exceed what the
        // mantissa holds (39 digits): a number, too large, not a text that is no number.
        let digits = format!("{int}{frac}");
        let mantissa: u128 = if digits.is_empty() {
            0
        } else {
            digits.parse().map_err(|_| OutOfRange)?
        };
        let exponent = exp - frac.len() as i64;
        let d = Self {
            mantissa,
            exponent: exponent.clamp(i64::from(i32::MIN) / 2, i64::from(i32::MAX) / 2) as i32,
        }
        .normalised();
        if d.exponent.unsigned_abs() > Self::MAX_EXPONENT as u32 {
            return Err(OutOfRange);
        }
        Ok(d)
    }
    pub fn normalised(mut self) -> Self {
        if self.mantissa == 0 {
            self.exponent = 0;
            return self;
        }
        while self.mantissa.is_multiple_of(10) {
            self.mantissa /= 10;
            self.exponent += 1;
        }
        self
    }
    /// The value as an integer multiple of `10^unit_exponent`, if it is whole at that scale and
    /// fits a `u128`; `None` for both a value with digits below the unit and one too large. The
    /// crate's own callers that must tell them apart use `scaled`.
    pub fn as_integer_at(self, unit_exponent: i32) -> Option<u128> {
        match self.scaled(unit_exponent) {
            Scaled::Whole(v) => Some(v),
            Scaled::Fraction | Scaled::TooLarge => None,
        }
    }

    /// The value in units of `10^unit_exponent`: whole, with digits below the unit, or whole but
    /// beyond a `u128`. The multiplication stops at the first overflow, so the work is bounded by
    /// the digits of a `u128`, not by the exponent.
    pub(crate) fn scaled(self, unit_exponent: i32) -> Scaled {
        let d = self.normalised();
        // Zero is whole at every scale (RFC 004 rule 25): a normalised zero has the exponent 0,
        // which is no digit below the unit.
        if d.mantissa == 0 {
            return Scaled::Whole(0);
        }
        let shift = i64::from(d.exponent) - i64::from(unit_exponent);
        if shift < 0 {
            return Scaled::Fraction; // digits below the unit: not whole
        }
        let mut v = d.mantissa;
        for _ in 0..shift {
            match v.checked_mul(10) {
                Some(next) => v = next,
                None => return Scaled::TooLarge,
            }
        }
        Scaled::Whole(v)
    }
    /// `self × factor` by exact decimal arithmetic, rounded **once** to the nearest `f64`
    /// (RFC 001 rule 63; RFC 012 rule 5, finding F-13): the two mantissas are multiplied as
    /// digits, never as floats, and the result is read as one decimal number. A product that is
    /// not zero but rounds to zero, or that is beyond the largest `f64`, is a refusal; a
    /// subnormal result is a result.
    pub fn times_as_f64(self, factor: Decimal) -> Result<f64, FloatRefusal> {
        let (a, b) = (self.normalised(), factor.normalised());
        if a.mantissa == 0 || b.mantissa == 0 {
            return Ok(0.0);
        }
        let digits = multiply_digits(&a.mantissa.to_string(), &b.mantissa.to_string());
        let exponent = i64::from(a.exponent) + i64::from(b.exponent);
        let f: f64 = format!("{digits}e{exponent}")
            .parse()
            .map_err(|_| FloatRefusal::Overflow)?;
        if f.is_infinite() {
            Err(FloatRefusal::Overflow)
        } else if f == 0.0 {
            Err(FloatRefusal::Underflow)
        } else {
            Ok(f)
        }
    }

    /// Shortest decimal text that reads back as the same value: plain digits with a point where
    /// needed, never an exponent, no trailing zeros, no leading zeros but one before a point.
    /// The one exception is a value no parser produces, whose exponent is beyond
    /// [`Self::MAX_EXPONENT`]: it is written `<mantissa>e<exponent>`, so that the text is bounded
    /// whatever built the value.
    pub fn shortest(self) -> String {
        let d = self.normalised();
        if d.mantissa == 0 {
            return "0".into();
        }
        if d.exponent.unsigned_abs() > Self::MAX_EXPONENT as u32 {
            return format!("{}e{}", d.mantissa, d.exponent);
        }
        let digits = d.mantissa.to_string();
        if d.exponent >= 0 {
            format!("{digits}{}", "0".repeat(d.exponent as usize))
        } else {
            let frac = (-d.exponent) as usize;
            if frac >= digits.len() {
                format!("0.{}{digits}", "0".repeat(frac - digits.len()))
            } else {
                let (a, b) = digits.split_at(digits.len() - frac);
                format!("{a}.{b}")
            }
        }
    }
}

impl fmt::Display for Decimal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.shortest())
    }
}

/// Why a decimal cannot become a finite, nonzero `f64` (see [`Decimal::times_as_f64`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloatRefusal {
    /// Beyond the largest `f64`: it would be infinity.
    Overflow,
    /// Not zero, but nearer to zero than to the smallest `f64`: it would be zero.
    Underflow,
}

/// The product of two decimal digit strings (no sign, no leading zero), as digits.
fn multiply_digits(a: &str, b: &str) -> String {
    let (a, b): (Vec<u32>, Vec<u32>) = (
        a.bytes().rev().map(|d| u32::from(d - b'0')).collect(),
        b.bytes().rev().map(|d| u32::from(d - b'0')).collect(),
    );
    let mut cells = vec![0u32; a.len() + b.len()];
    for (i, x) in a.iter().enumerate() {
        let mut carry = 0;
        for (j, y) in b.iter().enumerate() {
            let t = cells[i + j] + x * y + carry;
            cells[i + j] = t % 10;
            carry = t / 10;
        }
        cells[i + b.len()] += carry;
    }
    while cells.len() > 1 && cells.last() == Some(&0) {
        cells.pop();
    }
    cells
        .iter()
        .rev()
        .map(|d| char::from(b'0' + *d as u8))
        .collect()
}

/// A quantity as parsed: the number, its sign and the unit text. The number is a magnitude; the
/// sign is only ever set by [`Quantity::parse_signed`] (RFC 004 rule 23, RFC 012 finding F-17), and
/// never for zero: `-0` is zero.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quantity {
    pub number: Decimal,
    pub unit: String,
    pub negative: bool,
}

/// Why a token is not a quantity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuantityError {
    /// The token is a bare number (no unit).
    MissingUnit,
    /// The token is not `number unit`.
    Malformed,
}

/// Why a token is refused, with the reason [`QuantityError`] does not carry (see
/// [`Quantity::classify`]). Not part of the stable API: it is public for the crates of this
/// workspace and may change in a release that is not a patch release.
#[doc(hidden)]
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum QuantityRefusal {
    MissingUnit,
    Malformed,
    /// A number and a unit, the number beyond what a quantity holds (an exponent past
    /// [`Decimal::MAX_EXPONENT`], or more than 39 significant digits): both as written and cut to
    /// 64 characters, so that the message about it is bounded.
    OutOfRange {
        number: String,
        unit: String,
    },
}

/// Why a "Go to" target is refused at the field (RFC 009 rule 19).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetRefusal {
    /// Nothing was written.
    Empty,
    /// Not a number of ticks and not a time with a time unit (`s`, `ms`, `us`, `ns`, `ps`, `fs`),
    /// or the scenario's tick is not one of the three.
    NotATime,
    /// A number with a point or an exponent but no unit: `1.5` is not a count of ticks.
    NeedsUnit,
    /// A time that is not a whole number of ticks of this scenario (`1.5ns` at a tick of `1ns`).
    NotWholeTicks,
    /// More than the 64 bits of ticks a run can have, or a number too long to read.
    OutOfRange,
}

/// The tick a person asked for: `text` is a count of ticks (digits only) or a time with its unit
/// (`1s`, `250ms`), read as rule 23 reads a quantity and converted as rule 25 converts a time, by
/// exact decimal arithmetic, to a whole number of the scenario's ticks. `tick` is the scenario's
/// tick length as written (`1ns`). This is the one conversion of a time typed by a person: the
/// view model and the host use it, and no front end keeps a copy.
pub fn target_ticks(text: &str, tick: &str) -> Result<u64, TargetRefusal> {
    let t = text.trim();
    if t.is_empty() {
        return Err(TargetRefusal::Empty);
    }
    // Only digits: a count of ticks.
    if t.bytes().all(|b| b.is_ascii_digit()) {
        return t.parse::<u64>().map_err(|_| TargetRefusal::OutOfRange);
    }
    let tick = TickLength::parse(tick).ok_or(TargetRefusal::NotATime)?;
    // A sign is never a time here, whatever follows it.
    if t.starts_with('-') {
        return Err(TargetRefusal::NotATime);
    }
    match Quantity::classify(t) {
        Err(QuantityRefusal::MissingUnit) => Err(TargetRefusal::NeedsUnit),
        // A number too long to read: out of range only when its unit is a time unit.
        Err(QuantityRefusal::OutOfRange { unit, .. }) => {
            if Quantity::time_unit_femto_exponent(&unit).is_some() {
                Err(TargetRefusal::OutOfRange)
            } else {
                Err(TargetRefusal::NotATime)
            }
        }
        Err(_) => Err(TargetRefusal::NotATime),
        Ok(q) => match q.to_ticks(tick) {
            Ok(Some(n)) => Ok(n),
            Ok(None) => Err(TargetRefusal::OutOfRange),
            Err(None) => Err(TargetRefusal::NotATime),
            Err(Some(_)) => Err(TargetRefusal::NotWholeTicks),
        },
    }
}

/// The most characters of a refused token that an error carries.
const SHOWN: usize = 64;

fn shown(text: &str) -> String {
    match text.char_indices().nth(SHOWN) {
        Some((i, _)) => format!("{}…", &text[..i]),
        None => text.to_string(),
    }
}

impl Quantity {
    /// Parse `5ms`, `0.5mH`, `1e-3s`, `24V`, `0.01USD`. A bare number is [`QuantityError::MissingUnit`].
    /// A number beyond what a quantity holds is [`QuantityError::Malformed`] here;
    /// [`Self::classify`] gives the reason, and the manifest parser reports `quantity.out-of-range`.
    pub fn parse(token: &str) -> Result<Self, QuantityError> {
        Self::classify(token).map_err(|e| match e {
            QuantityRefusal::MissingUnit => QuantityError::MissingUnit,
            QuantityRefusal::Malformed | QuantityRefusal::OutOfRange { .. } => {
                QuantityError::Malformed
            }
        })
    }

    /// [`Self::parse`] for a field that may be negative (a `real` quantity, RFC 004 rule 23): the
    /// token may begin with `-`, never `+`; `-0` is zero, with no sign.
    pub fn parse_signed(token: &str) -> Result<Self, QuantityError> {
        Self::classify_signed(token).map_err(|e| match e {
            QuantityRefusal::MissingUnit => QuantityError::MissingUnit,
            QuantityRefusal::Malformed | QuantityRefusal::OutOfRange { .. } => {
                QuantityError::Malformed
            }
        })
    }

    /// [`Self::parse`] with the reason it refuses. A front end names a field with the reason: a
    /// number out of range is `quantity.out-of-range`, a text that is no quantity is not. A sign
    /// is out of range here, for a field whose value cannot be negative (a time, a count): the
    /// refusal carries the token with its sign, `-0` included. Not part of the stable API: it is
    /// public for the crates of this workspace and may change in a release that is not a patch
    /// release.
    #[doc(hidden)]
    pub fn classify(token: &str) -> Result<Self, QuantityRefusal> {
        if token.trim_start().starts_with('-') {
            return match Self::classify_signed(token) {
                Ok(q) => Err(QuantityRefusal::OutOfRange {
                    number: shown(&format!("-{}", q.number.shortest())),
                    unit: shown(&q.unit),
                }),
                Err(e) => Err(e),
            };
        }
        Self::classify_signed(token)
    }

    /// [`Self::classify`] for a field that may be negative: one leading `-` is the sign. Not part
    /// of the stable API (see [`Self::classify`]).
    #[doc(hidden)]
    pub fn classify_signed(token: &str) -> Result<Self, QuantityRefusal> {
        let token = token.trim();
        let (negative, token) = match token.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, token),
        };
        let mut q = Self::classify_magnitude(token)?;
        q.negative = negative && q.number.mantissa != 0;
        Ok(q)
    }

    fn classify_magnitude(token: &str) -> Result<Self, QuantityRefusal> {
        let split = token
            .find(|c: char| {
                !(c.is_ascii_digit() || c == '.' || c == 'e' || c == 'E' || c == '-' || c == '+')
            })
            .unwrap_or(token.len());
        // An exponent sign belongs to the number; a unit starts at the first other character.
        let mut split = split;
        // `1e-3s`: the scan above stops at 's'. `5ms`: stops at 'm'. `24V`: stops at 'V'. `1E6`: whole token is number.
        // But `e`/`E` may also start a unit (e.g. `3eV`): if the char after an 'e' is not a digit or sign, the 'e' begins the unit.
        let bytes = token.as_bytes();
        let mut i = 0;
        while i < split {
            if bytes[i] == b'e' || bytes[i] == b'E' {
                let next = bytes.get(i + 1).copied();
                let is_exp = matches!(next, Some(b'0'..=b'9' | b'-' | b'+'));
                if !is_exp {
                    split = i;
                    break;
                }
            }
            i += 1;
        }
        let (num, unit) = token.split_at(split);
        if num.contains(['-', '+']) && !num.contains(['e', 'E']) {
            return Err(QuantityRefusal::Malformed);
        }
        let number = match Decimal::parse_classified(num) {
            Ok(n) => Some(n),
            Err(DecimalRefusal::OutOfRange) => None,
            Err(DecimalRefusal::Malformed) => return Err(QuantityRefusal::Malformed),
        };
        if unit.is_empty() {
            return Err(QuantityRefusal::MissingUnit);
        }
        if !unit
            .chars()
            .all(|c| c.is_alphanumeric() || c == 'µ' || c == '/' || c == '%')
        {
            return Err(QuantityRefusal::Malformed);
        }
        match number {
            Some(number) => Ok(Self {
                number,
                unit: unit.to_string(),
                negative: false,
            }),
            None => Err(QuantityRefusal::OutOfRange {
                number: shown(num),
                unit: shown(unit),
            }),
        }
    }

    /// The number as text, with its sign, and the unit.
    pub fn as_pair(&self) -> (String, String) {
        let sign = if self.negative { "-" } else { "" };
        (
            format!("{sign}{}", self.number.shortest()),
            self.unit.clone(),
        )
    }

    /// The time units the core knows (rule 25), as the exponent of the unit in femtoseconds.
    pub fn time_unit_femto_exponent(unit: &str) -> Option<u32> {
        match unit {
            "s" => Some(15),
            "ms" => Some(12),
            "us" | "µs" => Some(9),
            "ns" => Some(6),
            "ps" => Some(3),
            "fs" => Some(0),
            _ => None,
        }
    }

    /// Convert a time quantity to ticks (rule 25). `Err(None)` when the unit is not a time unit;
    /// `Err(Some(smallest))` when the value is not a whole number of ticks, naming the smallest tick
    /// length that would make it whole (or `Fs` if none does); `Ok(None)` when the value does not
    /// fit 64 bits of ticks, however far beyond: a value too large for the arithmetic is this, not
    /// "not whole", and no tick length is named for it.
    pub fn to_ticks(&self, tick: TickLength) -> Result<Option<u64>, Option<TickLength>> {
        let unit_exp = Self::time_unit_femto_exponent(&self.unit).ok_or(None)?;
        // value in femtoseconds = number × 10^(unit_exp); ticks = value_fs / 10^(tick_exp)
        let femto = Decimal {
            mantissa: self.number.mantissa,
            exponent: self.number.exponent + unit_exp as i32,
        };
        match femto.scaled(tick.femto_exponent() as i32) {
            Scaled::Whole(t) => Ok(u64::try_from(t).ok()),
            Scaled::TooLarge => Ok(None),
            Scaled::Fraction => {
                for finer in [TickLength::Ns, TickLength::Ps, TickLength::Fs] {
                    match femto.scaled(finer.femto_exponent() as i32) {
                        Scaled::Whole(_) => return Err(Some(finer)),
                        // Whole at a finer tick but beyond a `u128` there: out of range, and the
                        // finer tick would not help.
                        Scaled::TooLarge => return Ok(None),
                        Scaled::Fraction => {}
                    }
                }
                Err(Some(TickLength::Fs))
            }
        }
    }

    /// Convert a byte quantity (rule 26): `B`, `KiB`, `MiB`. `Err(false)` when the unit is not a
    /// byte unit; `Err(true)` when the value is not a whole number of bytes; `Ok(None)` when it
    /// does not fit 64 bits, however far beyond.
    pub fn to_bytes(&self) -> Result<Option<u64>, bool> {
        let factor: u128 = match self.unit.as_str() {
            "B" => 1,
            "KiB" => 1024,
            "MiB" => 1024 * 1024,
            "GiB" => 1024 * 1024 * 1024,
            _ => return Err(false),
        };
        match self.number.scaled(0) {
            Scaled::Whole(whole) => Ok(whole
                .checked_mul(factor)
                .and_then(|b| u64::try_from(b).ok())),
            Scaled::TooLarge => Ok(None),
            Scaled::Fraction => Err(true),
        }
    }
}

impl fmt::Display for Quantity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}{}{}",
            if self.negative { "-" } else { "" },
            self.number,
            self.unit
        )
    }
}

#[cfg(test)]
mod tests;
