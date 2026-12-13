//! The timeline of a market run (RFC 017 rule 6): **by default it shows what happened to the
//! market**, the changes, interventions, warnings, faults and rejections; the orders and the
//! venue's reports, one record each, are a filter away. A learner sees what happened to the market
//! first, and every message when they ask (journey J8 asserts the default).
//!
//! The default is a filter of the timeline's kinds ([`Kind`]): an activation is a handled event, an
//! order or a venue's answer, so it is not among them; a report is the venue's `trade` or `bar`.
//! A rejection is the venue's answer to an order, and the timeline's rows do not carry what an
//! answer says (the trace holds a message's digest, not its content), so it is not a kind of its
//! own here: the question of how a rejection reaches the timeline is the architect's (the finding
//! that goes with this unit).
use crate::timeline::{Filter, Kind};

/// The kinds a market run's timeline shows by default.
pub const DEFAULT_KINDS: [Kind; 4] = [Kind::Change, Kind::Intervention, Kind::Fault, Kind::Notice];

/// The kinds that are a filter away: every record of an order or an answer, and the venue's reports.
pub const ON_REQUEST: [Kind; 3] = [Kind::Activation, Kind::Event, Kind::Report];

/// The timeline's filter for a market run: its default.
pub fn default_filter() -> Filter {
    Filter {
        kinds: DEFAULT_KINDS.to_vec(),
        ..Filter::default()
    }
}

#[cfg(test)]
mod tests;
