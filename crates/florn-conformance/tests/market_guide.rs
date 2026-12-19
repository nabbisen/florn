//! The guide's market chapter and "Writing an agent" in both languages (RFC 017 rule 12; checklist
//! B-73): the example they show is the shipped one, byte for byte, the case they cite exists, and
//! the numbers they state of the lab are the ones `market_lab_story.rs` asserts.
const TAKER: &str = include_str!("../../florn-guest-market/examples/taker.rs");
const AUTHORS: &str = include_str!("../../../docs/src/module-authors.md");
const AUTHORS_JA: &str = include_str!("../../../docs/src/ja/writing-an-agent.md");
const MARKET: &str = include_str!("../../../docs/src/market.md");
const MARKET_JA: &str = include_str!("../../../docs/src/ja/market.md");
const VENUE_TESTS: &str = include_str!("market_venue.rs");

const CITED: &str = "a_buy_across_two_levels_is_told_to_each_side_in_order_and_published_once";

/// A page's copy of an example is the example, so that "their examples run": the file is a
/// shipped module (`taker`, with recorded digests), and the page cannot drift from it.
#[test]
fn the_example_in_both_guides_is_the_shipped_taker() {
    for (page, text) in [
        ("module-authors.md", AUTHORS),
        ("ja/writing-an-agent.md", AUTHORS_JA),
    ] {
        let block = format!("```rust\n{}\n```", TAKER.trim_end());
        assert!(text.contains(&block), "{page} shows taker.rs as it is");
    }
}

#[test]
fn the_order_of_answers_the_guides_describe_is_a_case_that_exists_and_names_its_numbers() {
    assert!(
        VENUE_TESTS.contains(&format!("fn {CITED}")),
        "the cited case"
    );
    for (page, text) in [
        ("module-authors.md", AUTHORS),
        ("ja/writing-an-agent.md", AUTHORS_JA),
    ] {
        assert!(text.contains(CITED), "{page} names the case");
        for n in ["100.10", "100.20", "market_venue.rs"] {
            assert!(text.contains(n), "{page} has {n}");
        }
    }
    // The case's numbers: two asks of 3 and 4 lots at 10,010 and 10,020 steps, a buy of 10.
    for n in ["10:S,10010,3", "10:S,10020,4", "30:B,10020,10"] {
        assert!(VENUE_TESTS.contains(n), "the case holds {n}");
    }
}

/// The chapters write what the lab has, as the story does, and the time of the halt by hand.
#[test]
fn the_market_chapters_state_the_numbers_the_lab_has_and_the_time_it_names() {
    for (page, text) in [("market.md", MARKET), ("ja/market.md", MARKET_JA)] {
        for n in [
            "228",
            "629.53 CR",
            "667.73 CR",
            "38.20 CR",
            "99.51 CR",
            "110.08 CR",
            "151s",
            "161s",
            "150s",
            "140s",
            "151.01",
        ] {
            assert!(text.contains(n), "{page} has {n}");
        }
    }
    // The three words of what a table says in place of a bar.
    assert!(MARKET.contains("no trade") && MARKET.contains("incomplete"));
    assert!(MARKET.contains("older than the chart holds"));
}

/// The chapters say what the application does with a scenario's seed: it runs at the one the file
/// declares, as `ui_lab_seed.rs` holds, and says nothing of a seed it draws.
#[test]
fn the_market_chapters_say_a_scenario_runs_at_the_seed_it_declares() {
    for (page, text, declares, another) in [
        (
            "market.md",
            MARKET,
            "runs at the seed it declares",
            "another `[seed] root`",
        ),
        (
            "ja/market.md",
            MARKET_JA,
            "宣言したシード（`[seed] root`）",
            "別のシード",
        ),
    ] {
        assert!(
            text.contains(declares) && text.contains("[seed] root"),
            "{page} says it"
        );
        assert!(
            text.contains(another),
            "{page} says how to run another seed"
        );
    }
    for (page, text) in [("market.md", MARKET), ("ja/market.md", MARKET_JA)] {
        for drawn in [
            "draws and shows",
            "at a seed the application draws",
            "決めて表示する",
        ] {
            assert!(!text.contains(drawn), "{page} no longer says {drawn}");
        }
    }
}
