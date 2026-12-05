//! The guest library's book-keeping against the venue (RFC 015 rule 13; checklist B-69),
//! hand-worked before the code: a scripted agent sends what the library is asked about, one step
//! at a time and far enough apart (latency 3, steps 10 ticks apart) that every answer to a step
//! has reached the agent before the next, and the library, fed the messages the agent was told,
//! says before each step what the venue then does.

mod market_kit;

use florn_guest_market::{
    Cancel, Order, OrderKind, Outgoing, Session, Side, VenueMessage, WouldRefuse,
};
use market_kit::*;

/// Everything an agent was told, as the library reads it: the tick it arrived and the message.
fn heard(run: &florn_conformance::host::Host, actor: u32) -> Vec<(u64, VenueMessage)> {
    florn_conformance::host::reports(run, actor, 1)
        .into_iter()
        .map(|(at, report)| {
            let hex = std::str::from_utf8(&report[4..]).expect("text");
            let bytes = florn_host::world::unhex(hex).expect("hexadecimal");
            (
                at.tick,
                VenueMessage::decode(&bytes).expect("a message of the venue"),
            )
        })
        .collect()
}

/// One step of the script.
#[derive(Clone, Copy)]
enum Step {
    Buy(i64, u64),
    Sell(i64, u64),
    BuyAtMarket(u64),
    Cancel(u64),
    /// This many buys in one instant, each of one lot at the price.
    Flood(u64, i64),
}

impl Step {
    fn text(&self, tick: u64) -> String {
        match *self {
            Step::Buy(p, q) => format!("{tick}:B,{p},{q}"),
            Step::Sell(p, q) => format!("{tick}:S,{p},{q}"),
            Step::BuyAtMarket(q) => format!("{tick}:B,m,{q}"),
            Step::Cancel(id) => format!("{tick}:C,{id}"),
            Step::Flood(n, p) => format!("{tick}:F,{n},{p},1"),
        }
    }

    /// The messages the step sends, booked in the session as the guest does, each with what the
    /// library said about it just before.
    fn book(&self, s: &mut Session) -> Vec<(&'static str, u64)> {
        let mut out = Vec::new();
        let mut order = |s: &mut Session, side, kind, quantity| {
            let would = s.would_send(&Outgoing::Order(Order {
                instrument: INSTRUMENT,
                client_id: s.next_client_id(),
                side,
                kind,
                quantity,
            }));
            let id = s.order_unchecked(side, kind, quantity).client_id;
            out.push((would.err().map_or("ok", WouldRefuse::name), id));
        };
        match *self {
            Step::Buy(p, q) => order(s, Side::Buy, OrderKind::Limit(p), q),
            Step::Sell(p, q) => order(s, Side::Sell, OrderKind::Limit(p), q),
            Step::BuyAtMarket(q) => order(s, Side::Buy, OrderKind::Market, q),
            Step::Flood(n, p) => {
                for _ in 0..n {
                    order(s, Side::Buy, OrderKind::Limit(p), 1);
                }
            }
            Step::Cancel(id) => {
                let would = s.would_send(&Outgoing::Cancel(Cancel {
                    instrument: INSTRUMENT,
                    client_id: id,
                }));
                s.cancel_unchecked(id);
                out.push((would.err().map_or("ok", WouldRefuse::name), id));
            }
        }
        out
    }
}

