//! The market's contract with an agent (RFC 015 rules 5, 11 and 12; PR-65). Each layout of rule
//! 12 is written out here byte by byte from the RFC's table, and both readings of it, the Host's
//! (`florn-domain-market`) and the guest library's (`florn-guest-market`), are held to those
//! bytes and to each other. Then the agent's world: what is admitted, and what is refused.

use std::collections::BTreeMap;

use florn_conformance::scenario::Scenario;
use florn_conformance::{guests, host};
use florn_domain_market::wire::{
    self, Cancellation, FromVenue, Level, Liquidity, Malformed, Rejection, Request, Side, Status,
    ToVenue,
};
use florn_guest_market as guest;
use florn_host::{HostError, Intervention, Run};

/// A message of `size` bytes with its header (layout 1, the kind, instrument 7) and the fields
/// at their offsets; every other byte zero.
fn bytes(kind: u8, size: usize, fields: &[(usize, &[u8])]) -> Vec<u8> {
    let mut b = vec![0u8; size];
    b[0] = 1;
    b[1] = kind;
    b[4..8].copy_from_slice(&7u32.to_le_bytes());
    for (at, value) in fields {
        b[*at..*at + value.len()].copy_from_slice(value);
    }
    b
}

fn w(v: u64) -> [u8; 8] {
    v.to_le_bytes()
}

fn s(v: i64) -> [u8; 8] {
    v.to_le_bytes()
}

/// A message to the venue: its bytes, as the Host reads it, and as the guest library does.
type Sent = (
    Vec<u8>,
    ToVenue,
    Option<guest::Order>,
    Option<guest::Cancel>,
);

/// Rule 12's orders and cancels, each as both readings have it.
fn to_venue() -> Vec<Sent> {
    let order = |client_id, side, price: Option<i64>, quantity| ToVenue::Order {
        instrument: 7,
        client_id,
        side,
        price,
        quantity,
    };
    let guests = |client_id, side, kind, quantity| guest::Order {
        instrument: 7,
        client_id,
        side,
        kind,
        quantity,
    };
    vec![
        (
            bytes(
                1,
                40,
                &[
                    (8, &w(0x0102_0304_0506_0708)),
                    (16, &[1, 1]),
                    (24, &s(-5)),
                    (32, &w(12)),
                ],
            ),
            order(0x0102_0304_0506_0708, Side::Buy, Some(-5), 12),
            Some(guests(
                0x0102_0304_0506_0708,
                guest::Side::Buy,
                guest::OrderKind::Limit(-5),
                12,
            )),
            None,
        ),
        (
            bytes(1, 40, &[(8, &w(9)), (16, &[2, 2]), (32, &w(u64::MAX))]),
            order(9, Side::Sell, None, u64::MAX),
            Some(guests(
                9,
                guest::Side::Sell,
                guest::OrderKind::Market,
                u64::MAX,
            )),
            None,
        ),
        (
            bytes(2, 16, &[(8, &w(3))]),
            ToVenue::Cancel {
                instrument: 7,
                client_id: 3,
            },
            None,
            Some(guest::Cancel {
                instrument: 7,
                client_id: 3,
            }),
        ),
    ]
}

