//! The profit and loss table (RFC 017 rules 2, 4 to 6): one row for each session of the venue's
//! inspection, in the order the venue lists them and never ranked (a ranking turns a lesson into a
//! contest and moves rows under the reader), the agents first and, below them, the model's flow.
//! A row holds the position in lots and the profit and loss, which is **"no price yet" before the
//! first trade** (RFC 016 rule 11) and never zero, and for an agent that has faulted its time: the
//! word "faulted" is the shell's. Its position and cash stay as at the fault (it trades no more),
//! and its profit and loss goes on following the mark, as the venue values the position it holds.
//! Cash is in the inspector, not here: a beginner would read it as a loss after an ordinary buy.
use florn_control::message::ScenarioSummary;
use florn_control::message::{Amount, InspectCell, InspectValue, Inspection};

use crate::market::{FLOW, cell_count, cell_text, field};

/// The profit and loss of a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Profit {
    /// Nothing has traded, so there is no mark to value a position by.
    NoPriceYet,
    /// The amount in the instrument's money, signed.
    Amount(Amount),
}

/// One session's row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The owner's name: an agent's or a flow's.
    pub owner: String,
    /// The tick the session faulted at; none for a session that has not.
    pub faulted: Option<u64>,
    /// The position in lots, signed: above zero is long, below short.
    pub position: i64,
    pub profit: Profit,
}

/// The table: the agents' rows and the flows' (the model's), each in the venue's order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    pub agents: Vec<Row>,
    /// The rows below the agents, headed "the model's flow" and marked as the model's.
    pub flows: Vec<Row>,
}

fn row_of(cells: &[InspectCell]) -> Option<Row> {
    // owner, state, faulted-at, position, cash, profit-and-loss, resting, in-flight, not-sent
    let owner = cell_text(cells.first()?).to_string();
    let faulted = match cells.get(1).map(cell_text) {
        Some("faulted") => cells
            .get(2)
            .and_then(cell_count)
            .and_then(|t| u64::try_from(t).ok()),
        _ => None,
    };
    let position = cell_count(cells.get(3)?)?;
    let profit = match cells.get(5)? {
        InspectCell::Amount(a) => Profit::Amount(a.clone()),
        _ => Profit::NoPriceYet,
    };
    Some(Row {
        owner,
        faulted,
        position,
        profit,
    })
}

impl Table {
    /// The table of the venue's inspection (its `sessions` table); `scenario` says which owners
    /// are flows, the model's own, by the built-in kind of the actor of that name.
    pub fn of(venue: &Inspection, scenario: &ScenarioSummary) -> Self {
        let Some(InspectValue::Table(t)) = field(venue, "sessions") else {
            return Self::default();
        };
        let is_flow = |owner: &str| {
            scenario
                .actors
                .iter()
                .any(|a| a.name == owner && a.builtin.as_deref() == Some(FLOW))
        };
        let mut out = Self::default();
        for row in t.rows.iter().filter_map(|c| row_of(c)) {
            if is_flow(&row.owner) {
                out.flows.push(row);
            } else {
                out.agents.push(row);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests;
