//! What a market run shows, gathered from the view model (RFC 017 rules 1, 2 and 6): the bars of
//! the chart, the ladder, the profit and loss table and the instrument that writes their money. All
//! of it is read from state the view model already holds, the display's series and the venue's
//! inspection, once per drawn frame while the run advances and once when it pauses or the person
//! moves in time; an inspection changes nothing (RFC 001 rule 39).
use crate::ViewModel;
use crate::market::bars::{self, Bar};
use crate::market::chart::Clock;
use crate::market::ladder::Ladder;
use crate::market::profit::Table;
use crate::market::{Instrument, VENUE, instrument};
use florn_control::message::RunState;

/// The span of a bar when the scenario's `[market]` table does not write one (RFC 016 rule 12).
const DEFAULT_SPAN: &str = "1s";

/// The market of a run, as the views read it.
#[derive(Clone, Debug, PartialEq)]
pub struct MarketView {
    /// The venue's identity.
    pub venue: u32,
    /// The money of the instrument: known once the venue has said a price.
    pub instrument: Option<Instrument>,
    /// A bar's span in ticks.
    pub span: u64,
    /// The bars, oldest first; the last may be in progress.
    pub bars: Vec<Bar>,
    pub ladder: Ladder,
    pub profit: Table,
    /// The last trade's price in whole steps, once there is one: the chart's labelled line.
    pub last_price: Option<i64>,
    /// The tick the display's drops begin at, until the run's trace has filled the bars (RFC 017
    /// rule 3): a span after it with no bar is not known to be a span with no trade.
    pub incomplete_from: Option<u64>,
    /// The tick of the newest sample the bar series have let go (the ring holds
    /// [`RING`](crate::series::RING) of them), when they have: a bar is reported at its end, so a
    /// span that ends at or before it and has no bar is not known to be a span with no trade
    /// (RFC 017 rule 3). `None` when the series hold every sample the run produced since its
    /// start, or since the checkpoint a move back was replayed from rewrote what they had let go.
    pub held_from: Option<u64>,
    /// Ticks whose samples were lost and cannot be read again (a branch's parent): a span that
    /// ends there and has no bar is not held.
    pub unheld: Vec<(u64, u64)>,
    /// The run's instant, none before a run, and the scenario's end: what the span rules need.
    pub clock: Clock,
}

/// The bar span the `[market]` table writes (`bar-span = "1000000000ns"`), in ticks.
fn span_of(table: &str, tick: &str) -> Option<u64> {
    let text = table
        .lines()
        .find_map(|l| l.trim().strip_prefix("bar-span"))?
        .trim_start()
        .strip_prefix('=')?
        .trim()
        .trim_matches('"');
    florn_control::target_ticks(text, tick)
        .ok()
        .filter(|&n| n > 0)
}

impl ViewModel {
    /// The venue's identity, when the scenario has one.
    pub fn venue(&self) -> Option<u32> {
        self.scenario
            .as_ref()?
            .actors
            .iter()
            .find(|a| a.builtin.as_deref() == Some(VENUE))
            .map(|a| a.id)
    }

    /// A bar's span in ticks, for a scenario with a venue.
    pub fn bar_span(&self) -> Option<u64> {
        let scenario = self.scenario.as_ref()?;
        self.venue()?;
        Some(
            scenario
                .tables
                .iter()
                .find(|(name, _)| name == "market")
                .and_then(|(_, body)| span_of(body, &scenario.tick))
                .or_else(|| florn_control::target_ticks(DEFAULT_SPAN, &scenario.tick).ok())
                .unwrap_or(1)
                .max(1),
        )
    }

    /// What the market views show now, or none for a scenario without a venue.
    pub fn market(&self) -> Option<MarketView> {
        let scenario = self.scenario.as_ref()?;
        let venue = self.venue()?;
        let inspection = self.inspections.get(&venue);
        let span = self.bar_span()?;
        let last_price = inspection.and_then(|i| match crate::market::field(i, "last-price") {
            Some(florn_control::message::InspectValue::Amount(a)) => Some(a.value),
            _ => None,
        });
        Some(MarketView {
            venue,
            instrument: inspection.and_then(instrument),
            span,
            bars: bars::all(&self.series, venue, span, inspection),
            ladder: inspection.map(Ladder::of).unwrap_or_default(),
            profit: inspection
                .map(|i| Table::of(i, scenario))
                .unwrap_or_default(),
            last_price,
            incomplete_from: self.incomplete_from(),
            unheld: self.unheld().to_vec(),
            held_from: bars::SERIES
                .iter()
                .filter_map(|i| self.series.get(venue, *i).and_then(|s| s.lost_to()))
                .max(),
            clock: Clock {
                instant: match self.run.state {
                    RunState::NoScenario | RunState::Invalid | RunState::Ready => None,
                    RunState::Running | RunState::Paused | RunState::Ended => {
                        self.run.now.map(|a| a.tick)
                    }
                },
                end: scenario.end,
            },
        })
    }
}

#[cfg(test)]
mod tests;
