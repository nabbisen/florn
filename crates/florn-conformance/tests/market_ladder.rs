//! The ladder of the market (RFC 015 rule 14; checklist B-69): hand-worked cases, written before
//! the code. Each guest runs in a small market whose book a scripted agent makes, so that what it
//! does at each tick can be told from the rule. Latency 3 throughout: a message sent at `t`
//! arrives at `t + 3`, the venue's answer at `t + 6`, and a change of the data sent at the tick
//! after it, at `t + 4` and `t + 7`.

mod market_kit;

use florn_conformance::host;
use florn_domain_market::wire::{
    Cancellation, FromVenue, Rejection, Request, Side, ToVenue, decode_to_venue,
};
use florn_host::EndReason;
use florn_kernel::Stream;
use market_kit::*;

/// What an actor sent the venue: the tick and the message.
fn sent(run: &host::Host, actor: u32) -> Vec<(u64, ToVenue)> {
    host::sends(run, actor)
        .into_iter()
        .map(|(at, _, bytes)| (at.tick, decode_to_venue(&bytes).expect("a message")))
        .collect()
}

fn limit(id: u64, side: Side, price: i64, quantity: u64) -> ToVenue {
    ToVenue::Order {
        instrument: INSTRUMENT,
        client_id: id,
        side,
        price: Some(price),
        quantity,
    }
}

fn at_market(id: u64, side: Side, quantity: u64) -> ToVenue {
    ToVenue::Order {
        instrument: INSTRUMENT,
        client_id: id,
        side,
        price: None,
        quantity,
    }
}

fn cancel_of(id: u64) -> ToVenue {
    ToVenue::Cancel {
        instrument: INSTRUMENT,
        client_id: id,
    }
}

/// The numbers of an actor's reports on a channel, a record of whole numbers each.
fn numbers(run: &host::Host, actor: u32, channel: u32) -> Vec<(u64, Vec<u64>)> {
    host::reports(run, actor, channel)
        .into_iter()
        .map(|(at, bytes)| {
            let words = bytes
                .chunks(8)
                .map(|c| u64::from_le_bytes(c.try_into().expect("eight bytes")))
                .collect();
            (at.tick, words)
        })
        .collect()
}

/// The book is `book`'s bid 9990 and ask 10010 (5 lots each), made at tick 10; the maker has
/// spread 10 and size 2. The data reaches the maker at 17 with the mid 10000 (the mean of the two,
/// rounded down), so it quotes 9995 and 10005. Its own quotes make the mid 10000 again at 24:
/// nothing to move. At 40 `book` bids 10002; the data (bid 10002, ask 10005) reaches the maker at
/// 47 with the mid 10003, so the quotes should be 9998 and 10008: the maker cancels both (an order
/// is moved by a cancel and a new order). At 53 both cancels are answered and it sends the new
/// orders at the mid it knows. At 54 the data has the mid 10006 (bid 10002, ask 10010, the maker's
/// ask having gone), but its orders are on their way and cannot be cancelled yet; at 59 they rest
/// and each is cancelled in turn, the mid being 10006.
#[test]
#[ignore = "PR-69, until the guests are written"]
fn the_market_maker_quotes_around_the_mid_and_moves_them() {
    let mut m = market(vec![
        agent("book", 3, "10:B,9990,5;10:S,10010,5;40:B,10002,5"),
        shipped("market_maker", "maker", 3, "spread = 10\nsize = 2\n"),
    ]);
    m.end = 62;
    let run = m.run();
    assert_eq!(
        sent(&run, 3),
        [
            (17, limit(1, Side::Buy, 9995, 2)),
            (17, limit(2, Side::Sell, 10005, 2)),
            (47, cancel_of(1)),
            (47, cancel_of(2)),
            (53, limit(3, Side::Buy, 9998, 2)),
            (53, limit(4, Side::Sell, 10008, 2)),
            (59, cancel_of(3)),
            (59, cancel_of(4)),
        ]
    );
    // It sent nothing the venue refused, and the quotes it reported are what it sent.
    assert!(
        venue_sent(&run, 1)
            .iter()
            .all(|(_, m)| !matches!(m, FromVenue::Rejected { .. }))
    );
    let quotes = numbers(&run, 3, 1);
    assert_eq!(quotes[0], (17, vec![9995, 10005, 0]));
    assert!(logged(&run, "market.throttled").is_empty());
}

