//! The timeline of a market run (RFC 017 rule 6): **by default it shows what happened to the
//! market**, the changes, interventions, warnings, faults and rejections; the orders and the
//! venue's reports, one record each, are a filter away. A learner sees what happened to the market
//! first, and every message when they ask (journey J8 asserts the default).
//!
//! The default is a filter of the timeline's kinds ([`Kind`]): an activation is a handled event, an
//! order or a venue's answer, so it is not among them; a report is the venue's `trade` or `bar`.
//! A rejection is the venue's answer to an order, and the timeline's rows do not carry what an
//! answer says (the trace holds a message's digest, not its content); the domain therefore writes
//! each as a notice, `market.order-rejected`, to the run's log (PR-71a), which is a notice row and
//! so in the default. Only a cancel refused `order-unknown` is left out, by its code.
use crate::timeline::{Filter, Hide, Kind};

/// The kinds a market run's timeline shows by default.
pub const DEFAULT_KINDS: [Kind; 4] = [Kind::Change, Kind::Intervention, Kind::Fault, Kind::Notice];

/// The kinds that are a filter away: every record of an order or an answer, and the venue's reports.
pub const ON_REQUEST: [Kind; 3] = [Kind::Activation, Kind::Event, Kind::Report];

/// The notice of a refusal (RFC 016 rule 4, RFC 007 table 4.8): one for each `rejected`.
pub const REJECTED: &str = "market.order-rejected";

/// What the default leaves out by code: a **cancel refused `order-unknown`**, which RFC 015 rule 14
/// calls unavoidable latency (the order filled or was cancelled while the cancel was on its way)
/// and not something that happened to the market. It is a filter away with the orders: the
/// person's first change to the filter lifts this with the rest of the default
/// ([`Timeline::toggle_kind`](crate::timeline::Timeline::toggle_kind)).
pub fn hidden() -> Vec<Hide> {
    vec![Hide {
        code: REJECTED.to_string(),
        pairs: vec![
            "request=cancel".to_string(),
            "reason=order-unknown".to_string(),
        ],
    }]
}

/// The timeline's filter for a market run: its default.
pub fn default_filter() -> Filter {
    Filter {
        kinds: DEFAULT_KINDS.to_vec(),
        hide: hidden(),
        ..Filter::default()
    }
}

#[cfg(test)]
mod tests;
