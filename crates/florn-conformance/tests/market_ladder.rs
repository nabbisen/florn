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

// The market maker (RFC 015 rule 14, as amended with PR-70a): it quotes around the last trade
// price, never the mid, which its own quotes move. Every case below is a market of one `book` (an
// agent that rests a bid 9990 and an ask 10010, 5 lots each, at tick 10), the maker with spread 10
// and size 2, and what else the case says; latency 3, so that a message sent at `t` arrives at
// `t + 3`, the venue's answer at `t + 6`, and a change of the data, published the tick after the
// change, reaches an agent 4 ticks after the message that made it.

/// The book alone: its data reaches the maker at 17 with a bid and an ask and no trade. Nothing
/// has traded, so there is no last price, and the maker quotes nothing: it does not take the mid
/// of the two (10000) for a price.
#[test]
fn the_market_maker_quotes_nothing_before_the_first_trade() {
    let mut m = market(vec![
        agent("book", 3, "10:B,9990,5;10:S,10010,5"),
        shipped("market_maker", "maker", 3, "spread = 10\nsize = 2\n"),
    ]);
    m.end = 62;
    let run = m.run();
    assert_eq!(sent(&run, 3), []);
    assert!(numbers(&run, 3, 1).is_empty(), "no quote reported");
}

/// `taker` buys one lot at the market at 20; it arrives at 23 and trades at the book's ask 10010,
/// so the last price is 10010, in the data sent at 24 and reaching the maker at 27. The maker
/// quotes around it, `spread` apart: a bid at 10010 - 5 = 10005 and an ask at 10015, both sent at
/// 27 (and reported as its quote, with a position of 0). They rest at 30. The data of 34 shows the
/// maker's own bid as the best bid (10005): the top of the book has changed and the last price has
/// not, so the maker sends nothing. At 40 `book` bids 10007 (it arrives at 43, below the ask
/// 10010: no trade); the data of 47 has a best bid of 10007, again the top changed and the last
/// not, and again nothing is sent.
#[test]
fn the_market_maker_quotes_around_the_last_price_and_does_not_chase_the_top_of_the_book() {
    let mut m = market(vec![
        agent("book", 3, "10:B,9990,5;10:S,10010,5;40:B,10007,3"),
        shipped("market_maker", "maker", 3, "spread = 10\nsize = 2\n"),
        agent("taker", 3, "20:B,m,1"),
    ]);
    m.end = 80;
    let run = m.run();
    assert_eq!(
        sent(&run, 3),
        [
            (27, limit(1, Side::Buy, 10005, 2)),
            (27, limit(2, Side::Sell, 10015, 2)),
        ]
    );
    assert_eq!(numbers(&run, 3, 1), [(27, vec![10005, 10015, 0])]);
    assert_eq!(trades(&run).len(), 1);
    assert!(
        venue_sent(&run, 1)
            .iter()
            .all(|(_, m)| !matches!(m, FromVenue::Rejected { .. }))
    );
}

