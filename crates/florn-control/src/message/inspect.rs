//! What a domain says of one of its elements (RFC 012 finding F-12; RFC 015 finding C-2 (d), (e)):
//! the types of the `inspect` answer and the encoding of the fields that its trailing section
//! carries.
//!
//! The answer's own encoding holds the fields that are text or a real, as release 0.4 wrote it. An
//! exact amount or a table is in the trailing section, each with its place in the domain's order,
//! so that a reader of 0.4, which does not look there, reads every field it knows.

use florn_model::canonical::{Decoder, Encoder};

/// One named field of an inspection.
#[derive(Clone, Debug, PartialEq)]
pub struct InspectField {
    pub name: String,
    pub value: InspectValue,
}

/// A field's value: text, a real with its unit (empty for a dimensionless field), an exact amount
/// or a table.
#[derive(Clone, Debug, PartialEq)]
pub enum InspectValue {
    Text(String),
    Real { value: f64, unit: String },
    Amount(Amount),
    Table(InspectTable),
}

/// A decimal scale: `digits` divided by ten to the power `places`. A price step of `0.01` is
/// `digits` 1, `places` 2; the places are those a value of that scale is written with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scale {
    pub digits: u64,
    pub places: u8,
}

impl Scale {
    /// `value` times the scale as text, by integer arithmetic: as many decimals as the scale has
    /// places, an ASCII `-` below zero and no grouping (RFC 017 rule 4). `10050` at `0.01` is
    /// `100.50`. Whoever writes an amount writes it with this.
    pub fn number(self, value: i64) -> String {
        // 2^63 times less than 2^64 fits 128 bits.
        let product = u128::from(value.unsigned_abs()) * u128::from(self.digits);
        let places = usize::from(self.places);
        let digits = format!("{product:0>width$}", width = places + 1);
        let (whole, decimals) = digits.split_at(digits.len() - places);
        let sign = if value < 0 && product != 0 { "-" } else { "" };
        if decimals.is_empty() {
            format!("{sign}{whole}")
        } else {
            format!("{sign}{whole}.{decimals}")
        }
    }
}

/// An exact amount: `value` times `scale`, in `unit` (the scenario's symbol; empty for none). It
/// is never a float, here or on the way to the screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Amount {
    pub value: i64,
    pub scale: Scale,
    pub unit: String,
}

/// Named columns and rows of cells; every row has one cell for each column.
#[derive(Clone, Debug, PartialEq)]
pub struct InspectTable {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<InspectCell>>,
}

/// A cell of a table: a field's value that is not itself a table.
#[derive(Clone, Debug, PartialEq)]
pub enum InspectCell {
    Text(String),
    Real { value: f64, unit: String },
    Amount(Amount),
}

/// What a domain says of one of its elements: the identity asked about, what kind of element it is
/// (`builtin`, `connection` or `world`) and its fields in the domain's order.
#[derive(Clone, Debug, PartialEq)]
pub struct Inspection {
    pub id: u32,
    pub kind: String,
    pub fields: Vec<InspectField>,
}

// The value's tags in the answer's own encoding, and in a cell.
const TEXT: u8 = 0;
const REAL: u8 = 1;
const AMOUNT: u8 = 2;
// The tags of a field in the trailing section.
const SECTION_AMOUNT: u8 = 0;
const SECTION_TABLE: u8 = 1;

fn real_w(e: &mut Encoder, value: f64, unit: &str) {
    e.u64(value.to_bits());
    e.text(unit);
}

fn real_r(d: &mut Decoder) -> Option<(f64, String)> {
    Some((f64::from_bits(d.u64()?), d.text()?))
}

fn amount_w(e: &mut Encoder, a: &Amount) {
    e.i64(a.value);
    e.u64(a.scale.digits);
    e.u8(a.scale.places);
    e.text(&a.unit);
}

fn amount_r(d: &mut Decoder) -> Option<Amount> {
    Some(Amount {
        value: d.i64()?,
        scale: Scale {
            digits: d.u64()?,
            places: d.u8()?,
        },
        unit: d.text()?,
    })
}

