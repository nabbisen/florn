//! The display stream's continuity (RFC 005 rule 14, version 3; RFC 014 rule 3). Every batch
//! closes with its display run's number and its own number in that run, and the run state says
//! which display run is the present one and how many batches the Host has written in it. So the
//! model reads a batch only into the run it is of, and knows a loss by a number that is missing,
//! whatever lost it: a ring overwritten, a queue's oldest let go, a page that did not draw. No
//! notice says where a loss began, and none is waited for.
//!
//! The batches of a new display run can be read before the run state that names it has arrived
//! (the ring is read at the next frame, whatever messages are on their way), so a batch of a
//! display run not named is held, and read when it is.
use std::collections::VecDeque;

use florn_control::display::Record;
use florn_control::message::DisplayPosition;

use crate::ViewModel;

/// The most batches of other display runs held. One let go is a number missing, so it is known.
const HELD_BATCHES: usize = 128;

/// Where the model is in the display stream.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stream {
    /// The display run being read; none until the run state names it.
    run: Option<u16>,
    /// The number of the batch expected next.
    next: u32,
    /// The instant of the last batch received: nothing of the run before it is missing, or the
    /// loss has been noted.
    reached: u64,
    /// The batches the Host had written when it last said. What it had written is in the
    /// transport or lost by the time that answer is here, so the next read settles which.
    written: Option<u32>,
    /// Batches of display runs not named, in the order read.
    held: VecDeque<Vec<Record>>,
}

impl Stream {
    /// The run on show is gone: nothing is read until the run state names a display run. What
    /// is held may be the next run's first batches, and stays.
    pub(crate) fn forget(&mut self) {
        self.run = None;
        self.next = 0;
        self.reached = 0;
        self.written = None;
    }
}

impl ViewModel {
    /// What one frame read of the display stream (RFC 005 rule 14): the 60 Hz path, with
    /// nothing read as well, which settles what the Host said it had written.
    pub fn display(&mut self, records: &[Record]) {
        for batch in records.split_inclusive(|r| matches!(r, Record::Instant { .. })) {
            // A transport carries whole batches, each closed by its `instant`.
            let Some(&Record::Instant { run, .. }) = batch.last() else {
                continue;
            };
            if self.stream.run == Some(run) {
                self.read_batch(batch);
            } else {
                self.stream.held.push_back(batch.to_vec());
                if self.stream.held.len() > HELD_BATCHES {
                    self.stream.held.pop_front();
                }
            }
        }
        if let Some(written) = self.stream.written.take()
            && written > self.stream.next
        {
            self.stream.next = written;
            self.note_loss(self.stream.reached);
        }
    }

    /// A batch of the display run being read.
    fn read_batch(&mut self, batch: &[Record]) {
        let Some(&Record::Instant { tick, batch: n, .. }) = batch.last() else {
            return;
        };
        if n < self.stream.next {
            return;
        }
        if n > self.stream.next {
            self.note_loss(self.stream.reached);
        }
        self.stream.next = n.saturating_add(1);
        self.stream.reached = self.stream.reached.max(tick);
        for r in batch {
            match *r {
                Record::Sample {
                    index,
                    actor,
                    value,
                    tick,
                } => {
                    self.series.display(actor, index, value, tick);
                }
                Record::Instant { tick, .. } => self.follow_window(tick),
                _ => {}
            }
        }
        self.topology.apply_display(batch);
    }

    /// The run state says where the stream is, the run standing at the tick `now`. A display run
    /// other than the one being read is a new run's, when the model has forgotten the old; else
    /// it is the run on show moved back or branched, and what was not read of the old display run
    /// up to `now` is lost.
    pub(crate) fn stream_position(&mut self, position: Option<DisplayPosition>, now: u64) {
        let Some(DisplayPosition { run, batches }) = position else {
            self.stream.forget();
            return;
        };
        if self.stream.run != Some(run) {
            if self.stream.run.is_some() {
                if self.stream.reached < now {
                    self.note_loss(self.stream.reached);
                }
                self.stream.reached = self.stream.reached.min(now);
            }
            self.stream.run = Some(run);
            self.stream.next = 0;
            let held = std::mem::take(&mut self.stream.held);
            for batch in held {
                if matches!(batch.last(), Some(&Record::Instant { run: r, .. }) if r == run) {
                    self.read_batch(&batch);
                } else {
                    self.stream.held.push_back(batch);
                }
            }
        }
        self.stream.written = Some(batches);
    }
}

#[cfg(test)]
mod tests;