/// As above up to 33, with `mover` selling one lot at 10003 at 40: it arrives at 43 and meets the
/// maker's bid (10005, the best): one lot at 10005, the maker's quote filled in part (it is told at
/// 46: 1 lot left, position 1), and the last price is now 10005. The data of 44 reaches the maker
/// at 47: the quotes should be 10000 and 10010, so it cancels both (a quote is moved by a cancel
/// and, once the venue says it is gone, a new order). The cancels are answered at 53 (two events),
/// and at each the leg whose answer it is sends its new order: the bid 10000 at the first, the ask
/// 10010 at the second, both at 53. The data of 60 has the best bid 10000 and the same last price:
/// nothing more is sent. Each leg was moved once.
#[test]
fn a_fill_of_the_makers_own_quote_moves_the_last_price_and_the_quotes_follow_once() {
    let mut m = market(vec![
        agent("book", 3, "10:B,9990,5;10:S,10010,5"),
        shipped("market_maker", "maker", 3, "spread = 10\nsize = 2\n"),
        agent("taker", 3, "20:B,m,1"),
        agent("mover", 3, "40:S,10003,1"),
    ]);
    m.end = 80;
    let run = m.run();
    assert_eq!(
        sent(&run, 3),
        [
            (27, limit(1, Side::Buy, 10005, 2)),
            (27, limit(2, Side::Sell, 10015, 2)),
            (47, cancel_of(1)),
            (47, cancel_of(2)),
            (53, limit(3, Side::Buy, 10000, 2)),
            (53, limit(4, Side::Sell, 10010, 2)),
        ]
    );
    // The quote reported at each change of what is placed; the position is 1 from 46.
    assert_eq!(
        numbers(&run, 3, 1),
        [
            (27, vec![10005, 10015, 0]),
            (47, vec![0, 0, 1]),
            (53, vec![10000, 0, 1]),
            (53, vec![10000, 10010, 1]),
        ]
    );
    let told_maker = venue_sent(&run, 1);
    assert!(
        told_maker
            .iter()
            .all(|(_, m)| !matches!(m, FromVenue::Rejected { .. })),
        "{told_maker:?}"
    );
    assert_eq!(trades(&run).len(), 2);
}

/// A halt leaves a quote unplaced rather than refused. The trade at 23 and the halt at 24 reach
/// the maker in one message at 27: a last price of 10010 and a halted market. The maker has a
/// price and sends nothing (the library's check says the market is halted). The market opens at
/// 30; the data of 34 is not halted, and the maker quotes then, around the same last price.
#[test]
fn a_halt_leaves_the_makers_quote_unplaced_until_it_opens() {
    let mut m = market(vec![
        agent("book", 3, "10:B,9990,5;10:S,10010,5"),
        shipped("market_maker", "maker", 3, "spread = 10\nsize = 2\n"),
        agent("taker", 3, "20:B,m,1"),
    ]);
    m.changes = change(24, "trading", "state", "halted") + &change(30, "trading", "state", "open");
    m.end = 60;
    let run = m.run();
    assert_eq!(
        sent(&run, 3),
        [
            (34, limit(1, Side::Buy, 10005, 2)),
            (34, limit(2, Side::Sell, 10015, 2)),
        ]
    );
    assert!(
        venue_sent(&run, 1)
            .iter()
            .all(|(_, m)| !matches!(m, FromVenue::Rejected { .. }))
    );
}

/// The maker never meets its own quote (RFC 015 rule 14, as amended with PR-70c). The last price
/// jumps by more than the spread while the maker's bid is gone and its ask is not: the new bid
/// would meet the ask, and a leg waits until the other quote is gone. The market: `book` rests a
/// bid 9990 (5 lots), an ask 10010 (1 lot) and an ask 10050 (5 lots) at 10; spread 10, size 2.
///
/// `taker` buys one lot at 20 and trades at 10010 (at 23): the maker, told at 27, quotes a bid
/// 10005 (id 1) and an ask 10015 (id 2); they rest at 30 and it is told at 33. `mover` sells two
/// lots at the market at 40: they arrive at 43 and fill the bid (10005, the best), the maker is
/// told at 46 that it is gone and, having seen no new price, sends the bid again at the price it
/// knows, 10005 (id 3). The price (10005) reaches it at 47: the quotes should be 10000 and
/// 10010, the bid on its way cannot be cancelled yet, the ask 10015 is cancelled (arriving at 50).
/// `lifter` buys 5 lots at the market, sent at 48: it arrives at 51, the ask 10015 gone, and
/// trades at 10050, a jump of 45, in the data that reaches the maker at 55.
/// At 52 the maker is told its bid rests, and cancels it (10005 is not 10000); at 53 it is told
/// the ask is gone and sends the ask at the price it knows, 10010 (id 4: no bid of its own is
/// at or above it, the bid 10005 being below). At 55 the last price is 10050: the quotes should be
/// 10045 and 10055. At 58 the bid is gone and the leg is free: a bid at 10045 would meet the ask
/// 10010 on its way to the book (it rests at 56, the maker is told at 59), and **it waits**. At 59
/// the ask rests, and is cancelled (it arrives at 62); at 65 it is gone, and both legs are placed,
/// the bid first: 10045 (id 5), 10055 (id 6). Nothing is cancelled `self-trade`; three trades.
#[test]
fn the_maker_does_not_place_a_bid_that_meets_its_own_ask() {
    let mut m = market(vec![
        agent("book", 3, "10:B,9990,5;10:S,10010,1;10:S,10050,5"),
        shipped("market_maker", "maker", 3, "spread = 10\nsize = 2\n"),
        agent("taker", 3, "20:B,m,1"),
        agent("mover", 3, "40:S,m,2"),
        agent("lifter", 3, "48:B,m,5"),
    ]);
    m.end = 90;
    let run = m.run();
    assert_eq!(
        sent(&run, 3),
        [
            (27, limit(1, Side::Buy, 10005, 2)),
            (27, limit(2, Side::Sell, 10015, 2)),
            (46, limit(3, Side::Buy, 10005, 2)),
            (47, cancel_of(2)),
            (52, cancel_of(3)),
            (53, limit(4, Side::Sell, 10010, 2)),
            (59, cancel_of(4)),
            (65, limit(5, Side::Buy, 10045, 2)),
            (65, limit(6, Side::Sell, 10055, 2)),
        ]
    );
    assert_no_self_trade(&run);
    assert_eq!(trades(&run).len(), 3);
}

