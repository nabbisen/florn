use super::*;
use florn_control::message::Scale;

fn cr() -> Instrument {
    Instrument {
        scale: Scale {
            digits: 1,
            places: 2,
        },
        currency: "CR".into(),
    }
}

fn fields(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
        .collect()
}

#[test]
fn a_price_is_an_amount_with_the_price_step_and_never_a_count_of_steps() {
    // 10050 steps of 0.01 CR is 100.50 CR.
    let got = priced(
        &fields(&[("kind", "order"), ("price", "10050"), ("quantity", "12")]),
        &cr(),
    );
    assert_eq!(
        got,
        fields(&[
            ("kind", "order"),
            ("price", "100.50 CR"),
            ("quantity", "12")
        ])
    );
}

#[test]
fn a_market_order_has_no_price_and_says_so() {
    let got = priced(&fields(&[("type", "market"), ("price", "none")]), &cr());
    assert_eq!(got, fields(&[("type", "market"), ("price", "none")]));
}

#[test]
fn the_instruments_bounds_a_fill_and_the_levels_of_market_data_are_amounts_too() {
    let got = priced(
        &fields(&[
            ("min-price", "1"),
            ("max-price", "1000000"),
            ("bid", "9990 × 5"),
            ("ask", "none"),
            ("last", "10010 × 2"),
        ]),
        &cr(),
    );
    assert_eq!(
        got,
        fields(&[
            ("min-price", "0.01 CR"),
            ("max-price", "10000.00 CR"),
            ("bid", "99.90 CR × 5"),
            ("ask", "none"),
            ("last", "100.10 CR × 2"),
        ])
    );
}

#[test]
fn a_negative_price_keeps_its_ascii_sign_and_a_quantity_is_never_a_price() {
    let got = priced(
        &fields(&[
            ("price", "-5"),
            ("quantity", "10050"),
            ("remaining", "10050"),
        ]),
        &cr(),
    );
    assert_eq!(got[0].1, "-0.05 CR");
    assert_eq!(got[1].1, "10050");
    assert_eq!(got[2].1, "10050");
}