/// The fields of the answer's own encoding: those that are text or a real, in order.
pub(super) fn body_w(e: &mut Encoder, fields: &[InspectField]) {
    let plain: Vec<(&str, &InspectValue)> = fields
        .iter()
        .filter(|f| matches!(f.value, InspectValue::Text(_) | InspectValue::Real { .. }))
        .map(|f| (f.name.as_str(), &f.value))
        .collect();
    e.list(&plain, |e, (name, value)| {
        e.text(name);
        match value {
            InspectValue::Text(t) => {
                e.u8(TEXT);
                e.text(t);
            }
            InspectValue::Real { value, unit } => {
                e.u8(REAL);
                real_w(e, *value, unit);
            }
            // Left out above.
            InspectValue::Amount(_) | InspectValue::Table(_) => {}
        }
    });
}

pub(super) fn body_r(d: &mut Decoder) -> Option<Vec<InspectField>> {
    d.list(|d| {
        Some(InspectField {
            name: d.text()?,
            value: match d.u8()? {
                TEXT => InspectValue::Text(d.text()?),
                REAL => {
                    let (value, unit) = real_r(d)?;
                    InspectValue::Real { value, unit }
                }
                _ => return None,
            },
        })
    })
}

/// The trailing section's block: each amount and table with its place among all the fields.
/// `false`, and nothing written, when there is none.
pub(super) fn section_w(e: &mut Encoder, fields: &[InspectField]) -> bool {
    let more: Vec<(u32, &InspectField)> = fields
        .iter()
        .enumerate()
        .filter(|(_, f)| matches!(f.value, InspectValue::Amount(_) | InspectValue::Table(_)))
        .map(|(i, f)| (i as u32, f))
        .collect();
    if more.is_empty() {
        return false;
    }
    e.list(&more, |e, (place, f)| {
        e.u32(*place);
        e.text(&f.name);
        match &f.value {
            InspectValue::Amount(a) => {
                e.u8(SECTION_AMOUNT);
                amount_w(e, a);
            }
            InspectValue::Table(t) => {
                e.u8(SECTION_TABLE);
                e.list(&t.columns, |e, c| e.text(c));
                e.list(&t.rows, |e, row| {
                    e.list(row, |e, cell| match cell {
                        InspectCell::Text(t) => {
                            e.u8(TEXT);
                            e.text(t);
                        }
                        InspectCell::Real { value, unit } => {
                            e.u8(REAL);
                            real_w(e, *value, unit);
                        }
                        InspectCell::Amount(a) => {
                            e.u8(AMOUNT);
                            amount_w(e, a);
                        }
                    });
                });
            }
            // Left out above.
            InspectValue::Text(_) | InspectValue::Real { .. } => {}
        }
    });
    true
}

fn cell_r(d: &mut Decoder) -> Option<InspectCell> {
    Some(match d.u8()? {
        TEXT => InspectCell::Text(d.text()?),
        REAL => {
            let (value, unit) = real_r(d)?;
            InspectCell::Real { value, unit }
        }
        AMOUNT => InspectCell::Amount(amount_r(d)?),
        _ => return None,
    })
}

/// Put the section's fields at their places among those of the answer's own encoding. `None` when
/// the places do not rise or lie beyond the fields, or a row has not one cell for each column.
pub(super) fn section_r(d: &mut Decoder, fields: &mut Vec<InspectField>) -> Option<()> {
    let more = d.list(|d| {
        let place = d.u32()? as usize;
        let name = d.text()?;
        let value = match d.u8()? {
            SECTION_AMOUNT => InspectValue::Amount(amount_r(d)?),
            SECTION_TABLE => {
                let columns = d.list(Decoder::text)?;
                let rows = d.list(|d| d.list(cell_r))?;
                if rows.iter().any(|r| r.len() != columns.len()) {
                    return None;
                }
                InspectValue::Table(InspectTable { columns, rows })
            }
            _ => return None,
        };
        Some((place, InspectField { name, value }))
    })?;
    // One pass over both lists: a hostile section costs no more than its length.
    let mut plain = std::mem::take(fields).into_iter();
    for (place, field) in more {
        if place < fields.len() {
            return None;
        }
        while fields.len() < place {
            fields.push(plain.next()?);
        }
        fields.push(field);
    }
    fields.extend(plain);
    Some(())
}
