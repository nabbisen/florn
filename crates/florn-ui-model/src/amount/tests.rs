use super::*;

fn at(digits: u64, places: u8) -> Scale {
    Scale { digits, places }
}

#[test]
fn an_amount_is_written_with_the_places_of_its_scale() {
    let step = at(1, 2);
    assert_eq!(amount_number(10_050, step), "100.50");
    assert_eq!(amount_number(10_000, step), "100.00");
    assert_eq!(amount_number(5, step), "0.05");
    assert_eq!(amount_number(100, step), "1.00");
    // A step of five hundredths, of a tenth kept as two places, of 25 whole units.
    assert_eq!(amount_number(3, at(5, 2)), "0.15");
    assert_eq!(amount_number(3, at(10, 2)), "0.30");
    assert_eq!(amount_number(3, at(25, 0)), "75");
    assert_eq!(amount_number(3, at(1, 5)), "0.00003");
}

#[test]
fn negative_and_zero_amounts_keep_their_sign_and_their_scale() {
    let step = at(1, 2);
    assert_eq!(amount_number(-1, step), "-0.01");
    assert_eq!(amount_number(-10_050, step), "-100.50");
    assert_eq!(amount_number(0, step), "0.00");
    assert_eq!(amount_number(0, at(1, 0)), "0");
    // Nothing of a scale of nought is below zero.
    assert_eq!(amount_number(-5, at(0, 2)), "0.00");
}

#[test]
fn no_value_is_rounded_however_large() {
    // 2^53 + 1, which no 64-bit float holds, and the ends of the integers.
    assert_eq!(
        amount_number(9_007_199_254_740_993, at(1, 2)),
        "90071992547409.93"
    );
    assert_eq!(amount_number(i64::MAX, at(1, 2)), "92233720368547758.07");
    assert_eq!(amount_number(i64::MIN, at(1, 2)), "-92233720368547758.08");
    // The largest magnitude by the largest scale.
    assert_eq!(
        amount_number(i64::MIN, at(u64::MAX, 0)),
        "-170141183460469231722463931679029329920"
    );
    let far = amount_number(1, at(1, u8::MAX));
    assert_eq!(far.len(), 2 + usize::from(u8::MAX));
    assert!(far.starts_with("0.000") && far.ends_with("001"), "{far}");
}

#[test]
fn the_unit_follows_the_number_when_there_is_one() {
    let mut amount = Amount {
        value: 10_050,
        scale: at(1, 2),
        unit: "CR".into(),
    };
    assert_eq!(amount_text(&amount), "100.50 CR");
    amount.unit.clear();
    assert_eq!(amount_text(&amount), "100.50");
}

#[test]
fn a_count_of_ticks_is_also_said_as_a_time_and_nothing_else_is() {
    let ticks = |value| Amount {
        value,
        scale: at(1, 0),
        unit: "ticks".into(),
    };
    // Hand-worked: 20,000,000 ticks of 1 ns are 20 ms; of 1 µs, 20 s.
    assert_eq!(
        amount_in_run(&ticks(20_000_000), 1e-9),
        "20000000 ticks (20 ms)"
    );
    assert_eq!(
        amount_in_run(&ticks(20_000_000), 1e-6),
        "20000000 ticks (20 s)"
    );
    let money = Amount {
        value: 10_050,
        scale: at(1, 2),
        unit: "CR".into(),
    };
    assert_eq!(amount_in_run(&money, 1e-9), "100.50 CR");
    // A scaled count of ticks is not a count of whole ticks.
    let scaled = Amount {
        value: 5,
        scale: at(1, 2),
        unit: "ticks".into(),
    };
    assert_eq!(amount_in_run(&scaled, 1e-9), "0.05 ticks");
}