/// Two rises in a row make the follower buy at market: the last trades are 10001, 10002 and
/// 10003, at 23, 33 and 43, and each is in the data at the follower 4 ticks after. At 47 the
/// second rise is seen and the follower buys one lot (id 1). It trades at 10004; the next last
/// (10004, seen at 54) is only one rise since.
#[test]
#[ignore = "PR-69, until the guests are written"]
fn the_trend_follower_buys_after_n_rises() {
    let m = trend(
        "5:S,10001,1;5:S,10002,1;5:S,10003,1;5:S,10004,1",
        "20:B,m,1;30:B,m,1;40:B,m,1",
    );
    let run = m.run();
    assert_eq!(sent(&run, 4), [(47, at_market(1, Side::Buy, 1))]);
    assert_eq!(trades(&run).len(), 4);
}

/// The mirror: falling lasts of 10003, 10002 and 10001, the follower sells at 47.
#[test]
#[ignore = "PR-69, until the guests are written"]
fn the_trend_follower_sells_after_n_falls() {
    let m = trend(
        "5:B,10003,1;5:B,10002,1;5:B,10001,1;5:B,10000,1",
        "20:S,m,1;30:S,m,1;40:S,m,1",
    );
    let run = m.run();
    assert_eq!(sent(&run, 4), [(47, at_market(1, Side::Sell, 1))]);
}

/// Three trades at one price are no move.
#[test]
#[ignore = "PR-69, until the guests are written"]
fn trades_at_one_price_are_no_trend() {
    let m = trend("5:S,10001,3", "20:B,m,1;30:B,m,1;40:B,m,1");
    let run = m.run();
    assert_eq!(trades(&run).len(), 3);
    assert!(sent(&run, 4).is_empty());
}

/// A seller `a` rests the book, a buyer `b` trades with it, and the follower (n = 2, one lot)
/// watches; all three at latency 3.
fn trend(book: &str, buys: &str) -> Market {
    let mut m = market(vec![
        agent("a", 3, book),
        agent("b", 3, buys),
        shipped("trend_follower", "follower", 3, "n = 2\nsize = 1\n"),
    ]);
    m.end = 70;
    m
}

/// The taker sends a market order every period, on the side its random stream says: the guest's
/// stream is the kernel's of its identity (RFC 001 rule 31), and `below(2)` of it is the top bit.
#[test]
#[ignore = "PR-69, until the guests are written"]
fn the_taker_sends_on_its_period_by_its_stream() {
    let taker = |seed: u64| {
        let mut m = market(vec![shipped(
            "taker",
            "taker",
            3,
            "period = \"10ns\"\nsize = 2\n",
        )]);
        m.end = 100;
        m.seed = seed;
        sent(&m.run(), 2)
    };
    let mut stream = Stream::for_actor(1, 2);
    let want: Vec<(u64, ToVenue)> = (1..=9u64)
        .map(|k| {
            let side = if stream.next_u64() >> 63 == 0 {
                Side::Buy
            } else {
                Side::Sell
            };
            (10 * k, at_market(k, side, 2))
        })
        .collect();
    assert_eq!(taker(1), want);
    assert_eq!(taker(1), taker(1));
    assert_ne!(taker(1), taker(2), "another seed, another sides");
}

/// The crosser rests a bid of 1 lot at 10000 at tick 10; it rests at 13, the venue says so at 16,
/// and the crosser then sends a sell at the same price. It arrives at 19 and would trade with the
/// crosser's own order: the rest of it is cancelled, `self-trade`, and the bid stays. No trade.
#[test]
#[ignore = "PR-69, until the guests are written"]
fn the_crosser_meets_self_trade_prevention() {
    let mut m = market(vec![shipped(
        "crosser",
        "crosser",
        3,
        "price = 10000\nsize = 1\ndelay = \"10ns\"\n",
    )]);
    m.end = 60;
    let run = m.run();
    assert_eq!(
        sent(&run, 2),
        [
            (10, limit(1, Side::Buy, 10_000, 1)),
            (16, limit(2, Side::Sell, 10_000, 1)),
        ]
    );
    let told = venue_sent(&run, 0);
    assert!(told.contains(&(13, rested(1, 1))));
    assert!(told.contains(&(19, cancelled(2, 1, Cancellation::SelfTrade))));
    assert!(trades(&run).is_empty());
    assert_eq!(field(&run, 100, "resting"), "1");
}

