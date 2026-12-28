//! Samples the display dropped (RFC 017 rule 3; RFC 005 `telemetry.dropped`). The display is a
//! live view: where the worker makes samples faster than the page reads them, the ring drops
//! some, and the Host says how many. A span whose samples were dropped is not a span without a
//! trade, so from the first drop the chart says that its bars are **incomplete** and its table
//! states no "no trade" there; and the samples are in the trace, which the view model already
//! reads window by window for the timeline. Each window it reads after the first drop also fills
//! the series ([`Series::fill`](crate::series::Series::fill)); the records it had read before the
//! drop was told are read once more when the run stops, so that a stopped run's chart holds what
//! a run without drops would have held, and the note goes. The fill is in the shared series layer:
//! the circuit's plots are filled the same way.
//!
//! **A move back is a stop too.** The series let go of what they could not keep, and the way back
//! writes the display only from the checkpoint it was replayed from, so what lies before is read
//! again from the trace, up to the instant reached. Until it is read, a span there is one the
//! chart does not hold, and no drop is claimed. That reading goes **backward from the instant**
//! and ends when every series has all it can hold, so that the latest bars are there first and a
//! long run's beginning is not read for a ring that cannot keep it.
use florn_control::RunState;
use florn_control::message::{Query, TraceEntry};

use crate::ViewModel;

/// What the model knows of the samples the display dropped in this run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gap {
    /// The tick of the run when the first drop was told, until the series are filled again: no
    /// sample before it was dropped, and any after it may have been.
    from: Option<u64>,
    /// The fill is a move back's and nothing was dropped, so nothing is said of drops.
    rewound: bool,
    /// The fill is a move back's, over the whole trace as far as the series can hold it: when it
    /// is done they lack only what they cannot keep.
    whole: bool,
    /// The records of the trace the timeline had read when the drop was told, from the first at
    /// or after `from`: the next to read again, and the end. None when there is nothing to read
    /// again.
    refill: Option<(u64, u64)>,
    /// The fill reads its windows from the end of `refill` backward, after a move back.
    backward: bool,
    /// While the fill is a move back's: the tick from which the display had dropped samples, if
    /// it had.
    dropped: Option<u64>,
    /// The first record of the window on its way, when it is the fill's.
    inflight: Option<u64>,
    /// Answers of fill windows on their way from before a move or a new run: dropped on arrival.
    stale: u8,
    /// The records the trace held when the series were last filled from the whole of it. A drop
    /// told while it holds no more has lost nothing the series lack: the worker writes the
    /// display at every turn, a query's too, and where the page reads none of it (a hidden tab)
    /// each write is dropped and told, so reading the trace again for it would never end.
    filled_to: Option<u64>,
    /// The instants of the two progresses before the present one. A batch's drops are told after
    /// the progress of the batch (the worker writes the display after the replies), and the
    /// page's queue tells them later still: the samples dropped are of the span before the last
    /// progress or the one before it, so the first drop is marked at the older of the two.
    seen: [u64; 2],
}

impl ViewModel {
    /// The ticks the series may lack samples of: from the first drop to the end of the run, until
    /// the run stops and its trace has filled them (`None` is "still"). None when nothing was
    /// dropped or all is filled.
    pub fn incomplete_from(&self) -> Option<u64> {
        self.gap.from.filter(|_| !self.gap.rewound)
    }

    /// Whether the series are still being filled from the trace: after a drop or a move back,
    /// until the last window has been read.
    pub fn filling(&self) -> bool {
        self.gap.from.is_some()
    }

    /// The display dropped records (`telemetry.dropped`): the first of the run marks where the
    /// series may be incomplete from, and what the timeline has read since is read again once the
    /// run stops.
    pub(crate) fn note_drop(&mut self) {
        if self.gap.from.is_some() {
            // What a move back was filling has lost samples since: that is said.
            self.gap.rewound = false;
            return;
        }
        if self.gap.filled_to == Some(self.records_available) {
            return;
        }
        let from = self.gap.seen[0];
        let seen = self.trace_seen;
        let start = self
            .timeline
            .entries
            .iter()
            .filter(|e| e.at.tick >= from)
            .filter_map(|e| e.record)
            .min()
            .unwrap_or(seen);
        self.gap.from = Some(from);
        self.gap.backward = false;
        self.gap.refill = (start < seen).then_some((start, seen));
        self.step_fill();
    }