/// Rule 12's messages of the venue, each as both readings have it.
fn from_venue() -> Vec<(Vec<u8>, FromVenue, guest::VenueMessage)> {
    use guest::VenueMessage as G;
    vec![
        (
            bytes(
                16,
                64,
                &[
                    (8, &s(1)),
                    (16, &s(100_000)),
                    (24, &w(100)),
                    (32, &w(1000)),
                    (40, &w(50)),
                    (48, &w(16)),
                    (56, &[2]),
                ],
            ),
            FromVenue::Instrument {
                instrument: 7,
                min_price: 1,
                max_price: 100_000,
                max_order: 100,
                max_position: 1000,
                max_resting: 50,
                max_in_flight: 16,
                status: Status::Halted,
            },
            G::Instrument(guest::InstrumentInfo {
                instrument: 7,
                min_price: 1,
                max_price: 100_000,
                max_order: 100,
                max_position: 1000,
                max_resting: 50,
                max_in_flight: 16,
                status: guest::Status::Halted,
            }),
        ),
        (
            bytes(
                17,
                24,
                &[(8, &w(4)), (16, &[2]), (18, &11u16.to_le_bytes())],
            ),
            FromVenue::Rejected {
                instrument: 7,
                client_id: 4,
                request: Request::Cancel,
                reason: Rejection::OrderUnknown,
            },
            G::Rejected(guest::Rejected {
                instrument: 7,
                client_id: 4,
                request: guest::Request::Cancel,
                reason: guest::Rejection::OrderUnknown,
            }),
        ),
        (
            bytes(18, 24, &[(8, &w(5)), (16, &w(6))]),
            FromVenue::Rested {
                instrument: 7,
                client_id: 5,
                quantity: 6,
            },
            G::Rested(guest::Rested {
                instrument: 7,
                client_id: 5,
                quantity: 6,
            }),
        ),
        (
            bytes(
                19,
                48,
                &[
                    (8, &w(5)),
                    (16, &s(10_050)),
                    (24, &w(2)),
                    (32, &w(3)),
                    (40, &[2]),
                ],
            ),
            FromVenue::Filled {
                instrument: 7,
                client_id: 5,
                price: 10_050,
                quantity: 2,
                remaining: 3,
                liquidity: Liquidity::Incoming,
            },
            G::Filled(guest::Filled {
                instrument: 7,
                client_id: 5,
                price: 10_050,
                quantity: 2,
                remaining: 3,
                liquidity: guest::Liquidity::Incoming,
            }),
        ),
        (
            bytes(
                20,
                32,
                &[(8, &w(8)), (16, &w(9)), (24, &3u16.to_le_bytes())],
            ),
            FromVenue::Cancelled {
                instrument: 7,
                client_id: 8,
                quantity: 9,
                reason: Cancellation::SelfTrade,
            },
            G::Cancelled(guest::Cancelled {
                instrument: 7,
                client_id: 8,
                quantity: 9,
                reason: guest::Cancellation::SelfTrade,
            }),
        ),
        (
            // A bid and a last trade, no ask, trading halted.
            bytes(
                21,
                64,
                &[
                    (8, &s(99)),
                    (16, &w(10)),
                    (40, &s(101)),
                    (48, &w(1)),
                    (56, &[0b1101]),
                ],
            ),
            FromVenue::MarketData {
                instrument: 7,
                bid: Some(Level {
                    price: 99,
                    quantity: 10,
                }),
                ask: None,
                last: Some(Level {
                    price: 101,
                    quantity: 1,
                }),
                halted: true,
            },
            G::MarketData(guest::MarketData {
                instrument: 7,
                bid: Some(guest::Level {
                    price: 99,
                    quantity: 10,
                }),
                ask: None,
                last: Some(guest::Level {
                    price: 101,
                    quantity: 1,
                }),
                halted: true,
            }),
        ),
        (
            // An ask alone.
            bytes(21, 64, &[(24, &s(102)), (32, &w(4)), (56, &[0b10])]),
            FromVenue::MarketData {
                instrument: 7,
                bid: None,
                ask: Some(Level {
                    price: 102,
                    quantity: 4,
                }),
                last: None,
                halted: false,
            },
            G::MarketData(guest::MarketData {
                instrument: 7,
                bid: None,
                ask: Some(guest::Level {
                    price: 102,
                    quantity: 4,
                }),
                last: None,
                halted: false,
            }),
        ),
        (
            bytes(22, 40, &[(8, &w(1)), (16, &w(2)), (24, &w(3)), (32, &w(4))]),
            FromVenue::Throttled {
                instrument: 7,
                dropped: 1,
                first: 2,
                last: 3,
                total: 4,
            },
            G::Throttled(guest::Throttled {
                instrument: 7,
                dropped: 1,
                first: 2,
                last: 3,
                total: 4,
            }),
        ),
    ]
}