/// The same, with every price reflected about 10010 and every side swapped: the last price falls
/// by more than the spread while the maker's ask is gone and its bid is not, and an ask that
/// would meet the bid waits. `book` rests an ask 10030 (5 lots), a bid 10010 (1 lot) and a bid
/// 9970 (5 lots); `taker` sells one lot at 20, `mover` buys two at 40 (they fill the ask 10015),
/// `lifter` sells 5 lots at 48 and trades at 9970. The ticks are those of the case above; at 58
/// the ask is gone and an ask at 9975 would meet the bid 10010, so it waits until 65.
#[test]
fn the_maker_does_not_place_an_ask_that_meets_its_own_bid() {
    let mut m = market(vec![
        agent("book", 3, "10:S,10030,5;10:B,10010,1;10:B,9970,5"),
        shipped("market_maker", "maker", 3, "spread = 10\nsize = 2\n"),
        agent("taker", 3, "20:S,m,1"),
        agent("mover", 3, "40:B,m,2"),
        agent("lifter", 3, "48:S,m,5"),
    ]);
    m.end = 90;
    let run = m.run();
    assert_eq!(
        sent(&run, 3),
        [
            (27, limit(1, Side::Buy, 10005, 2)),
            (27, limit(2, Side::Sell, 10015, 2)),
            (46, limit(3, Side::Sell, 10015, 2)),
            (47, cancel_of(1)),
            (52, cancel_of(3)),
            (53, limit(4, Side::Buy, 10010, 2)),
            (59, cancel_of(4)),
            (65, limit(5, Side::Buy, 9965, 2)),
            (65, limit(6, Side::Sell, 9975, 2)),
        ]
    );
    assert_no_self_trade(&run);
    assert_eq!(trades(&run).len(), 3);
}

/// An equal price meets (a bid at the price of an ask trades with it). The case of the bid above,
/// with `book`'s far ask at 10015 and not 10050: `lifter` trades at 10015, a jump of exactly the
/// spread (10) from 10005, and the bid the maker would place at 58 is 10010, the price of its ask
/// on its way (10010, sent at 53). It waits as before, and at 65 places the bid 10010 and the ask
/// 10020. (`book`'s ask 10015 is ahead of the maker's own, which is cancelled at 50 before the
/// lifter arrives at 51.)
#[test]
fn a_bid_at_the_price_of_its_own_ask_waits_too() {
    let mut m = market(vec![
        agent("book", 3, "10:B,9990,5;10:S,10010,1;10:S,10015,5"),
        shipped("market_maker", "maker", 3, "spread = 10\nsize = 2\n"),
        agent("taker", 3, "20:B,m,1"),
        agent("mover", 3, "40:S,m,2"),
        agent("lifter", 3, "48:B,m,5"),
    ]);
    m.end = 90;
    let run = m.run();
    assert_eq!(
        sent(&run, 3),
        [
            (27, limit(1, Side::Buy, 10005, 2)),
            (27, limit(2, Side::Sell, 10015, 2)),
            (46, limit(3, Side::Buy, 10005, 2)),
            (47, cancel_of(2)),
            (52, cancel_of(3)),
            (53, limit(4, Side::Sell, 10010, 2)),
            (59, cancel_of(4)),
            (65, limit(5, Side::Buy, 10010, 2)),
            (65, limit(6, Side::Sell, 10020, 2)),
        ]
    );
    assert_no_self_trade(&run);
    assert_eq!(trades(&run).len(), 3);
}

