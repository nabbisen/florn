//! The market's views (RFC 017): the bars of the price chart, the book ladder, the profit and loss
//! table, the trades and the words that say them. The model holds numbers, names and the keys of
//! the catalogue's words and nothing a language decides; the scene draws the candles and the shell
//! writes the text (RFC 007 rule 19).
//!
//! Every view reads the venue's inspection (RFC 016 rule 14), the state after the last handled
//! event, so the ladder, the table and the inspector always agree (RFC 017 rule 2). What a table
//! shows is read from its cells and never recomputed: an amount is the Host's, formatted by
//! decimal arithmetic ([`crate::amount`]).
use florn_control::message::{Amount, InspectCell, InspectField, InspectValue, Inspection};

pub mod actions;
pub mod bars;
pub mod chart;
pub mod decode;
pub mod filter;
pub mod follow;
pub mod ladder;
pub mod profit;
pub mod text;
pub mod trades;
pub mod view;

/// The venue's built-in kind and the flow's (RFC 015 rule 7), as a scenario's actors name them.
pub const VENUE: &str = "market/venue";
pub const FLOW: &str = "market/flow";

/// The instrument's money, as the Host's amounts carry it: the price step's scale and the
/// currency's symbol. A price is a whole count of steps; this is what turns it into text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instrument {
    pub scale: florn_control::message::Scale,
    pub currency: String,
}

impl Instrument {
    /// A count of price steps (or steps times lots) as an amount of this instrument's money.
    pub fn money(&self, steps: i64) -> Amount {
        Amount {
            value: steps,
            scale: self.scale,
            unit: self.currency.clone(),
        }
    }
}

/// The field of an inspection by name.
pub(crate) fn field<'a>(i: &'a Inspection, name: &str) -> Option<&'a InspectValue> {
    i.fields
        .iter()
        .find(|f: &&InspectField| f.name == name)
        .map(|f| &f.value)
}

/// The text of a cell: the empty text for a cell that is not text.
pub(crate) fn cell_text(cell: &InspectCell) -> &str {
    match cell {
        InspectCell::Text(t) => t,
        _ => "",
    }
}

/// The whole count of an amount cell.
pub(crate) fn cell_count(cell: &InspectCell) -> Option<i64> {
    match cell {
        InspectCell::Amount(a) => Some(a.value),
        _ => None,
    }
}

/// The instrument, from the money an inspection of the venue carries: the last trade's price, else
/// the first amount in a currency that a table of prices holds. None before there is any price,
/// when there is nothing to write in money either.
pub fn instrument(venue: &Inspection) -> Option<Instrument> {
    let of = |a: &Amount| {
        (!a.unit.is_empty() && a.unit != "ticks").then(|| Instrument {
            scale: a.scale,
            currency: a.unit.clone(),
        })
    };
    if let Some(InspectValue::Amount(a)) = field(venue, "last-price")
        && let Some(i) = of(a)
    {
        return Some(i);
    }
    venue.fields.iter().find_map(|f| match &f.value {
        InspectValue::Table(t) => t.rows.iter().flatten().find_map(|c| match c {
            InspectCell::Amount(a) => of(a),
            _ => None,
        }),
        _ => None,
    })
}

#[cfg(test)]
mod tests;