#[test]
fn every_order_and_cancel_round_trips_through_both_readings() {
    for (b, host, order, cancel) in to_venue() {
        assert_eq!(wire::decode_to_venue(&b), Ok(host), "{b:?}");
        assert_eq!(host.encode(), b);
        assert_eq!(guest::Order::decode(&b), order);
        assert_eq!(guest::Cancel::decode(&b), cancel);
        if let Some(o) = order {
            assert_eq!(o.encode().as_slice(), b);
        }
        if let Some(c) = cancel {
            assert_eq!(c.encode().as_slice(), b);
        }
        assert_eq!(wire::decode_from_venue(&b), None);
        assert_eq!(guest::VenueMessage::decode(&b), None);
    }
}

#[test]
fn every_message_of_the_venue_round_trips_through_both_readings() {
    for (b, host, theirs) in from_venue() {
        assert_eq!(wire::decode_from_venue(&b), Some(host), "{b:?}");
        assert_eq!(host.encode(), b);
        assert_eq!(guest::VenueMessage::decode(&b), Some(theirs));
        assert_eq!(theirs.encode(), b);
    }
}

/// The enumerations are numbered from 1 and named as RFC 016 rules 5 and 6 name them.
#[test]
fn the_enumerations_are_rfc_016s() {
    let rfc = ["accepted", "done"]
        .iter()
        .find_map(|d| {
            std::fs::read_to_string(
                guests::workspace().join(format!("rfcs/{d}/016-market-venue.md")),
            )
            .ok()
        })
        .expect("RFC 016");
    let table = |from: &str, to: &str| -> Vec<(u16, String)> {
        let a = rfc.find(from).unwrap();
        let b = a + rfc[a..].find(to).unwrap();
        rfc[a..b]
            .lines()
            .filter_map(|l| {
                let mut cells = l.split('|').map(str::trim).skip(1);
                let number = cells.next()?.parse().ok()?;
                Some((number, cells.next()?.trim_matches('`').to_string()))
            })
            .collect()
    };
    // The catalogue's sets of the same names (RFC 007 section 4.5) hold them in that order.
    let catalogued = |set: &str, from: &str, to: &str| {
        let (_, values) = florn_control::catalogue::ENUMERATIONS
            .iter()
            .find(|(s, _)| *s == set)
            .expect("a set of the catalogue");
        let names: Vec<String> = table(from, to).into_iter().map(|(_, name)| name).collect();
        assert_eq!(values.to_vec(), names, "{set}");
    };
    catalogued("market-rejection", "**Rule 5.**", "**Rule 6.**");
    catalogued("market-cancellation", "**Rule 6.**", "## 5.");
    let rejections = table("**Rule 5.**", "**Rule 6.**");
    assert_eq!(rejections.len(), guest::Rejection::ALL.len());
    for (number, name) in rejections {
        let host = Rejection::of(number).expect("the Host's value");
        let theirs = guest::Rejection::ALL[usize::from(number) - 1];
        assert_eq!(
            (host.name(), theirs.name(), theirs as u16),
            (&*name, &*name, number)
        );
    }
    assert_eq!(Rejection::of(0), None);
    assert_eq!(Rejection::of(guest::Rejection::ALL.len() as u16 + 1), None);
    let cancellations = table("**Rule 6.**", "## 5.");
    assert_eq!(cancellations.len(), guest::Cancellation::ALL.len());
    for (number, name) in cancellations {
        let host = Cancellation::of(number).expect("the Host's value");
        let theirs = guest::Cancellation::ALL[usize::from(number) - 1];
        assert_eq!(
            (host.name(), theirs.name(), theirs as u16),
            (&*name, &*name, number)
        );
    }
    assert_eq!(Cancellation::of(0), None);
    assert_eq!(
        Cancellation::of(guest::Cancellation::ALL.len() as u16 + 1),
        None
    );
}

