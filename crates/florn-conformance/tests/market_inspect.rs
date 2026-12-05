//! What the venue, a session and the market's world say of themselves (RFC 016 rules 11 and 14):
//! hand-worked cases, written before the code.

mod market_kit;

use florn_host::Advance;
use market_kit::*;

/// `m` quotes two levels of asks and one of bids; `t` buys three lots, then seven of the five
/// that are left.
fn traded() -> Market {
    market(vec![
        agent("m", 5, "10:S,10010,5;10:S,10010,2;10:S,10020,1;10:B,9990,4"),
        agent("t", 5, "30:B,m,3;50:B,m,7"),
    ])
}

const SESSIONS: &str =
    "owner|state|faulted-at|position|cash|profit-and-loss|resting|in-flight|not-sent";

#[test]
#[ignore = "the venue around the book is the next commit"]
fn before_a_trade_there_is_no_price_yet() {
    let mut run = traded().start();
    run.advance(Advance::ToTick(31));
    assert_eq!(field(&run, VENUE, "bar"), "");
    assert_eq!(
        field(&run, VENUE, "sessions"),
        "m|||0|0.00 CR|no price yet|4|0|0;t|||0|0.00 CR|no price yet|0|1|0"
    );
    assert!(inspect(&run, VENUE).iter().all(|(n, _)| n != "last-price"));
}

#[test]
#[ignore = "the venue around the book is the next commit"]
fn the_venue_shows_its_book_and_every_account() {
    let run = traded().run();
    let want = [
        ("kind", "venue"),
        ("instrument", "ACME"),
        ("trading", "open"),
        ("last-price", "100.20 CR"),
        ("last-quantity", "1"),
        ("bar.columns", "start|open|high|low|close|volume|trades"),
        ("bar", "0 ticks|100.10 CR|100.20 CR|100.10 CR|100.20 CR|8|4"),
        ("bids.columns", "price|quantity|orders"),
        ("bids", "99.90 CR|4|1"),
        ("asks.columns", "price|quantity|orders"),
        ("asks", ""),
        ("depth.columns", "side|price|quantity|orders"),
        ("depth", "bid|99.90 CR|4|1"),
        ("sessions.columns", SESSIONS),
        (
            "sessions",
            "m|||-8|800.90 CR|-0.70 CR|1|0|0;t|||8|-800.90 CR|0.70 CR|0|0|0",
        ),
    ];
    assert_eq!(inspect(&run, VENUE), pairs(&want));
}

/// At most five levels of a side in its table, every level in the depth, bids from the highest
/// and asks from the lowest.
#[test]
#[ignore = "the venue around the book is the next commit"]
fn the_depth_has_every_level_and_a_side_its_best_five() {
    let script: Vec<String> = (0..7)
        .flat_map(|i| {
            [
                format!("10:S,{},1", 10_100 + i),
                format!("10:B,{},1", 9_900 - i),
            ]
        })
        .collect();
    let run = market(vec![agent("m", 5, &script.join(";"))]).run();
    let rows = |table: &str| field(&run, VENUE, table).split(';').count();
    assert_eq!((rows("bids"), rows("asks"), rows("depth")), (5, 5, 14));
    assert!(field(&run, VENUE, "bids").starts_with("99.00 CR|1|1;98.99 CR|1|1"));
    assert!(field(&run, VENUE, "asks").starts_with("101.00 CR|1|1;101.01 CR|1|1"));
    assert!(field(&run, VENUE, "depth").ends_with("ask|101.06 CR|1|1"));
}

#[test]
#[ignore = "the venue around the book is the next commit"]
fn a_session_shows_its_delays_its_limits_and_its_row() {
    let run = traded().run();
    let want = [
        ("kind", "session"),
        ("owner", "t"),
        ("latency", "5 ticks"),
        ("market-data-delay", "6 ticks"),
        ("max-order", "100"),
        ("max-position", "1000"),
        ("max-resting", "100"),
        ("max-in-flight", "16"),
        ("state", ""),
        ("faulted-at", ""),
        ("position", "8"),
        ("cash", "-800.90 CR"),
        ("profit-and-loss", "0.70 CR"),
        ("resting", "0"),
        ("in-flight", "0"),
        ("not-sent", "0"),
    ];
    assert_eq!(inspect(&run, 101), pairs(&want));
}

/// Looking changes nothing (RFC 001 rule 39).
#[test]
#[ignore = "the venue around the book is the next commit"]
fn an_inspection_leaves_the_run_as_it_was() {
    let plain = traded().run();
    let mut watched = traded().start();
    for tick in [1, 16, 36, 56] {
        watched.advance(Advance::ToTick(tick));
        for target in [VENUE, 100, 101, WORLD] {
            assert!(!inspect(&watched, target).is_empty(), "{target}");
        }
    }
    watched.run_to_end();
    assert_eq!(watched.chain(), plain.chain());
    assert_eq!(
        inspect(&watched, WORLD),
        pairs(&[("kind", "market"), ("trading", "open")])
    );
}
