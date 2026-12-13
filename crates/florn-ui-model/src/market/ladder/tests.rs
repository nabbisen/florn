//! The ladder of RFC 017 rule 6, worked by hand against the venue's inspection: bids 9990 (5 lots)
//! and 9980 (3), asks 10010 (4), 10020 (2) and 10030 (1), in steps. The book's best levels are
//! listed best first by the venue.
use super::*;
use crate::market::tests::*;

fn book() -> Inspection {
    let cols = ["price", "quantity", "orders"];
    venue(vec![
        text_field("trading", "open"),
        table("bids", &cols, vec![level(9990, 5, 2), level(9980, 3, 1)]),
        table(
            "asks",
            &cols,
            vec![level(10010, 4, 1), level(10020, 2, 1), level(10030, 1, 1)],
        ),
    ])
}

fn levels(l: &[Level]) -> Vec<(i64, u64)> {
    l.iter().map(|l| (l.price, l.quantity)).collect()
}

#[test]
fn sells_are_above_with_the_best_ask_nearest_the_spread_and_buys_below_with_the_best_bid_first() {
    let ladder = Ladder::of(&book());
    assert_eq!(levels(&ladder.sells), [(10030, 1), (10020, 2), (10010, 4)]);
    assert_eq!(levels(&ladder.buys), [(9990, 5), (9980, 3)]);
}

#[test]
fn the_spread_is_the_best_ask_less_the_best_bid() {
    assert_eq!(Ladder::of(&book()).spread, Some(10010 - 9990));
}

#[test]
fn a_side_without_a_level_has_no_spread() {
    let cols = ["price", "quantity", "orders"];
    let only_bids = venue(vec![
        text_field("trading", "open"),
        table("bids", &cols, vec![level(9990, 5, 2)]),
        table("asks", &cols, Vec::new()),
    ]);
    let ladder = Ladder::of(&only_bids);
    assert_eq!(ladder.spread, None);
    assert!(ladder.sells.is_empty());
    assert!(!ladder.is_empty());
    assert!(Ladder::of(&venue(Vec::new())).is_empty());
}

#[test]
fn only_the_best_five_of_a_side_are_shown() {
    let cols = ["price", "quantity", "orders"];
    let many: Vec<_> = (0..8).map(|n| level(9990 - n, 1, 1)).collect();
    let ladder = Ladder::of(&venue(vec![
        table("bids", &cols, many),
        table("asks", &cols, Vec::new()),
    ]));
    assert_eq!(ladder.buys.len(), 5);
    assert_eq!(ladder.buys[4].price, 9986);
}

#[test]
fn a_halted_market_says_so() {
    let mut halted = book();
    halted.fields[0] = text_field("trading", "halted");
    assert!(Ladder::of(&halted).halted);
    assert!(!Ladder::of(&book()).halted);
}

#[test]
fn the_ladder_shows_the_digits_of_the_inspection_and_no_others() {
    // A level's price and quantity are the cells', whatever the scale or the unit.
    let ladder = Ladder::of(&book());
    assert_eq!(ladder.buys[0].price, 9990);
    assert_eq!(ladder.buys[0].quantity, 5);
}