/// Bytes that are no order and no cancel: refused with the request their kind gives and the
/// `client-id` that could be read, or zero (rule 12).
#[test]
fn each_malformed_form_is_refused_with_its_request_and_its_readable_client_id() {
    let order = || to_venue()[0].0.clone();
    let cancel = || to_venue()[2].0.clone();
    let market = || to_venue()[1].0.clone();
    let id = 0x0102_0304_0506_0708;
    let with = |mut b: Vec<u8>, at: usize, v: u8| {
        b[at] = v;
        b
    };
    let cut = |mut b: Vec<u8>, n: usize| {
        b.truncate(n);
        b
    };
    let longer = |mut b: Vec<u8>| {
        b.push(0);
        b
    };
    use Request::{Cancel, Order, Unreadable};
    let mut cases: Vec<(&str, Vec<u8>, Request, u64)> = vec![
        ("layout 0", with(order(), 0, 0), Order, id),
        ("layout 2", with(cancel(), 0, 2), Cancel, 3),
        ("zero byte 2", with(order(), 2, 1), Order, id),
        ("zero byte 3", with(cancel(), 3, 1), Cancel, 3),
        ("kind 0", with(order(), 1, 0), Unreadable, 0),
        ("kind 3", with(order(), 1, 3), Unreadable, 0),
        ("side 0", with(order(), 16, 0), Order, id),
        ("side 3", with(order(), 16, 3), Order, id),
        ("type 0", with(order(), 17, 0), Order, id),
        ("type 3", with(order(), 17, 3), Order, id),
        (
            "a market order with a price",
            with(market(), 24, 1),
            Order,
            9,
        ),
        (
            "a market order's price in its last byte",
            with(market(), 31, 0x80),
            Order,
            9,
        ),
        ("one byte short", cut(order(), 39), Order, id),
        ("one byte long", longer(order()), Order, id),
        ("a cancel's size for an order", cut(order(), 16), Order, id),
        ("a cancel one byte long", longer(cancel()), Cancel, 3),
        ("no whole client-id", cut(order(), 15), Order, 0),
        ("the header alone", cut(cancel(), 8), Cancel, 0),
        ("less than a header", cut(order(), 7), Order, 0),
        ("the kind's byte alone", cut(order(), 2), Order, 0),
        ("one byte", cut(order(), 1), Unreadable, 0),
        ("nothing", Vec::new(), Unreadable, 0),
    ];
    for at in 18..24 {
        cases.push(("a zero byte of an order", with(order(), at, 1), Order, id));
    }
    // A message of the venue sent to it is of no kind it knows.
    for (b, _, _) in from_venue() {
        cases.push(("a message of the venue", b, Unreadable, 0));
    }
    for (what, b, request, client_id) in cases {
        assert_eq!(
            wire::decode_to_venue(&b),
            Err(Malformed { request, client_id }),
            "{what}: {b:?}"
        );
        assert_eq!(guest::Order::decode(&b), None, "{what}");
        assert_eq!(guest::Cancel::decode(&b), None, "{what}");
    }
}

/// The two readings take and refuse the same bytes: every message with each of its bytes
/// changed, one byte short and one byte long.
#[test]
fn the_two_readings_take_and_refuse_the_same_bytes() {
    let all = to_venue()
        .into_iter()
        .map(|(b, ..)| b)
        .chain(from_venue().into_iter().map(|(b, ..)| b));
    let agree = |b: &[u8]| {
        let order = guest::Order::decode(b).map(|o| o.encode().to_vec());
        let cancel = guest::Cancel::decode(b).map(|c| c.encode().to_vec());
        assert_eq!(
            wire::decode_to_venue(b).ok().map(|m| m.encode()),
            order.or(cancel),
            "{b:?}"
        );
        let theirs = guest::VenueMessage::decode(b).map(|m| m.encode());
        let host = wire::decode_from_venue(b).map(|m| m.encode());
        assert_eq!(host, theirs, "{b:?}");
        // What is taken is exactly what was read: nothing is guessed, padded or cut.
        for again in [wire::decode_to_venue(b).ok().map(|m| m.encode()), host]
            .into_iter()
            .flatten()
        {
            assert_eq!(again, b);
        }
    };
    for b in all {
        for at in 0..b.len() {
            for v in [0, 1, 2, 3, 4, 5, 11, 12, 16, 22, 23, 0x80, 0xff] {
                let mut c = b.clone();
                c[at] = v;
                agree(&c);
            }
        }
        agree(&b[..b.len() - 1]);
        agree(&[&b[..], &[0]].concat());
    }
}

