//! The target of "Go to…": counts of ticks and times, and the same answers as the core's.
use super::{Problem, target_ticks};
use florn_model::{Quantity, TickLength};

#[test]
fn a_count_of_ticks_is_a_count_of_ticks() {
    assert_eq!(target_ticks("0", "1ns"), Ok(0));
    assert_eq!(target_ticks(" 1900 ", "1ns"), Ok(1900));
    assert_eq!(target_ticks("18446744073709551615", "1ns"), Ok(u64::MAX));
    assert_eq!(
        target_ticks("18446744073709551616", "1ns"),
        Err(Problem::OutOfRange)
    );
    assert_eq!(target_ticks("", "1ns"), Err(Problem::Empty));
    assert_eq!(target_ticks("   ", "1ns"), Err(Problem::Empty));
}

#[test]
fn a_time_is_converted_to_the_scenarios_ticks() {
    assert_eq!(target_ticks("1s", "1ns"), Ok(1_000_000_000));
    assert_eq!(target_ticks("250ms", "1ns"), Ok(250_000_000));
    assert_eq!(target_ticks("0.5s", "1ns"), Ok(500_000_000));
    assert_eq!(target_ticks("1.5us", "1ns"), Ok(1_500));
    assert_eq!(target_ticks("1e-3s", "1ns"), Ok(1_000_000));
    assert_eq!(target_ticks("2ns", "1ps"), Ok(2_000));
    assert_eq!(target_ticks("1ms", "1fs"), Ok(1_000_000_000_000));
    assert_eq!(target_ticks("0s", "1ns"), Ok(0));
}

#[test]
fn a_time_that_is_not_whole_ticks_is_refused_at_the_field() {
    assert_eq!(target_ticks("1.5ns", "1ns"), Err(Problem::NotWholeTicks));
    assert_eq!(target_ticks("500ps", "1ns"), Err(Problem::NotWholeTicks));
    assert_eq!(target_ticks("1000ps", "1ns"), Ok(1));
}

#[test]
fn what_is_not_a_time_is_refused() {
    assert_eq!(target_ticks("1.5", "1ns"), Err(Problem::NeedsUnit));
    assert_eq!(target_ticks("1e3", "1ns"), Err(Problem::NeedsUnit));
    assert_eq!(target_ticks("5V", "1ns"), Err(Problem::NotATime));
    assert_eq!(target_ticks("s", "1ns"), Err(Problem::NotATime));
    assert_eq!(target_ticks("-1s", "1ns"), Err(Problem::NotATime));
    assert_eq!(target_ticks("1 s", "1ns"), Err(Problem::NotATime));
    assert_eq!(target_ticks("1s", "5ns"), Err(Problem::NotATime));
    assert_eq!(
        target_ticks("99999999999s", "1ns"),
        Err(Problem::OutOfRange)
    );
    assert_eq!(target_ticks("1e2000s", "1ns"), Err(Problem::OutOfRange));
}

/// The core's own answer for a text with a unit, as this module's problems.
fn core(text: &str, tick: &str) -> Result<u64, Problem> {
    let q = Quantity::parse(text).map_err(|_| Problem::NotATime)?;
    let tick = TickLength::parse(tick).unwrap();
    match q.to_ticks(tick) {
        Ok(Some(n)) => Ok(n),
        Ok(None) => Err(Problem::OutOfRange),
        Err(None) => Err(Problem::NotATime),
        Err(Some(_)) => Err(Problem::NotWholeTicks),
    }
}

#[test]
fn there_is_one_conversion_and_it_is_the_cores() {
    // The view model names the core's function and holds no second one (decision D5).
    let a: fn(&str, &str) -> Result<u64, Problem> = target_ticks;
    let b: fn(&str, &str) -> Result<u64, florn_model::TargetRefusal> = florn_model::target_ticks;
    assert_eq!(a as usize, b as usize);
}

#[test]
fn it_agrees_with_the_cores_conversion_of_a_quantity() {
    let numbers = [
        "0",
        "1",
        "2",
        "10",
        "100",
        "1000",
        "250",
        "1.5",
        "0.5",
        "0.001",
        "1e3",
        "1e-3",
        "2.5E6",
        "123456789",
        "99999999999",
        "0.1",
        "1e-9",
        "1e-15",
        "1e-16",
        "3e20",
        "00012",
        "340282366920938463463374607431768211455",
        "3402823669209384634633746074317682114551",
    ];
    let units = [
        "s", "ms", "us", "µs", "ns", "ps", "fs", "V", "min", "rad/s", "",
    ];
    let ticks = ["1ns", "1ps", "1fs"];
    let mut compared = 0;
    for n in numbers {
        for u in units {
            for tick in ticks {
                let text = format!("{n}{u}");
                if u.is_empty() {
                    continue; // a bare number is a count of ticks here, a refusal in the core
                }
                match Quantity::parse(&text) {
                    Err(_) => assert!(
                        target_ticks(&text, tick).is_err(),
                        "{text} at {tick}: the core refuses it"
                    ),
                    Ok(_) => {
                        assert_eq!(
                            target_ticks(&text, tick),
                            core(&text, tick),
                            "{text} at {tick}"
                        );
                        compared += 1;
                    }
                }
            }
        }
    }
    assert!(compared > 300, "{compared} comparisons");
}