/// The library, fed what the agent was told up to each step and asked at each step what the venue
/// will say; the session once everything the agent was told has been fed, and for each message
/// the step sent: the library's answer, the id, and whether it was a cancel.
fn follow(
    told: &[(u64, VenueMessage)],
    steps: &[(u64, Step)],
) -> (Session, Vec<(&'static str, u64, bool)>) {
    let mut s = Session::new(0);
    let mut fed = 0;
    let mut said = Vec::new();
    for (tick, step) in steps {
        while fed < told.len() && told[fed].0 < *tick {
            s.observe(&told[fed].1);
            fed += 1;
        }
        let cancel = matches!(step, Step::Cancel(_));
        for (name, id) in step.book(&mut s) {
            said.push((name, id, cancel));
        }
    }
    for (_, message) in &told[fed..] {
        s.observe(message);
    }
    (s, said)
}

/// Every limit of the session, each hit once, and the throttle: the limits are 10 lots an order,
/// 20 lots of position, 3 orders resting and 4 messages in flight. The ids are the script's (a
/// cancel takes none). By id: 1 and 2 are priced outside 1 to 100,000 steps; 3 is 11 lots; 4 is
/// none; 5 and 6 rest 10 lots each (20 of the 20 allowed); 7 would pass 20; 8 rests a sell of 10
/// (three resting now); 9 is a fourth limit order; 10 is a market buy that would pass 20. The
/// cancel of 99 names no order; the cancel of 5 frees an order and 10 lots. At tick 140 five buys
/// of one lot go in one instant with two resting: 11 rests (three resting), 12 to 14 are refused
/// for the count, and 15, the fifth message on the way, is lost to the throttle. At 150 trading is
/// halted; the data of tick 151 reaches the agent at 154 and the order at 160 is refused for it.
#[test]
#[ignore = "PR-69, until the library is written"]
fn the_library_says_what_the_venue_says_for_every_limit() {
    use Step::*;
    let steps: Vec<(u64, Step)> = vec![
        (20, Buy(0, 1)),
        (30, Buy(100_001, 1)),
        (40, Buy(100, 11)),
        (50, Buy(100, 0)),
        (60, Buy(100, 10)),
        (70, Buy(99, 10)),
        (80, Buy(98, 1)),
        (90, Sell(200, 10)),
        (100, Sell(201, 1)),
        (110, BuyAtMarket(1)),
        (120, Cancel(99)),
        (130, Cancel(5)),
        (140, Flood(5, 100)),
        (160, Buy(100, 1)),
    ];
    let script: Vec<String> = steps.iter().map(|(t, s)| s.text(*t)).collect();
    let mut m = market(vec![agent("f", 3, &script.join(";")).attrs(
        "max-order = 10\nmax-position = 20\nmax-resting = 3\nmax-in-flight = 4",
    )]);
    m.end = 200;
    m.changes = change(150, "trading", "state", "halted");
    let run = m.run();
    let told = heard(&run, 2);
    assert!(told.len() > 20);

    // What the venue did, by the id of the order: its rejection's name, or `in-flight` when the
    // notice names it as lost, or `ok`.
    let venue = |id: u64, cancel: bool| -> String {
        for (_, m) in &told {
            match m {
                VenueMessage::Rejected(r)
                    if r.client_id == id
                        && (r.request == florn_guest_market::Request::Cancel) == cancel =>
                {
                    return r.reason.name().to_string();
                }
                VenueMessage::Throttled(t) if !cancel && (t.first..=t.last).contains(&id) => {
                    return "in-flight".to_string();
                }
                _ => {}
            }
        }
        "ok".to_string()
    };

    let (s, library) = follow(&told, &steps);
    let said: Vec<(String, String)> = library
        .iter()
        .map(|(name, id, cancel)| (name.to_string(), venue(*id, *cancel)))
        .collect();
    let table: Vec<&str> = said.iter().map(|(a, _)| a.as_str()).collect();
    assert_eq!(
        table,
        [
            "price-range",
            "price-range",
            "size-limit",
            "quantity-zero",
            "ok",
            "ok",
            "position-limit",
            "ok",
            "resting-limit",
            "position-limit",
            "order-unknown",
            "ok",
            "ok",
            "resting-limit",
            "resting-limit",
            "resting-limit",
            "in-flight",
            "halted",
        ]
    );
    for (i, (library, venue)) in said.iter().enumerate() {
        assert_eq!(library, venue, "message {i}");
    }

    // Everything is answered at the end: nothing in flight, three orders resting (6, 8 and 11),
    // and the notice's count of what was not sent.
    assert_eq!(s.in_flight(), 0);
    assert_eq!(s.not_sent(), 1);
    let resting: Vec<(u64, Side, i64, u64)> = s
        .resting()
        .iter()
        .map(|r| (r.client_id, r.side, r.price, r.quantity))
        .collect();
    assert_eq!(
        resting,
        [
            (6, Side::Buy, 99, 10),
            (8, Side::Sell, 200, 10),
            (11, Side::Buy, 100, 1)
        ]
    );
    assert!(s.halted());
}

/// The book-keeping follows the venue's own account through fills. `f` bids 5 lots at 100 (id 1,
/// resting at 13); `g` sells 3 at 100 at tick 20 and trades them (`f` is told at 26 with 2 left);
/// `f` offers 4 at 105 at 40 (id 2); `g` buys 2 at market at 60 and takes them (`f` is told at
/// 66). `f` is long 3 less 2 = 1 lot with 2 resting on each side.
#[test]
#[ignore = "PR-69, until the library is written"]
fn the_library_follows_the_venues_account_through_fills() {
    let mut m = market(vec![
        agent("f", 3, "10:B,100,5;40:S,105,4"),
        agent("g", 3, "20:S,100,3;60:B,m,2"),
    ]);
    m.end = 100;
    let run = m.run();
    let steps = [(10, Step::Buy(100, 5)), (40, Step::Sell(105, 4))];
    let (s, _) = follow(&heard(&run, 2), &steps);
    assert_eq!(field(&run, 100, "position"), "1");
    assert_eq!(field(&run, 100, "resting"), "2");
    assert_eq!(s.position(), 1);
    let resting: Vec<(u64, Side, i64, u64)> = s
        .resting()
        .iter()
        .map(|r| (r.client_id, r.side, r.price, r.quantity))
        .collect();
    assert_eq!(resting, [(1, Side::Buy, 100, 2), (2, Side::Sell, 105, 2)]);
    assert_eq!((s.in_flight(), s.worst_position()), (0, (-1, 3)));
}