#[test]
fn an_inspector_shows_a_message_by_its_names() {
    use florn_host::domain::Domain;
    let market = florn_domain_market::MarketDomain::new(Vec::new());
    let shown = |b: &[u8]| -> Option<String> {
        market.decode("market", b).map(|fields| {
            fields
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join(" ")
        })
    };
    assert_eq!(
        shown(&to_venue()[1].0).as_deref(),
        Some(
            "kind=order instrument=7 client-id=9 side=sell type=market price=none quantity=18446744073709551615"
        )
    );
    assert_eq!(
        shown(&from_venue()[1].0).as_deref(),
        Some("kind=rejected instrument=7 client-id=4 request=cancel reason=order-unknown")
    );
    assert_eq!(
        shown(&from_venue()[5].0).as_deref(),
        Some("kind=market-data instrument=7 bid=99 × 10 ask=none last=101 × 1 halted=true")
    );
    assert_eq!(shown(b"not a message"), None);
    assert_eq!(market.decode("ospf", &to_venue()[1].0), None);
}

// The agent's world.

const CORE: &str = "florn:core/guest@0.1.0";
const AGENT: &str = "florn:market/agent@0.1.0";
const SESSION_PORT: &str =
    "[[ports]]\nkind = \"venue\"\ntype = \"market/session\"\nmin = 1\nmax = 1\n";
const IS_AGENT: &str = "[market]\nkind = \"agent\"\n";

/// A module manifest of `world` with the given ports and the rest.
fn module(world: &str, ports: &str, rest: &str) -> Vec<u8> {
    guests::idle(&format!(
        "florn-module = 1\nworld = \"{world}\"\nkind = \"trader\"\n\n{ports}\n{rest}\n[resources]\nmemory = \"256KiB\"\n"
    ))
}

fn telemetry(fields: &[(&str, &str)]) -> String {
    let fields: Vec<String> = fields
        .iter()
        .map(|(n, t)| format!("{{ name = \"{n}\", type = \"{t}\" }}"))
        .collect();
    format!(
        "[[telemetry]]\nchannel = 1\nname = \"quote\"\nfields = [{}]\n",
        fields.join(", ")
    )
}

/// A venue and one module actor on a session, with the module under `agent`; `more` adds
/// modules and actors.
fn scenario(bytes: Vec<u8>, contract: &str, more: &str) -> Scenario {
    let text = format!(
        r#"florn = 1
name = "agent"
domains = ["core", "market"]

[time]
tick = "1ns"
end = "1000ns"

[order]
tie = "by-seed"

[seed]
root = 1

[limits.default]
memory = "2MiB"

[market]
bar-span = "100ns"

[[market.instruments]]
id = 7
name = "ACME"
currency = "CR"
price-step = "0.01CR"
min-price = "0.01CR"
max-price = "1000.00CR"

[modules.agent]
sha256 = "@agent@"
contract = "{contract}"

[[actors]]
id = 1
name = "venue"
kind = "builtin"
builtin = "market/venue"
ports = [{{ id = 0, name = "s1", type = "market/session" }}]

[[actors]]
id = 2
name = "trader"
kind = "module"
module = "agent"
ports = [{{ id = 0, name = "venue", type = "market/session" }}]

[[connections]]
id = 100
name = "s1"
type = "market/session"
ports = ["venue.s1", "trader.venue"]
[connections.attrs]
latency = "5ns"
{more}
"#
    );
    Scenario::raw("agent", 1000, text, &["agent"]).module("agent", bytes)
}

