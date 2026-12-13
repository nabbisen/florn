//! The texts of RFC 017 rule 4 and its section 7, "Money as text". The numbers are the model's and
//! language-independent; the words are keys, given their text in both languages by the shell's
//! catalogue (`florn-ui-web/tests/market_words.rs` renders every phrase in both).
use super::*;
use florn_control::message::Scale;

const STEP: Scale = Scale {
    digits: 1,
    places: 2,
};

fn money(value: i64) -> Amount {
    Amount {
        value,
        scale: STEP,
        unit: "CR".into(),
    }
}

fn values(p: &Phrase) -> Vec<(&'static str, &str)> {
    p.values.iter().map(|(k, v)| (*k, v.as_str())).collect()
}

#[test]
fn ten_thousand_and_fifty_steps_at_a_hundredth_is_one_hundred_and_fifty_cents_of_credit() {
    // 10050 steps at 0.01 CR: `100.50 CR`, never `10050`.
    assert_eq!(crate::amount::amount_text(&money(10_050)), "100.50 CR");
}

#[test]
fn a_negative_amount_has_an_ascii_minus_and_no_grouping() {
    assert_eq!(
        crate::amount::amount_text(&money(-123_456_789)),
        "-1234567.89 CR"
    );
    assert_eq!(signed_money(&money(-1_250)), "-12.50 CR");
}

#[test]
fn a_position_carries_its_sign_and_a_word_zero_included() {
    let long = position(12);
    assert_eq!(
        (long.key, values(&long)),
        ("market.position.long", vec![("n", "+12")])
    );
    let short = position(-3);
    assert_eq!(
        (short.key, values(&short)),
        ("market.position.short", vec![("n", "-3")])
    );
    let flat = position(0);
    assert_eq!(
        (flat.key, values(&flat)),
        ("market.position.flat", vec![("n", "0")])
    );
}

#[test]
fn a_profit_carries_its_sign_and_a_word_zero_included() {
    let gain = profit(&Profit::Amount(money(4_000)));
    assert_eq!(
        (gain.key, values(&gain)),
        ("market.profit.gain", vec![("amount", "+40.00 CR")])
    );
    let loss = profit(&Profit::Amount(money(-1_250)));
    assert_eq!(
        (loss.key, values(&loss)),
        ("market.profit.loss", vec![("amount", "-12.50 CR")])
    );
    let even = profit(&Profit::Amount(money(0)));
    assert_eq!(
        (even.key, values(&even)),
        ("market.profit.even", vec![("amount", "0.00 CR")])
    );
}

#[test]
fn before_the_first_trade_it_is_no_price_yet_and_not_even() {
    let none = profit(&Profit::NoPriceYet);
    assert_eq!(none.key, "market.profit.none");
    assert!(none.values.is_empty());
    assert_ne!(none.key, profit(&Profit::Amount(money(0))).key);
}

#[test]
fn a_volume_from_two_to_the_24th_has_the_approximate_sign_before_it() {
    assert_eq!(values(&volume((1 << 24) - 1)), [("n", "16777215")]);
    assert_eq!(values(&volume(1 << 24)), [("n", "≈16777216")]);
    assert_eq!(values(&volume(5_000_000_000)), [("n", "≈5000000000")]);
}

#[test]
fn lots_are_a_whole_number_with_the_word() {
    let l = lots(12);
    assert_eq!((l.key, values(&l)), ("market.lots", vec![("n", "12")]));
}

#[test]
fn a_bars_way_is_a_word_for_each_of_the_three() {
    let keys: Vec<_> = [Direction::Rise, Direction::Fall, Direction::Unchanged]
        .into_iter()
        .map(|d| direction(d).key)
        .collect();
    assert_eq!(
        keys,
        [
            "market.direction.rise",
            "market.direction.fall",
            "market.direction.unchanged"
        ]
    );
}

#[test]
fn a_faulted_row_has_its_word_and_its_time() {
    let f = faulted(150);
    assert_eq!(
        (f.key, values(&f)),
        ("market.faulted", vec![("tick", "150")])
    );
}

#[test]
fn every_key_a_phrase_can_have_is_in_the_list_the_catalogue_is_held_to() {
    let used = [
        lots(1).key,
        position(1).key,
        position(-1).key,
        position(0).key,
        profit(&Profit::Amount(money(1))).key,
        profit(&Profit::Amount(money(-1))).key,
        profit(&Profit::Amount(money(0))).key,
        profit(&Profit::NoPriceYet).key,
        direction(Direction::Rise).key,
        direction(Direction::Fall).key,
        direction(Direction::Unchanged).key,
        faulted(1).key,
        in_progress().key,
        no_trade().key,
        flows_heading().key,
        halted().key,
        itself("a").key,
    ];
    for key in used {
        assert!(KEYS.contains(&key), "{key}");
    }
}
