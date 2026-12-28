//! What the venue, a session and the market's world say of themselves (RFC 016 rules 11 and 14):
//! exact amounts and tables (RFC 015 finding C-2 (d), (e)), read from the state after the last
//! handled event, changing nothing.

use florn_control::message::{
    Amount, InspectCell, InspectField, InspectTable, InspectValue, Scale,
};
use florn_kernel::Identity;

use crate::live::{Flow, Link, Live};
use crate::venue::Depth;
use crate::wire::Side;

/// The best levels of a side the venue's table shows.
const BEST: usize = 5;

const WHOLE: Scale = Scale {
    digits: 1,
    places: 0,
};

fn count(value: u64) -> Amount {
    Amount {
        // A count of the market is far below 63 bits.
        value: i64::try_from(value).unwrap_or(i64::MAX),
        scale: WHOLE,
        unit: String::new(),
    }
}

fn signed(value: i64) -> Amount {
    Amount {
        value,
        scale: WHOLE,
        unit: String::new(),
    }
}

/// A time in ticks, exact.
fn ticks(value: u64) -> Amount {
    Amount {
        unit: "ticks".into(),
        ..count(value)
    }
}

/// Price steps (times lots, for money) in the instrument's currency.
fn money(live: &Live, steps: i64) -> Amount {
    Amount {
        value: steps,
        scale: live.instrument.price_step.scale(),
        unit: live.instrument.currency.clone(),
    }
}

fn field(name: &str, value: InspectValue) -> InspectField {
    InspectField {
        name: name.to_string(),
        value,
    }
}

fn text(name: &str, value: impl Into<String>) -> InspectField {
    field(name, InspectValue::Text(value.into()))
}

fn amount(name: &str, value: Amount) -> InspectField {
    field(name, InspectValue::Amount(value))
}

fn table(name: &str, columns: &[&str], rows: Vec<Vec<InspectCell>>) -> InspectField {
    field(
        name,
        InspectValue::Table(InspectTable {
            columns: columns.iter().map(|c| c.to_string()).collect(),
            rows,
        }),
    )
}

fn trading(live: &Live) -> InspectField {
    text(
        "trading",
        if live.venue.halted() {
            "halted"
        } else {
            "open"
        },
    )
}

/// The fields of a session's row, after its owner: what RFC 016 rule 14 lists.
const ROW: [&str; 8] = [
    "state",
    "faulted-at",
    "position",
    "cash",
    "profit-and-loss",
    "resting",
    "in-flight",
    "not-sent",
];

/// One session's row, in [`ROW`]'s order. Profit and loss is `cash + position × mark`, the mark
/// the last trade's price; before the first trade there is none, never a zero (rule 11).
fn row(live: &Live, session: u32, link: &Link) -> Vec<InspectCell> {
    let (position, cash, resting) = live.venue.account(session).map_or((0, 0, 0), |a| {
        (a.position, a.cash, a.resting_orders() as u64)
    });
    let (state, since) = match link.faulted {
        Some((tick, _)) => ("faulted", InspectCell::Amount(ticks(tick))),
        None => ("", InspectCell::Text(String::new())),
    };
    let profit = live.venue.last().and_then(|mark| {
        let value = i128::from(cash) + i128::from(position) * i128::from(mark.price);
        // Rule 11's bounds keep it within 64 bits.
        i64::try_from(value).ok()
    });
    vec![
        InspectCell::Text(state.into()),
        since,
        InspectCell::Amount(signed(position)),
        InspectCell::Amount(money(live, cash)),
        match profit {
            Some(p) => InspectCell::Amount(money(live, p)),
            None => InspectCell::Text("no price yet".into()),
        },
        InspectCell::Amount(count(resting)),
        InspectCell::Amount(count(link.traffic.in_flight().into())),
        InspectCell::Amount(count(link.traffic.not_sent())),
    ]
}

fn levels(live: &Live, depth: &[Depth]) -> Vec<Vec<InspectCell>> {
    depth
        .iter()
        .map(|level| {
            vec![
                InspectCell::Amount(money(live, level.price)),
                InspectCell::Amount(count(level.quantity)),
                InspectCell::Amount(count(level.orders)),
            ]
        })
        .collect()
}

