//! What the market's views share in their tests (the venue's inspection as the Host builds it, with
//! a price step of 0.01 and the currency `CR`), and the instrument read from the venue's money.
use super::*;
use florn_control::message::{
    Amount, InspectCell, InspectField, InspectTable, InspectValue, Inspection, Scale,
};

pub(crate) const STEP: Scale = Scale {
    digits: 1,
    places: 2,
};
pub(crate) const WHOLE: Scale = Scale {
    digits: 1,
    places: 0,
};

/// Money: `steps` price steps in `CR`.
pub(crate) fn money(steps: i64) -> InspectCell {
    InspectCell::Amount(Amount {
        value: steps,
        scale: STEP,
        unit: "CR".into(),
    })
}

/// A whole count.
pub(crate) fn count(n: i64) -> InspectCell {
    InspectCell::Amount(Amount {
        value: n,
        scale: WHOLE,
        unit: String::new(),
    })
}

/// A time in ticks, as the venue writes one.
pub(crate) fn ticks(n: u64) -> InspectCell {
    InspectCell::Amount(Amount {
        value: n as i64,
        scale: WHOLE,
        unit: "ticks".into(),
    })
}

pub(crate) fn text(t: &str) -> InspectCell {
    InspectCell::Text(t.into())
}

pub(crate) fn table(name: &str, columns: &[&str], rows: Vec<Vec<InspectCell>>) -> InspectField {
    InspectField {
        name: name.into(),
        value: InspectValue::Table(InspectTable {
            columns: columns.iter().map(|c| c.to_string()).collect(),
            rows,
        }),
    }
}

pub(crate) fn text_field(name: &str, t: &str) -> InspectField {
    InspectField {
        name: name.into(),
        value: InspectValue::Text(t.into()),
    }
}

pub(crate) fn amount_field(name: &str, cell: InspectCell) -> InspectField {
    let InspectCell::Amount(a) = cell else {
        panic!("an amount");
    };
    InspectField {
        name: name.into(),
        value: InspectValue::Amount(a),
    }
}

/// A venue's inspection with the fields given.
pub(crate) fn venue(fields: Vec<InspectField>) -> Inspection {
    Inspection {
        id: 4,
        kind: "builtin".into(),
        fields,
    }
}

/// A level's row: price in steps, quantity, orders.
pub(crate) fn level(price: i64, quantity: i64, orders: i64) -> Vec<InspectCell> {
    vec![money(price), count(quantity), count(orders)]
}

#[test]
fn the_instrument_is_the_price_step_and_currency_of_the_last_trades_price() {
    let v = venue(vec![amount_field("last-price", money(10_050))]);
    let i = instrument(&v).unwrap();
    assert_eq!((i.scale, i.currency.as_str()), (STEP, "CR"));
    assert_eq!(
        florn_control::message::Scale::number(i.scale, 10_050),
        "100.50"
    );
    assert_eq!(i.money(10_050).unit, "CR");
}

#[test]
fn before_a_trade_the_instrument_is_read_from_a_price_in_a_table() {
    let cols = ["price", "quantity", "orders"];
    let v = venue(vec![table("bids", &cols, vec![level(9_990, 5, 1)])]);
    assert_eq!(instrument(&v).map(|i| i.currency), Some("CR".to_string()));
}

#[test]
fn counts_and_times_are_not_money() {
    let v = venue(vec![
        amount_field("not-sent", count(3)),
        amount_field("latency", ticks(5)),
    ]);
    assert_eq!(instrument(&v), None);
    assert_eq!(instrument(&venue(Vec::new())), None);
}