/// What a refused run was told: each note's code and parameters.
type Told = Vec<(String, BTreeMap<String, String>)>;

fn start(s: &Scenario) -> Result<host::Host, Told> {
    let told = |n: &florn_control::Notification| {
        n.check().unwrap_or_else(|e| panic!("{}: {e:?}", n.code));
        let params = n
            .params
            .iter()
            .map(|(k, v)| {
                let text = match v {
                    florn_control::Value::Name(s) | florn_control::Value::Text(s) => s.clone(),
                    other => format!("{other:?}"),
                };
                (k.clone(), text)
            })
            .collect();
        (n.code.clone(), params)
    };
    match Run::new(
        host::engine(),
        host::admission(),
        &mut florn_platform::FixedPlatform::default(),
        &host::domains(),
        s.manifest(),
        &s.modules(),
        florn_host::Seed::Given(1),
        host::options(),
    ) {
        Ok(run) => Ok(run),
        Err(HostError::Domain(notes)) => Err(notes.iter().map(told).collect()),
        Err(other) => panic!("{other}"),
    }
}

/// The one refusal a scenario meets: its code and parameters.
#[track_caller]
fn refused(s: &Scenario, code: &str, want: &[(&str, &str)]) {
    let notes = match start(s) {
        Ok(_) => panic!("{code}: the run started"),
        Err(notes) => notes,
    };
    let codes: Vec<&str> = notes.iter().map(|(c, _)| c.as_str()).collect();
    assert_eq!(codes, [code], "{notes:?}");
    let found: Vec<(&str, &str)> = notes[0]
        .1
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let mut want = want.to_vec();
    want.sort_unstable();
    assert_eq!(found, want);
}

#[track_caller]
fn accepted(s: &Scenario) {
    if let Err(notes) = start(s) {
        panic!("{notes:?}");
    }
}

#[test]
fn an_agent_is_admitted_and_the_venues_messages_reach_it() {
    let bytes = guests::bytes("market_listener");
    let mut run = start(&scenario(bytes, AGENT, "")).unwrap_or_else(|e| panic!("{e:?}"));
    // The venue sends `instrument` itself (RFC 016 rule 9); a test intervention (rule 17)
    // stands for the messages that nothing here makes it send.
    let instrument = from_venue()[0].0.clone();
    let data = from_venue()[5].0.clone();
    for (at, payload) in [(10, instrument), (20, data), (30, b"hello".to_vec())] {
        run.intervene(
            Some(at),
            &Intervention::Message {
                actor: 2,
                port: 0,
                payload,
            },
        );
    }
    run.run_to_end();
    assert_eq!(host::faults(&run), []);
    let told = |channel| -> Vec<Vec<u8>> {
        host::reports(&run, 2, channel)
            .into_iter()
            .map(|(_, p)| p)
            .collect()
    };
    // The venue's `instrument` and then the intervention's.
    let heard = [s(1), s(100_000)].concat();
    assert_eq!(told(1), [heard.clone(), heard]);
    assert_eq!(told(2), [[&s(99)[..], &[1]].concat()]);
    assert_eq!(
        told(0),
        [b"a message that is not the venue's was not read".to_vec()]
    );
}

#[test]
fn a_module_of_another_world_with_a_session_port_is_not_an_agent() {
    refused(
        &scenario(module(CORE, SESSION_PORT, ""), CORE, ""),
        "market.not-agent",
        &[("module", "agent"), ("kind", "trader")],
    );
    // Saying it is an agent does not make it one: the world does.
    refused(
        &scenario(module(CORE, SESSION_PORT, IS_AGENT), CORE, ""),
        "market.not-agent",
        &[("module", "agent"), ("kind", "trader")],
    );
}

