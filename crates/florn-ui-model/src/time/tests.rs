use super::*;

#[test]
fn a_time_is_written_in_the_unit_its_size_calls_for() {
    // A tick of 1 ns: one minute is 60,000,000,000 ticks, and it reads as seconds, not as ticks.
    assert_eq!(time_text(60_000_000_000, 1e-9), "60 s");
    assert_eq!(time_text(1_500_000, 1e-9), "1.5 ms");
    assert_eq!(time_text(50_000, 1e-9), "50 µs");
    assert_eq!(time_text(7, 1e-9), "7 ns");
    assert_eq!(time_text(0, 1e-9), "0 s");
}

#[test]
fn a_number_has_no_trailing_zeros_and_no_negative_zero() {
    assert_eq!(number(1.5), "1.5");
    assert_eq!(number(2.0), "2");
    assert_eq!(number(-0.00001), "0");
    assert_eq!(number(0.12345), "0.1235");
}

#[test]
fn a_duration_a_scenario_writes_is_said_in_the_unit_its_size_calls_for() {
    assert_eq!(duration_text("1000000ns").as_deref(), Some("1 ms"));
    assert_eq!(duration_text("20ms").as_deref(), Some("20 ms"));
    assert_eq!(duration_text("1.5s").as_deref(), Some("1.5 s"));
    assert_eq!(duration_text("250us").as_deref(), Some("250 µs"));
    assert_eq!(duration_text("fast"), None);
    assert_eq!(duration_text("12"), None);
    assert_eq!(duration_text("12 lightyears"), None);
}

#[test]
fn a_time_just_under_the_next_unit_is_not_rounded_up_into_it() {
    assert_eq!(time_text(999_999_999, 1e-9), "999.999999 ms");
    assert_eq!(
        duration_text("999999999ns").as_deref(),
        Some("999.999999 ms")
    );
    assert_eq!(time_text(999_999, 1e-9), "999.999 µs");
    assert_eq!(time_text(1_000_000_000, 1e-9), "1 s");
}
