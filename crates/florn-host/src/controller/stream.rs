//! The display stream's numbering (RFC 005 rule 14, version 3): the number of the display run,
//! which a new run, a move back and a branch move on, and the number of each batch in it, written
//! into the `instant` record that closes the batch. A front end reads from the numbers what it
//! has lost, and the run state tells it which display run is the present one.
use florn_control::display::Record;
use florn_control::message::DisplayPosition;

/// The most records of a batch before its `instant`. A transport carries a batch whole or not
/// at all (the ring holds 65,536 records), so a long take is several batches.
pub(super) const BATCH_RECORDS: usize = 4_096;

#[derive(Debug, Default)]
pub(super) struct Numbering {
    run: u16,
    /// The batches written in this display run: the next one's number.
    batches: u32,
    /// The instant the last batch written closes with.
    reached: u64,
}

impl Numbering {
    /// The run is another one, or the same moved back or branched: what follows is numbered
    /// from 0 under the next number.
    pub(super) fn new_run(&mut self) {
        *self = Self {
            run: self.run.wrapping_add(1),
            ..Self::default()
        };
    }

    pub(super) fn run(&self) -> u16 {
        self.run
    }

    pub(super) fn position(&self) -> DisplayPosition {
        DisplayPosition {
            run: self.run,
            batches: self.batches,
        }
    }

    /// One take of the run's records, closed by its `instant`, as numbered batches. A batch
    /// that is not the take's last closes with the instant before the take: the Host has not
    /// yet said all of what led to the later one.
    pub(super) fn number(&mut self, mut records: Vec<Record>) -> Vec<Record> {
        // Nothing is taken while the display is off.
        let Some(Record::Instant { tick, .. }) = records.pop() else {
            return records;
        };
        let mut out = Vec::with_capacity(records.len() + 1 + records.len() / BATCH_RECORDS);
        let mut chunks = records.chunks(BATCH_RECORDS).peekable();
        loop {
            out.extend_from_slice(chunks.next().unwrap_or_default());
            let last = chunks.peek().is_none();
            out.push(Record::Instant {
                tick: if last { tick } else { self.reached },
                run: self.run,
                batch: self.batches,
            });
            self.batches = self.batches.wrapping_add(1);
            if last {
                self.reached = tick;
                return out;
            }
        }
    }
}

#[cfg(test)]
mod tests;