/// The same, reflected about 10010: an ask at the price of its own bid waits. `book` rests a bid
/// 10005 (5 lots) where it rested 9970; the last price falls to 10005 and the ask at 58 would be
/// 10010, the price of the bid on its way.
#[test]
fn an_ask_at_the_price_of_its_own_bid_waits_too() {
    let mut m = market(vec![
        agent("book", 3, "10:S,10030,5;10:B,10010,1;10:B,10005,5"),
        shipped("market_maker", "maker", 3, "spread = 10\nsize = 2\n"),
        agent("taker", 3, "20:S,m,1"),
        agent("mover", 3, "40:B,m,2"),
        agent("lifter", 3, "48:S,m,5"),
    ]);
    m.end = 90;
    let run = m.run();
    assert_eq!(
        sent(&run, 3),
        [
            (27, limit(1, Side::Buy, 10005, 2)),
            (27, limit(2, Side::Sell, 10015, 2)),
            (46, limit(3, Side::Sell, 10015, 2)),
            (47, cancel_of(1)),
            (52, cancel_of(3)),
            (53, limit(4, Side::Buy, 10010, 2)),
            (59, cancel_of(4)),
            (65, limit(5, Side::Buy, 10000, 2)),
            (65, limit(6, Side::Sell, 10010, 2)),
        ]
    );
    assert_no_self_trade(&run);
    assert_eq!(trades(&run).len(), 3);
}

/// The maker (session 1) is never told `self-trade`.
fn assert_no_self_trade(run: &host::Host) {
    let told: Vec<_> = venue_sent(run, 1)
        .into_iter()
        .filter(|(_, m)| {
            matches!(
                m,
                FromVenue::Cancelled {
                    reason: Cancellation::SelfTrade,
                    ..
                }
            )
        })
        .collect();
    assert_eq!(told, [], "the maker was told self-trade");
}

/// Two rises in a row make the follower buy at market: the last trades are 10001, 10002 and
/// 10003, at 23, 33 and 43, and each is in the data at the follower 4 ticks after. At 47 the
/// second rise is seen and the follower buys one lot (id 1). It trades at 10004; the next last
/// (10004, seen at 54) is only one rise since.
#[test]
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
    // The first notice: 100 lost at tick 3. By the time it is written at 9 the four answers have
    // arrived before it (the venue's identity is below the owner's) and the flooder has flooded
    // at each: the first of them gets 4 through and loses 100, and the other three lose 104
    // each, the loss being sticky for the instant: 100 + 100 + 3 * 104 = 512 not sent so far.
    assert_eq!(numbers(&run, 2, 1)[0], (9, vec![100, 512]));
    assert_eq!(logged(&run, "market.throttled").len(), 1);
    // Four of the first 104 got through: their ids are 1 to 4.
    let first: Vec<_> = host::sends(&run, 2).into_iter().take(104).collect();
    assert_eq!(first.len(), 104);
}

/// Each malformed form of RFC 015 rule 12, one every 10 ticks from 10, and the venue's answer to
/// each 6 ticks after the send: `malformed`, the request the kind says, the `client-id` it could
/// read or zero. The orders' ids run 1 to 9 (a form that cannot be read still takes its id).
#[test]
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
