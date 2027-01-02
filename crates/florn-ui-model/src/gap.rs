//! Samples the display lost (RFC 017 rule 3; RFC 005 rule 14). The display is a live view: where
//! the worker makes samples faster than the page reads them, or the page does not draw, batches
//! are lost, and the model knows which by their numbers ([`stream`](crate::stream)). A span
//! whose samples were lost is not a span without a trade, so from the first loss the chart says
//! that its bars are **incomplete** and its table states no "no trade" there; and the samples are
//! in the trace, which the view model already reads window by window for the timeline. Each
//! window it reads after the first loss also fills the series
//! ([`Series::fill`](crate::series::Series::fill)); the records it had read before are read once
//! more when the run stops, so that a stopped run's chart holds what a run without losses would
//! have held, and the note goes. The fill is in the shared series layer: the circuit's plots are
//! filled the same way.
//!
//! **A fill ends only when it has read what was lost.** The Host answers a window with exactly
//! the records asked for or says why not (RFC 009 rule 9). "Not now" (mid-instant) leaves what
//! is to be read as it was, and it is asked again at the next stop; "out of range" (before a
//! branch's point or a resumed checkpoint) is a range this run can never read, which is **not
//! held**; and an empty answer is the trace's end, never a finished fill. A refusal speaks for
//! the window refused and no more: the fill goes on with the next one, and what is not held
//! reaches from the last record read before the refused window to the first read after it.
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