    /// A window of the trace has arrived. When it is the fill's, it fills the series and is
    /// taken here (true); when it is one the timeline asked for, it fills the series too, once a
    /// drop is known, and goes on to the timeline (false).
    pub(crate) fn fill_from_window(&mut self, entries: &[TraceEntry]) -> bool {
        if self.gap.stale > 0 {
            self.gap.stale -= 1;
            return true;
        }
        if self.gap.from.is_some() {
            self.series.fill(entries);
        }
        let Some(start) = self.gap.inflight.take() else {
            return false;
        };
        self.window_pending = false;
        let next = start + entries.len() as u64;
        self.gap.refill = self.gap.refill.and_then(|(first, end)| {
            let oldest = tick_of(entries.first()?);
            if !self.gap.backward {
                return (next < end).then_some((next, end));
            }
            // Backward: on to the window before this one, unless this was the first of the
            // trace or the series have all they can hold.
            (start > first && !self.series.filled_back_to(oldest, self.gap.dropped))
                .then_some((first, start))
        });
        self.step_fill();
        true
    }

    /// Go on with the fill: read again what the timeline had read, when the run is not running
    /// and no window is on its way; and when that is read and the timeline has the whole trace,
    /// the series are as full as the trace makes them and the note goes.
    pub(crate) fn step_fill(&mut self) {
        if self.gap.from.is_none() || self.window_pending || self.run.state == RunState::Running {
            return;
        }
        if let Some((first, end)) = self.gap.refill {
            let count = (end - first).min(u64::from(Query::MAX_WINDOW));
            let next = if self.gap.backward {
                end - count
            } else {
                first
            };
            self.window_pending = true;
            self.gap.inflight = Some(next);
            self.query(Query::TraceWindow {
                from: next,
                count: count as u32,
            });
            return;
        }
        if self.trace_seen >= self.records_available {
            // The whole trace has been read into the series: they lack only what their rings
            // cannot keep, and what was before the trace (a run from a checkpoint).
            if self.gap.whole {
                for s in self.series.list_mut() {
                    s.refilled(self.unread_before);
                }
            }
            self.gap.filled_to = Some(self.records_available);
            self.gap.from = None;
            self.gap.rewound = false;
            self.gap.whole = false;
        }
    }

    /// A progress is about to replace the run's instant `prev`.
    pub(crate) fn advance_gap(&mut self, prev: u64) {
        self.gap.seen = [self.gap.seen[1], prev];
    }

    /// A new run, or a move back: what was to be filled is not the run's any more. A window of
    /// the fill that is on its way is dropped when it arrives. After a move back to `now`, a drop
    /// before it still has its samples to fill.
    pub(crate) fn reset_gap(&mut self, keep_before: Option<u64>) {
        // A window that is still awaited, the fill's or the timeline's, was asked for after the
        // command that brought us here: the Host answers in order, so its answer is yet to come.
        let awaited = self.window_pending || self.gap.inflight.is_some();
        self.window_pending = false;
        let stale = self.gap.stale.saturating_add(u8::from(awaited));
        let from = self
            .gap
            .from
            .filter(|f| keep_before.is_some_and(|k| *f < k));
        let rewound = self.gap.rewound && from.is_some();
        // What the display dropped before the instant reached, a move back's own fill apart.
        let dropped = if self.gap.backward {
            self.gap.dropped
        } else {
            self.gap.from
        }
        .filter(|f| keep_before.is_some_and(|k| *f < k));
        self.gap = Gap {
            from,
            rewound,
            whole: false,
            refill: None,
            backward: false,
            dropped: None,
            inflight: None,
            stale,
            filled_to: None,
            seen: [keep_before.unwrap_or(0); 2],
        };
        if let Some(f) = from {
            let seen = self.trace_seen;
            let start = self
                .timeline
                .entries
                .iter()
                .filter(|e| e.at.tick >= f)
                .filter_map(|e| e.record)
                .min()
                .unwrap_or(seen);
            self.gap.refill = (start < seen).then_some((start, seen));
        }
        // A move back fills the series from the first record the Host has, where they had let
        // samples go.
        if std::mem::take(&mut self.rewound_lost)
            && keep_before.is_some()
            && self.trace_start < self.trace_seen
        {
            self.gap.rewound = self.gap.from.is_none() || self.gap.rewound;
            self.gap.whole = true;
            self.gap.from = Some(0);
            self.gap.backward = true;
            self.gap.dropped = dropped;
            self.gap.refill = Some((self.trace_start, self.trace_seen));
            let now = keep_before.unwrap_or(0);
            for s in self.series.list_mut() {
                s.unread_before(now);
            }
        }
    }
}

/// The tick a record of the trace is at.
fn tick_of(e: &TraceEntry) -> u64 {
    match e {
        TraceEntry::Handled { at, .. }
        | TraceEntry::Fault { at, .. }
        | TraceEntry::Intervention { at, .. } => at.tick,
    }
}

#[cfg(test)]
mod tests;