fn venue(live: &Live) -> Vec<InspectField> {
    let mut out = vec![
        text("kind", "venue"),
        text("instrument", live.instrument.name.clone()),
        trading(live),
    ];
    if let Some(last) = live.venue.last() {
        out.push(amount("last-price", money(live, last.price)));
        out.push(amount("last-quantity", count(last.quantity)));
    }
    let bar = live.bars.current.map(|b| {
        let price = |p| InspectCell::Amount(money(live, p));
        vec![
            InspectCell::Amount(ticks(live.bars.start)),
            price(b.open),
            price(b.high),
            price(b.low),
            price(b.close),
            InspectCell::Amount(count(b.volume)),
            InspectCell::Amount(count(b.trades)),
        ]
    });
    out.push(table(
        "bar",
        &["start", "open", "high", "low", "close", "volume", "trades"],
        bar.into_iter().collect(),
    ));
    let (bids, asks) = (live.venue.depth(Side::Buy), live.venue.depth(Side::Sell));
    let level = ["price", "quantity", "orders"];
    for (name, depth) in [("bids", &bids), ("asks", &asks)] {
        let best = &depth[..depth.len().min(BEST)];
        out.push(table(name, &level, levels(live, best)));
    }
    // Every level of both sides: at most the sum of `max-resting` rows.
    let every = [("bid", &bids), ("ask", &asks)]
        .into_iter()
        .flat_map(|(side, depth)| {
            levels(live, depth).into_iter().map(move |mut row| {
                row.insert(0, InspectCell::Text(side.into()));
                row
            })
        })
        .collect();
    out.push(table(
        "depth",
        &["side", "price", "quantity", "orders"],
        every,
    ));
    let sessions = live
        .links
        .iter()
        .map(|(session, link)| {
            let mut cells = vec![InspectCell::Text(link.owner_name.clone())];
            cells.extend(row(live, *session, link));
            cells
        })
        .collect();
    let columns: Vec<&str> = std::iter::once("owner").chain(ROW).collect();
    out.push(table("sessions", &columns, sessions));
    out
}

fn session(live: &Live, id: u32, link: &Link) -> Vec<InspectField> {
    let limits = link.limits;
    let mut out = vec![
        text("kind", "session"),
        text("owner", link.owner_name.clone()),
        amount("latency", ticks(limits.latency)),
    ];
    // A flow receives no market data.
    if !link.flow {
        let delay = limits.latency.saturating_add(1);
        out.push(amount("market-data-delay", ticks(delay)));
    }
    for (name, value) in [
        ("max-order", limits.max_order),
        ("max-position", limits.max_position),
        ("max-resting", limits.max_resting),
        ("max-in-flight", limits.max_in_flight),
    ] {
        out.push(amount(name, count(value.into())));
    }
    out.extend(
        ROW.into_iter()
            .zip(row(live, id, link))
            .map(|(name, cell)| {
                let value = match cell {
                    InspectCell::Text(t) => InspectValue::Text(t),
                    InspectCell::Amount(a) => InspectValue::Amount(a),
                    InspectCell::Real { value, unit } => InspectValue::Real { value, unit },
                };
                field(name, value)
            }),
    );
    out
}

fn world(live: &Live) -> Vec<InspectField> {
    let mut out = vec![text("kind", "market"), trading(live)];
    if let Some(price) = live.model_price {
        out.push(amount("model-price", money(live, price)));
    }
    out
}

/// A flow (rule 14): its parameters, its orders, the orders it did not send with the reason of
/// the last, and the model price it reads. That the model is not a real market is said by the
/// catalogue's words for these fields (RFC 017 rule 9).
fn flow(live: &Live, flow: &Flow) -> Vec<InspectField> {
    let p = flow.params;
    let mut out = vec![
        text("kind", "flow"),
        amount("mean-gap", ticks(p.mean_gap)),
        // The offset and the step are prices: price steps, said as amounts (RFC 017 rule 4).
        amount("max-offset", money(live, p.max_offset.into())),
        amount("max-size", count(p.max_size.into())),
        amount(
            "market-orders-per-thousand",
            count(p.market_orders_per_thousand.into()),
        ),
        amount("max-walk", money(live, p.max_walk.into())),
    ];
    if let Some(price) = live.model_price {
        out.push(amount("model-price", money(live, price)));
    }
    out.push(amount("not-sent", count(flow.not_sent)));
    out.push(text("last-reason", flow.reason.map_or("", |r| r.name())));
    let arrived = live
        .venue
        .account(flow.session)
        .map_or(0, |a| a.last_client_id());
    let rows = flow
        .held
        .iter()
        .map(|h| {
            let state = if h.cancelling {
                "cancel-sent"
            } else if h.client_id > arrived {
                "in-flight"
            } else {
                "resting"
            };
            vec![
                InspectCell::Amount(count(h.client_id)),
                InspectCell::Text(if h.side == Side::Buy { "buy" } else { "sell" }.into()),
                h.price.map_or_else(
                    || InspectCell::Text("market".into()),
                    |price| InspectCell::Amount(money(live, price)),
                ),
                InspectCell::Amount(count(h.quantity)),
                InspectCell::Text(state.into()),
            ]
        })
        .collect();
    out.push(table(
        "orders",
        &["client-id", "side", "price", "quantity", "state"],
        rows,
    ));
    out
}

pub(crate) fn inspect(live: &Live, target: Identity) -> Option<Vec<InspectField>> {
    if let Some(f) = live.flows.get(&target) {
        return Some(flow(live, f));
    }
    if target == live.venue_actor {
        return Some(venue(live));
    }
    if target == live.world() {
        return Some(world(live));
    }
    let link = live.links.get(&target)?;
    Some(session(live, target, link))
}
