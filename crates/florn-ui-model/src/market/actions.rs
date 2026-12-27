//! What a person can do to a market run (RFC 015 rule 16; RFC 017 rule 14): halt trading, resume
//! it, and move the model price. Each is an intervention of the domain's own kind, addressed to
//! the market's world and applied by the Host at the next instant boundary; **it is recorded as a
//! run input, kept as a scheduled change like every intervention** (finding C-1), and the keep
//! dialog's warning for an intervention applied at once is the view model's own.
//!
//! The market refuses what it should (a price outside the instrument's bounds, a move with no flow
//! to move) and the Host's refusal reaches the person as a notice at the field; this module checks
//! only what the shell must know to offer the control.
use crate::market::{FLOW, instrument};
use crate::timeline::Kind;
use crate::{FieldValue, InterventionView, ViewModel};

/// The intervention kinds the market declares (RFC 015 rule 16).
pub const TRADING: &str = "trading";
pub const MODEL_PRICE: &str = "model-price";

impl ViewModel {
    /// What the timeline's row `entry` of the trace did: the trace names an intervention's
    /// instant and not its content, which this view heard when the Host applied it. Those applied
    /// at one instant are in the order of their requests in both. None for a row of another kind,
    /// and for one this view did not hear applied.
    pub fn intervention_at(&self, entry: usize) -> Option<&InterventionView> {
        let e = self.timeline.entries.get(entry)?;
        if e.kind != Kind::Intervention {
            return None;
        }
        let before = self.timeline.entries[..entry]
            .iter()
            .filter(|x| x.kind == Kind::Intervention && x.at == e.at)
            .count();
        self.interventions
            .iter()
            .filter(|i| i.applied_at == Some(e.at))
            .nth(before)
    }

    /// The identity of the market's world, where the scenario declares the domain.
    pub fn market_world(&self) -> Option<u32> {
        self.world_of("market")
    }

    /// The money of the instrument, once the venue's inspection has said it.
    pub fn market_instrument(&self) -> Option<crate::market::Instrument> {
        self.venue()
            .and_then(|v| self.inspections.get(&v))
            .and_then(instrument)
    }

    /// The scenario has a flow, the model whose price a person can move.
    pub fn has_model_flow(&self) -> bool {
        self.scenario
            .as_ref()
            .is_some_and(|s| s.actors.iter().any(|a| a.builtin.as_deref() == Some(FLOW)))
    }

    /// Halt trading (`true`) or resume it (`false`) at the next instant boundary. `false` when the
    /// scenario has no market.
    pub fn set_trading(&mut self, halted: bool) -> bool {
        let Some(world) = self.market_world() else {
            return false;
        };
        let state = if halted { "halted" } else { "open" };
        self.intervene(
            world,
            TRADING,
            vec![("state".into(), FieldValue::Text(state.into()))],
            None,
        );
        true
    }

    /// Move the model price to what the person wrote, `100.50`, in the instrument's currency (the
    /// Host reads a price as a quantity with its unit: `100.50CR`). `false` when nothing is
    /// written, the scenario has no market or no flow, or the currency is not yet known.
    pub fn set_model_price(&mut self, written: &str) -> bool {
        let (Some(world), true) = (self.market_world(), self.has_model_flow()) else {
            return false;
        };
        let written = written.trim();
        let Some(currency) = self.market_instrument().map(|i| i.currency) else {
            return false;
        };
        if written.is_empty() {
            return false;
        }
        let price = if written.ends_with(&currency) {
            written.to_string()
        } else {
            format!("{written}{currency}")
        };
        self.intervene(
            world,
            MODEL_PRICE,
            vec![("price".into(), FieldValue::Text(price))],
            None,
        );
        true
    }

    /// The inspector shows the venue, a flow or the market's world, which say that the model is a
    /// seeded model and not a real market (RFC 017 rule 9: the flow's and the venue's inspectors
    /// are one place).
    pub fn states_the_model(&self) -> bool {
        let Some(s) = &self.scenario else {
            return false;
        };
        match self.selection {
            crate::Selection::World => self.market_world().is_some(),
            crate::Selection::Actor(id) => s.actors.iter().any(|a| {
                a.id == id && matches!(a.builtin.as_deref(), Some(crate::market::VENUE | FLOW))
            }),
            _ => false,
        }
    }

    /// What the market's inspector asks the Host to inspect: the venue always (the chart, the
    /// ladder and the table read it), and the flow or the session that is selected, so that its
    /// own inspector has something to show.
    pub(crate) fn market_inspected(&self, venue: u32) -> Vec<u32> {
        let mut ids = vec![venue];
        let Some(s) = &self.scenario else {
            return ids;
        };
        match self.selection {
            // The market's world (its trading state and the model price).
            crate::Selection::World => ids.extend(self.market_world()),
            crate::Selection::Actor(id)
                if id != venue
                    && s.actors
                        .iter()
                        .any(|a| a.id == id && a.builtin.as_deref() == Some(FLOW)) =>
            {
                ids.push(id);
            }
            crate::Selection::Connection(id)
                if s.connections.iter().any(|c| {
                    c.id == id && c.ty.as_deref().is_some_and(|t| t.starts_with("market/"))
                }) =>
            {
                ids.push(id);
            }
            _ => {}
        }
        ids
    }
}