/// What the model knows of the samples the display lost in this run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gap {
    /// The instant of the last batch read before the first loss, until the series are filled
    /// again: no sample before it was lost, and any after it may have been.
    from: Option<u64>,
    /// The fill is a move back's and nothing was dropped, so nothing is said of drops.
    rewound: bool,
    /// The fill is a move back's, over the whole trace as far as the series can hold it: when it
    /// is done they lack only what they cannot keep.
    whole: bool,
    /// The records of the trace the timeline had read when the loss was seen, from the first at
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
    /// The tick of the last record the fill has read forward.
    read_to: Option<u64>,
    /// The tick of the oldest record the fill has read backward.
    read_from: Option<u64>,
    /// Records read forward were refused as out of range and the one after them has not been
    /// read: the tick from which samples may be lacking, and that record.
    hole: Option<(u64, u64)>,
    /// The last window answered was refused as not now.
    refused: bool,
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

    /// Whether the fill waits for a stop that will not come (RFC 017 rule 3): the run has ended
    /// inside an instant, where a window refused as not now is refused for good. Only a move back
    /// fills what was lost.
    pub fn fill_needs_move_back(&self) -> bool {
        self.run.state == RunState::Ended
            && self.gap.refused
            && !self.window_pending
            && self.incomplete_from().is_some()
    }

    /// Samples from the tick `from` on were lost: the first loss of the run marks where the
    /// series may be incomplete from, and what the timeline has read since is read again once the
    /// run stops.
    pub(crate) fn note_loss(&mut self, from: u64) {
        if self.gap.from.is_some() {
            // What a move back was filling has lost samples since: that is said.
            self.gap.rewound = false;
            return;
        }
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
        self.gap.refused = false;
        if self.gap.from.is_some() {
            self.series.fill(entries);
        }
        // The first record after refused ones closes what was not held for them.
        if let (Some((from, after)), Some(first)) = (self.gap.hole, entries.first())
            && self.gap.inflight.unwrap_or(self.trace_seen) == after
        {
            self.not_held(from, tick_of(first));
            self.gap.hole = None;
        }
        let Some(start) = self.gap.inflight.take() else {
            return false;
        };
        self.window_pending = false;
        // Nothing from `start` on: the trace ends before it, which is not a finished fill. What
        // is to be read stays, and is asked at the next stop.
        let (Some(oldest), Some(newest)) = (entries.first(), entries.last()) else {
            return true;
        };
        let (oldest, newest) = (tick_of(oldest), tick_of(newest));
        if self.gap.backward {
            self.gap.read_from = Some(oldest);
        } else {
            self.gap.read_to = Some(newest);
        }
        let next = start + entries.len() as u64;
        self.gap.refill = self.gap.refill.and_then(|(first, end)| {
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
        self.give_up_unreadable();
        if self.gap.from.is_none() || self.window_pending || self.run.state == RunState::Running {
            return;
        }
        // Nothing is asked for beyond the trace's end.
        let refill = self
            .gap
            .refill
            .map(|(first, end)| (first, end.min(self.records_available)))
            .filter(|(first, end)| first < end);
        if let Some((first, end)) = refill {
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
            // Nothing was read after what was refused: up to the instant reached.
            if let Some((from, _)) = self.gap.hole.take() {
                self.not_held(from, self.run.now.map_or(0, |a| a.tick));
            }
            // The whole trace has been read into the series: they lack only what their rings
            // cannot keep, and what was before the trace (a run from a checkpoint).
            if self.gap.whole {
                for s in self.series.list_mut() {
                    s.refilled(self.unread_before, self.unreadable_to);
                }
            }
            self.gap.from = None;
            self.gap.rewound = false;
            self.gap.whole = false;
        }
    }

    /// A window of the trace was refused (RFC 009 rule 9). Not now: what was to be read is as it
    /// was, and is asked at the next stop. Out of range: that window is never asked again, and
    /// the rest still is.
    pub(crate) fn window_refused(&mut self, out_of_range: bool) {
        if self.gap.stale > 0 {
            self.gap.stale -= 1;
            return;
        }
        if !std::mem::take(&mut self.window_pending) {
            return;
        }
        self.gap.refused = !out_of_range;
        match self.gap.inflight.take() {
            // The timeline's own. A window asked before the run's first record was known is
            // passed by `fetch_trace`; anything else is skipped, and the series lack it.
            None => {
                if !out_of_range {
                    return;
                }
                if self.trace_seen >= self.trace_start {
                    let read = self
                        .timeline
                        .entries
                        .iter()
                        .rev()
                        .find(|e| e.record.is_some())
                        .map_or(0, |e| e.at.tick);
                    self.trace_seen =
                        (self.trace_seen + self.window_asked).min(self.records_available);
                    self.refused_to(self.trace_seen, read);
                }
            }
            Some(start) => {
                if out_of_range && start >= self.trace_start {
                    self.pass_refused_fill(start);
                }
            }
        }
        // The run may have gone on while the window was on its way (as when it is answered).
        self.fetch_trace();
        if out_of_range {
            self.step_fill();
        }
    }

    /// The fill's window from the record `start` is out of range.
    fn pass_refused_fill(&mut self, start: u64) {
        let Some((_, end)) = self.gap.refill else {
            return;
        };
        if !self.gap.backward {
            let after = end.min(start + u64::from(Query::MAX_WINDOW));
            self.gap.refill = (after < end).then_some((after, end));
            let read = self.gap.read_to.unwrap_or(0);
            self.refused_to(after, read);
            return;
        }
        // Backward: every window before this one begins before the run's first record too. What
        // was read after it stands.
        let to = self
            .gap
            .read_from
            .unwrap_or_else(|| self.run.now.map_or(0, |a| a.tick));
        self.not_held(0, to);
        self.gap.refill = None;
        self.gap.whole = false;
    }

    /// The records before `after` were refused, the last read before them at the tick `read`:
    /// what is lost and lies there may be lacking until the record `after` says from where on it
    /// is not.
    fn refused_to(&mut self, after: u64, read: u64) {
        let Some(from) = self.gap.from else {
            return;
        };
        let from = self.gap.hole.map_or(from.max(read), |(f, _)| f);
        self.gap.hole = Some((from, after));
    }

    /// The run has none of its records before the `records`th, the last of those at the tick
    /// `last` (a branch's point, a resumed checkpoint): nothing there is asked for again.
    pub(crate) fn cut_before(&mut self, records: u64, last: u64) {
        self.trace_start = records;
        self.unreadable_to = Some(last);
    }

    /// What of the lost range lies before the run's first record can never be read again: it
    /// is not held, and the fill begins at that record.
    fn give_up_unreadable(&mut self) {
        let (Some(from), Some(last)) = (self.gap.from, self.unreadable_to) else {
            return;
        };
        let floor = self.trace_start;
        self.gap.refill = self.gap.refill.and_then(|(first, end)| {
            let first = first.max(floor);
            (first < end).then_some((first, end))
        });
        // A move back's fill has no lost range of its own, only what the display had dropped;
        // what the series let go of there, `refilled` knows.
        let from = if self.gap.whole {
            self.gap.dropped
        } else {
            Some(from.max(self.gap.read_to.unwrap_or(0)))
        };
        if let Some(from) = from.filter(|f| *f <= last) {
            self.not_held(from, last);
        }
    }

    /// The samples at the ticks `from..=to` may be lacking and cannot be read again.
    fn not_held(&mut self, mut from: u64, mut to: u64) {
        self.unheld.sort_unstable();
        self.unheld.retain(|&(a, b)| {
            let apart = b < from || a > to;
            if !apart {
                from = from.min(a);
                to = to.max(b);
            }
            apart
        });
        self.unheld.push((from, to));
    }

    /// The ticks whose samples were lost and cannot be read again (RFC 017 rule 3): a span that
    /// ends there and has no bar is not held, never "no trade".
    pub fn unheld(&self) -> &[(u64, u64)] {
        &self.unheld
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
            read_to: None,
            read_from: None,
            hole: None,
            refused: false,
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