#[test]
fn an_agent_says_that_it_is_one_and_has_its_one_session_port() {
    accepted(&scenario(module(AGENT, SESSION_PORT, IS_AGENT), AGENT, ""));
    let not_agent = |ports: &str, rest: &str| {
        refused(
            &scenario(module(AGENT, ports, rest), AGENT, ""),
            "market.not-agent",
            &[("module", "agent"), ("kind", "trader")],
        );
    };
    not_agent(SESSION_PORT, "");
    not_agent(SESSION_PORT, "[market]\n");
    not_agent(&SESSION_PORT.replace("max = 1", "max = 2"), IS_AGENT);
    not_agent(&SESSION_PORT.replace("min = 1", "min = 0"), IS_AGENT);
    not_agent("", IS_AGENT);
    not_agent(
        &SESSION_PORT.replace("market/session", "core/port"),
        IS_AGENT,
    );
    refused(
        &scenario(
            module(AGENT, SESSION_PORT, "[market]\nkind = \"risk\"\n"),
            AGENT,
            "",
        ),
        "market.kind-unknown",
        &[("module", "agent"), ("kind", "risk")],
    );
}

/// An agent reports no floating point (FIN-012); a module that is no agent, beside it, may.
#[test]
fn an_agent_reports_no_floating_point() {
    let exact = telemetry(&[("a", "bool"), ("b", "u64"), ("c", "s64"), ("d", "text")]);
    accepted(&scenario(
        module(AGENT, SESSION_PORT, &format!("{IS_AGENT}{exact}")),
        AGENT,
        "",
    ));
    for ty in ["f64", "bytes"] {
        let t = telemetry(&[("mid", ty), ("n", "u64")]);
        refused(
            &scenario(
                module(AGENT, SESSION_PORT, &format!("{IS_AGENT}{t}")),
                AGENT,
                "",
            ),
            "market.telemetry-float",
            &[("module", "agent"), ("channel", "quote"), ("field", "mid")],
        );
    }
    // A module of the core world with an `f64` field, on no session.
    let beside = format!(
        "\n[modules.meter]\nsha256 = \"@meter@\"\ncontract = \"{CORE}\"\n\n[[actors]]\nid = 3\nname = \"meter\"\nkind = \"module\"\nmodule = \"meter\"\n"
    );
    let mut s = scenario(module(AGENT, SESSION_PORT, IS_AGENT), AGENT, &beside);
    s.raw.as_mut().expect("raw").1.push("meter");
    accepted(&s.module("meter", module(CORE, "", &telemetry(&[("mid", "f64")]))));
}

/// Rule 5: a parameter in a currency is in the instrument's price step exactly.
#[test]
fn an_agents_money_is_in_the_instruments_price_step() {
    let params = |unit: &str| {
        format!(
            "{IS_AGENT}[[params]]\nname = \"edge\"\ntype = \"integer\"\nrequired = false\ndefault = \"0{symbol}\"\nunit = \"{unit}\"\n",
            symbol = unit.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.'),
        )
    };
    let with = |unit: &str| scenario(module(AGENT, SESSION_PORT, &params(unit)), AGENT, "");
    // The step, however it is written; a unit of the core; and a plain integer.
    accepted(&with("0.01CR"));
    accepted(&with("0.010CR"));
    accepted(&with("1ms"));
    accepted(&with("1KiB"));
    for unit in ["0.05CR", "1CR", "0.001CR", "0.01USD", "1V"] {
        refused(
            &with(unit),
            "market.param-unit",
            &[("module", "agent"), ("key", "edge"), ("expected", "0.01CR")],
        );
    }
    // A unit of a domain the scenario declares is that domain's, not money.
    let mut beside = with("1V");
    let text = &mut beside.raw.as_mut().expect("raw").0;
    *text = text.replace(r#"["core", "market"]"#, r#"["core", "circuit", "market"]"#);
    accepted(&beside);
}
