//! The market's two intervention kinds (RFC 015 rule 16), each addressed to its world: `trading`
//! (`state`) and `model-price` (`price`). One check serves a request and a scheduled change; one
//! application serves both too (RFC 016 rule 9).

use florn_control::{Code, Ends, Notification, Scope, Severity, Value};
use florn_host::domain::{Action, quantity_whole};
use florn_kernel::Identity;
use florn_model::manifest::{DomainMap, DomainValue};

use crate::live::Live;

pub(crate) const TRADING: &str = "trading";
pub(crate) const MODEL_PRICE: &str = "model-price";

/// What an intervention that passed its check does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    Trading { halted: bool },
    ModelPrice(i64),
}

/// A request the market does not take (RFC 004 rule 20), naming its field.
pub(crate) fn invalid(field: &str) -> Box<Notification> {
    Box::new(
        Notification::new(
            "control.invalid",
            Severity::Error,
            Scope::run(),
            Ends::Command,
        )
        .with("command", Value::Name("intervene".into()))
        .with("reason", Value::Enum("wrong-type".into()))
        .with("field", Value::Text(field.into())),
    )
}

/// The one value of a content that has only `key`.
fn only<'a>(content: &'a DomainMap, key: &str) -> Result<&'a DomainValue, Box<Notification>> {
    if let Some(other) = content.keys().find(|k| *k != key) {
        return Err(invalid(&format!("content.{other}")));
    }
    content
        .get(key)
        .ok_or_else(|| invalid(&format!("content.{key}")))
}

/// What `kind` with `content` addressed to `target` would do, or why it is refused.
pub(crate) fn read(
    live: &Live,
    target: Identity,
    kind: &str,
    content: &DomainMap,
) -> Result<Change, Box<Notification>> {
    if kind != TRADING && kind != MODEL_PRICE {
        return Err(invalid("kind"));
    }
    // A session's latency and limits are fixed for the run (decision D2): only the world is
    // addressed.
    if target != live.world() {
        return Err(invalid("target"));
    }
    if kind == TRADING {
        return match only(content, "state")? {
            DomainValue::Text(s) if s == "halted" => Ok(Change::Trading { halted: true }),
            DomainValue::Text(s) if s == "open" => Ok(Change::Trading { halted: false }),
            _ => Err(Box::new(Code::MarketKeyType.notification(
                Scope::field("content.state"),
                vec![
                    Value::Name("state".into()),
                    Value::Text("halted or open".into()),
                ],
            ))),
        };
    }
    // The model price is the flows': without one it changes nothing anyone reads.
    if !live.has_flow {
        return Err(invalid("kind"));
    }
    let instrument = &live.instrument;
    let DomainValue::Text(written) = only(content, "price")? else {
        return Err(invalid("content.price"));
    };
    let steps = quantity_whole("content.price", written, instrument.price_step.written())?;
    if !(instrument.min_price..=instrument.max_price).contains(&steps) {
        let quantity = |steps| {
            Value::Quantity(
                instrument.price_step.number(steps),
                instrument.currency.clone(),
            )
        };
        return Err(Box::new(Code::MarketPriceBounds.notification(
            Scope::field("content.price"),
            vec![
                Value::Text("content.price".into()),
                quantity(steps),
                quantity(instrument.min_price),
                quantity(instrument.max_price),
            ],
        )));
    }
    Ok(Change::ModelPrice(steps))
}

/// Set what the change says, at its instant.
pub(crate) fn apply(live: &mut Live, change: Change) -> Vec<Action> {
    match change {
        Change::Trading { halted } => live.set_halted(halted),
        Change::ModelPrice(price) => {
            // It takes effect at the flows' next orders, and is not public (rule 9).
            live.model_price = Some(price);
            Vec::new()
        }
    }
}
