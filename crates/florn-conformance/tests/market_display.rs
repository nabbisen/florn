//! The market's series on the display stream (RFC 017 rule 1; RFC 015 finding C-2 (a), (b)): each
//! `bar` report the venue commits is five `sample` records, open, high, low, close and volume, in
//! the order of the report's fields, with the index the front end counts: the fields the market
//! draws (`s64` and `u64`) in channel order, then field order, over `trade` (five) and `bar`
//! (seven, of which the span's start and the count of trades are not series). The value is the
//! integer as a float of 32 bits, exact below 2^24 (RFC 015 rule 6). Nothing else of the market
//! is drawn: a `trade` report writes no sample.

mod market_kit;

use florn_conformance::host::{self, options};
use florn_conformance::scenario::Scenario;
use florn_conformance::shipped;
use florn_control::display::Record;
use florn_host::{Advance, Options};
use market_kit::*;

fn scenario(name: &str) -> Scenario {
    shipped::all()
        .into_iter()
        .find(|s| s.scenario.name == name)
        .unwrap_or_else(|| panic!("shipped scenario {name}"))
        .scenario
}

/// The samples of a run of the scenario to its end, with the display on, taken as the shell takes
/// them, a batch at a time.
fn samples_of(name: &str) -> (host::Host, Vec<Record>) {
    let s = scenario(name);
    let mut run = host::try_start(
        &s,
        Options {
            display: true,
            ..options()
        },
    )
    .expect("starts");
    let mut all = Vec::new();
    let step = (s.end / 16).max(1);
    let mut to = 0;
    while run.ended().is_none() {
        to = (to + step).min(s.end);
        run.advance(Advance::ToTick(to));
        all.extend(run.take_display());
    }
    let samples = all
        .into_iter()
        .filter(|r| matches!(r, Record::Sample { .. }))
        .collect();
    (run, samples)
}

/// The venue's place in id order, which is a `sample` record's actor: the venue is actor 1, the
/// first the kit declares, so it is the first.
const PLACE: u16 = 0;

#[test]
fn a_bar_report_is_six_samples_in_the_order_of_its_fields() {
    let (run, got) = samples_of("market-maker");
    let bars = bars(&run);
    assert!(!bars.is_empty(), "the scenario has bars");
    let place = PLACE;
    // Open, high, low, close, volume, trades: the fields at 1 to 6 of the report, indexes 6 to 11.
    let want: Vec<Record> = bars
        .iter()
        .flat_map(|(tick, fields)| {
            (1..=6).map(move |n| Record::Sample {
                index: 5 + n as u8,
                actor: place,
                value: fields[n] as f32,
                tick: *tick,
            })
        })
        .collect();
    assert_eq!(got, want);
}

#[test]
fn a_trade_report_draws_nothing() {
    // `market-quiet` has trades and no bar report before its end if the span is longer than the
    // run; every sample there is a bar's, so with no bar there is no sample.
    let (run, got) = samples_of("market-quiet");
    assert!(!trades(&run).is_empty(), "the scenario has trades");
    assert_eq!(got.len(), 6 * bars(&run).len());
}