/// The flooder sends `max-in-flight` + 100 orders at each activation. With a limit of 4 the venue
/// takes 4 of the 104 it sends when the instrument arrives at 3, and 100 are lost: the notice at
/// 9 says so, and the flooder is alive, unfaulted, at the end of the run.
#[test]
#[ignore = "PR-69, until the guests are written"]
fn the_flooder_is_throttled_and_the_run_reaches_its_end() {
    let mut m = market(vec![
        shipped("flooder", "flooder", 3, "period = \"10ns\"\nsize = 1\n")
            .attrs("max-in-flight = 4"),
    ]);
    m.end = 80;
    let mut run = m.start();
    assert_eq!(run.run_to_end(), EndReason::EndReached);
    assert!(host::faults(&run).is_empty());
    assert!(run.alive(2));
    // The first notice: 100 lost, 100 so far.
    assert_eq!(numbers(&run, 2, 1)[0], (9, vec![100, 100]));
    assert_eq!(logged(&run, "market.throttled").len(), 1);
    // Four of the first 104 got through: their ids are 1 to 4.
    let first: Vec<_> = host::sends(&run, 2).into_iter().take(104).collect();
    assert_eq!(first.len(), 104);
}

/// Each malformed form of RFC 015 rule 12, one every 10 ticks from 10, and the venue's answer to
/// each 6 ticks after the send: `malformed`, the request the kind says, the `client-id` it could
/// read or zero. The orders' ids run 1 to 9 (a form that cannot be read still takes its id).
#[test]
#[ignore = "PR-69, until the guests are written"]
fn bad_layout_sends_each_malformed_form_and_is_refused() {
    let mut m = market(vec![shipped("bad_layout", "bad", 3, "period = \"10ns\"\n")]);
    m.end = 160;
    let run = m.run();
    let want = [
        (13, malformed(1, Request::Order)),       // layout 2
        (23, malformed(2, Request::Order)),       // a header byte not zero
        (33, malformed(0, Request::Unreadable)),  // an unknown kind
        (43, malformed(4, Request::Order)),       // 39 bytes
        (53, malformed(5, Request::Order)),       // 41 bytes
        (63, malformed(6, Request::Order)),       // side 3
        (73, malformed(7, Request::Order)),       // type 3
        (83, malformed(8, Request::Order)),       // a market order with a price
        (93, malformed(9, Request::Order)),       // a padding byte not zero
        (103, malformed(1, Request::Cancel)),     // a cancel of 17 bytes
        (113, malformed(0, Request::Unreadable)), // one byte
        (123, malformed(0, Request::Order)),      // an order of three bytes
    ];
    let got: Vec<_> = venue_sent(&run, 0)
        .into_iter()
        .filter(|(_, m)| matches!(m, FromVenue::Rejected { .. }))
        .collect();
    assert_eq!(got, want);
    // The agent counted them: twelve refusals by the last.
    assert_eq!(numbers(&run, 2, 1).last().map(|(_, w)| w[0]), Some(12));
}

/// The venue's refusal of a message it could not read.
fn malformed(client_id: u64, request: Request) -> FromVenue {
    FromVenue::Rejected {
        instrument: INSTRUMENT,
        client_id,
        request,
        reason: Rejection::Malformed,
    }
}

/// The faulter rests a bid and an ask at tick 10 (they rest at 13) and traps at 30. Under `drop`
/// the venue cancels them with `faulted`, writes `market.agent-faulted` once with the two orders,
/// and the run goes on to its end; nothing of the faulted session trades. Under `stop-run` the
/// same run ends with `actor-fault` at the fault.
#[test]
#[ignore = "PR-69, until the guests are written"]
fn a_faulting_agent_is_dropped_or_stops_the_run() {
    let build = |policy: &str| {
        let mut m = market(vec![
            shipped(
                "agent_fault",
                "faulter",
                3,
                "start = \"10ns\"\nafter = \"20ns\"\n",
            ),
            agent("t", 3, "35:B,m,1;50:S,m,1"),
        ]);
        m.end = 80;
        m.table = policy.to_string();
        m
    };
    let run = build("faulted-policy = \"drop\"\n").run();
    assert_eq!(
        sent(&run, 2),
        [
            (10, limit(1, Side::Buy, 9_000, 3)),
            (10, limit(2, Side::Sell, 11_000, 3)),
        ]
    );
    assert_eq!(
        logged(&run, "market.agent-faulted"),
        [(30, pairs(&[("actor", "faulter"), ("cancelled", "2")]))]
    );
    assert!(
        trades(&run).is_empty(),
        "nothing of a faulted session trades"
    );
    assert_eq!(field(&run, 100, "state"), "faulted");
    assert_eq!(host::ended(&run), EndReason::EndReached);
    // Its orders were cancelled for the fault; nobody was told.
    assert!(
        venue_sent(&run, 0)
            .iter()
            .any(|(_, m)| *m == cancelled(1, 3, Cancellation::Faulted))
    );
    let stopped = {
        let mut run = build("faulted-policy = \"stop-run\"\n").start();
        let end = run.run_to_end();
        (end, run.kernel().now().tick)
    };
    assert_eq!(stopped.0, EndReason::ActorFault);
    assert!(stopped.1 <= 31, "the run ends at the fault, not after it");
}
