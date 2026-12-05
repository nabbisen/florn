//! A message's fields as the inspector shows them (OBS-006): the names of RFC 015 rule 12, the
//! enumerations by name, prices as their counts of price steps.

use super::{FromVenue, Level, ToVenue, decode_from_venue, decode_to_venue};

type Fields = Vec<(String, String)>;

fn line(kind: &str, instrument: u32, rest: &[(&str, String)]) -> Fields {
    [
        ("kind", kind.to_string()),
        ("instrument", instrument.to_string()),
    ]
    .iter()
    .chain(rest)
    .map(|(name, value)| (name.to_string(), value.clone()))
    .collect()
}

fn text(v: impl ToString) -> String {
    v.to_string()
}

fn level(l: Option<Level>) -> String {
    l.map_or_else(
        || "none".into(),
        |l| format!("{} × {}", l.price, l.quantity),
    )
}

/// The fields of a message of a market session; `None` for bytes that are none of them.
pub fn fields(payload: &[u8]) -> Option<Fields> {
    if let Ok(m) = decode_to_venue(payload) {
        return Some(match m {
            ToVenue::Order {
                instrument,
                client_id,
                side,
                price,
                quantity,
            } => line(
                "order",
                instrument,
                &[
                    ("client-id", text(client_id)),
                    ("side", text(side.name())),
                    ("type", text(price.map_or("market", |_| "limit"))),
                    ("price", price.map_or_else(|| "none".into(), text)),
                    ("quantity", text(quantity)),
                ],
            ),
            ToVenue::Cancel {
                instrument,
                client_id,
            } => line("cancel", instrument, &[("client-id", text(client_id))]),
        });
    }
    Some(match decode_from_venue(payload)? {
        FromVenue::Instrument {
            instrument,
            min_price,
            max_price,
            max_order,
            max_position,
            max_resting,
            max_in_flight,
            status,
        } => line(
            "instrument",
            instrument,
            &[
                ("min-price", text(min_price)),
                ("max-price", text(max_price)),
                ("max-order", text(max_order)),
                ("max-position", text(max_position)),
                ("max-resting", text(max_resting)),
                ("max-in-flight", text(max_in_flight)),
                ("status", text(status.name())),
            ],
        ),
        FromVenue::Rejected {
            instrument,
            client_id,
            request,
            reason,
        } => line(
            "rejected",
            instrument,
            &[
                ("client-id", text(client_id)),
                ("request", text(request.name())),
                ("reason", text(reason.name())),
            ],
        ),
        FromVenue::Rested {
            instrument,
            client_id,
            quantity,
        } => line(
            "rested",
            instrument,
            &[("client-id", text(client_id)), ("quantity", text(quantity))],
        ),
        FromVenue::Filled {
            instrument,
            client_id,
            price,
            quantity,
            remaining,
            liquidity,
        } => line(
            "filled",
            instrument,
            &[
                ("client-id", text(client_id)),
                ("price", text(price)),
                ("quantity", text(quantity)),
                ("remaining", text(remaining)),
                ("liquidity", text(liquidity.name())),
            ],
        ),
        FromVenue::Cancelled {
            instrument,
            client_id,
            quantity,
            reason,
        } => line(
            "cancelled",
            instrument,
            &[
                ("client-id", text(client_id)),
                ("quantity", text(quantity)),
                ("reason", text(reason.name())),
            ],
        ),
        FromVenue::MarketData {
            instrument,
            bid,
            ask,
            last,
            halted,
        } => line(
            "market-data",
            instrument,
            &[
                ("bid", level(bid)),
                ("ask", level(ask)),
                ("last", level(last)),
                ("halted", text(halted)),
            ],
        ),
        FromVenue::Throttled {
            instrument,
            dropped,
            first,
            last,
            total,
        } => line(
            "throttled",
            instrument,
            &[
                ("dropped", text(dropped)),
                ("first", text(first)),
                ("last", text(last)),
                ("total", text(total)),
            ],
        ),
    })
}
