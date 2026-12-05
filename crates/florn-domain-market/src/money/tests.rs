//! The price step: which are accepted, and amounts written by integer arithmetic.
use florn_model::Quantity;

use super::{LARGEST_STEP, PriceStep, SMALLEST_STEP};

fn step(text: &str) -> Option<PriceStep> {
    let q = Quantity::classify_signed(&format!("{text}CR")).expect("a quantity");
    PriceStep::new(&format!("{text}CR"), &q)
}

#[test]
fn a_step_is_above_zero_and_within_both_ends() {
    for ok in [
        SMALLEST_STEP,
        "0.01",
        "0.25",
        "1",
        "2.5",
        "1e18",
        LARGEST_STEP,
    ] {
        assert!(step(ok).is_some(), "{ok}");
    }
    for bad in [
        "0",
        "-1",
        "1e-19",
        "1000000000000000001",
        "2000000000000000000",
        "1e19",
    ] {
        assert_eq!(step(bad), None, "{bad}");
    }
}

#[test]
fn an_amount_is_the_count_times_the_step() {
    let cent = step("0.01").expect("a step");
    assert_eq!(cent.written(), "0.01CR");
    for (steps, text) in [
        (0, "0"),
        (1, "0.01"),
        (10_050, "100.5"),
        (10_000, "100"),
        (-5, "-0.05"),
        (i64::MAX, "92233720368547758.07"),
        (i64::MIN, "-92233720368547758.08"),
    ] {
        assert_eq!(cent.number(steps), text, "{steps}");
    }
    assert_eq!(step("2.5").expect("a step").number(3), "7.5");
    // The largest product: neither factor's end overflows.
    assert_eq!(
        step(LARGEST_STEP).expect("a step").number(i64::MIN),
        "-9223372036854775808000000000000000000"
    );
}
