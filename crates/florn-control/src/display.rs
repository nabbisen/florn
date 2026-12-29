//! The display stream (RFC 005 rule 14): the high-rate telemetry a front end draws from, as
//! fixed-size binary records of sixteen bytes, written by the Host after it reduced (OBS-003,
//! OBS-008) and carried by a transport the reader does not see: a ring in shared memory, or
//! one message per Host tick. The trace is never affected by this path.
//!
//! The stream is a sequence of batches: what the Host wrote since the last take, after a slice of
//! a paced advance or a command, in one batch or, where it is long, in several. A batch ends with
//! an `instant`: the tick the Host had reached, the number of the **display run** and the
//! batch's number in that run. A record stands alone: a reader needs no state to decode it.
//!
//! ```text
//! offset  size  field   instant        flight                          activity                        sample
//! 0       1     kind    0              1                               2                               3
//! 1       1     byte    0              the sender's port index         bit 0: a fault occurred         the index of the f64 field
//! 2       2     half    the run        the connection's index          activations (saturating)        the actor's index in id order
//! 4       4     word    the batch      the delay in ticks, as an f32   the actor                       the value, as an f32
//! 8       8     tick    the instant    the instant sent                the last activation             the tick of the report
//! ```
//!
//! Every field is little-endian. A connection's index is its position among the scenario's
//! connections in id order, and a port's is its position in the connection's ports (255 for
//! one beyond the 255th); the front end has both from the `scenario` query. The delay is a
//! 32-bit float because the display interpolates a flight's position and a float keeps every
//! delay a scenario can state; the exact ticks are in the trace.
//!
//! A `sample` is one `f64` field of a report that a domain draws as a series (RFC 014 rules 2 and 3;
//! RFC 012 finding F-6). The index is the field's place among the actor's declared `f64` fields,
//! counted in channel order and then field order, so that a front end computes it from the channel
//! summaries it holds; the value is a float of 32 bits because the display interpolates and draws,
//! and the exact `f64` is in the trace.
//!
//! **The stream says its own continuity** (RFC 005 rule 14, version 3). A new run, a move back's
//! replay and a branch each start a new display run, whose number (wrapping) the run state names;
//! the batches of a display run are numbered from 0 with none left out by the writer. So a reader
//! drops the batches of another display run, and knows a loss, whatever caused it, by a number
//! that is missing: the samples from the last batch it received to the next are lost. A batch is
//! carried whole or not at all, by both transports.
//!
//! **Reader rules** (RFC 014 rule 3). A record of a kind the reader does not know is skipped by its
//! fixed size (every record is sixteen bytes); the stream's version is [`VERSION`], carried in the
//! ring's header and in the first word of every message batch, and a reader of a newer version
//! refuses the stream before it reads a record ([`check_version`]).
use std::collections::BTreeMap;

/// The size of one record.
pub const RECORD_BYTES: usize = 16;
/// The stream's layout version, carried by the transport (the ring's header, the first word of a
/// message batch), not by each record. Version 2 adds the `sample` record (RFC 012 finding F-6),
/// version 3 the display run's and the batch's numbers in the `instant` record.
pub const VERSION: u32 = 3;

/// A stream of a newer version than this reader's: refused before a record is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NewerStream {
    /// The version the stream declares.
    pub found: u32,
}

/// Whether a reader of [`VERSION`] may read a stream that declares `found`: an older stream is read
/// (a record kind it lacks is not in it), a newer one is refused.
pub fn check_version(found: u32) -> Result<(), NewerStream> {
    if found > VERSION {
        Err(NewerStream { found })
    } else {
        Ok(())
    }
}

/// One record of the display stream.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Record {
    /// The last record of a batch: the instant the Host reached, the display run the batch is of
    /// and the batch's number in that run, from 0.
    Instant { tick: u64, run: u16, batch: u32 },
    /// A delivery in flight: on `connection`, from its port `port`, for `delay` ticks from
    /// `sent`. Written when the delivery is scheduled, so that the display can draw it moving.
    Flight {
        connection: u16,
        port: u8,
        delay: f32,
        sent: u64,
    },
    /// An actor's activations in the batch, `count` of them (saturating), the last at `last`;
    /// `faulted` when one of them faulted.
    Activity {
        actor: u32,
        count: u16,
        faulted: bool,
        last: u64,
    },
    /// One `f64` field of a report drawn as a series: the field's `index` among the actor's
    /// declared `f64` fields, the actor's place in id order, the `value` as a float of 32 bits, and
    /// the `tick` of the report (RFC 014 rule 3).
    Sample {
        index: u8,
        actor: u16,
        value: f32,
        tick: u64,
    },
}

const KIND_INSTANT: u8 = 0;
const KIND_FLIGHT: u8 = 1;
const KIND_ACTIVITY: u8 = 2;
const KIND_SAMPLE: u8 = 3;

impl Record {
    /// The sixteen bytes.
    pub fn encode(&self) -> [u8; RECORD_BYTES] {
        let (kind, byte, half, word, tick) = match *self {
            Record::Instant { tick, run, batch } => (KIND_INSTANT, 0, run, batch, tick),
            Record::Flight {
                connection,
                port,
                delay,
                sent,
            } => (KIND_FLIGHT, port, connection, delay.to_bits(), sent),
            Record::Activity {
                actor,
                count,
                faulted,
                last,
            } => (KIND_ACTIVITY, u8::from(faulted), count, actor, last),
            Record::Sample {
                index,
                actor,
                value,
                tick,
            } => (KIND_SAMPLE, index, actor, value.to_bits(), tick),
        };
        let mut b = [0u8; RECORD_BYTES];
        b[0] = kind;
        b[1] = byte;
        b[2..4].copy_from_slice(&half.to_le_bytes());
        b[4..8].copy_from_slice(&word.to_le_bytes());
        b[8..16].copy_from_slice(&tick.to_le_bytes());
        b
    }

    /// The record of sixteen bytes, or `None` for a short slice or an unknown kind (a reader that
    /// skips unknown kinds does so by [`decode_all`]).
    pub fn decode(b: &[u8]) -> Option<Self> {
        if b.len() < RECORD_BYTES {
            return None;
        }
        let byte = b[1];
        let half = u16::from_le_bytes([b[2], b[3]]);
        let word = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
        let tick = u64::from_le_bytes(b[8..16].try_into().ok()?);
        Some(match b[0] {
            KIND_INSTANT => Record::Instant {
                tick,
                run: half,
                batch: word,
            },
            KIND_FLIGHT => Record::Flight {
                connection: half,
                port: byte,
                delay: f32::from_bits(word),
                sent: tick,
            },
            KIND_ACTIVITY => Record::Activity {
                actor: word,
                count: half,
                faulted: byte & 1 == 1,
                last: tick,
            },
            KIND_SAMPLE => Record::Sample {
                index: byte,
                actor: half,
                value: f32::from_bits(word),
                tick,
            },
            _ => return None,
        })
    }
}

/// The records as one byte string, in order.
pub fn encode_all(records: &[Record]) -> Vec<u8> {
    let mut out = Vec::with_capacity(records.len() * RECORD_BYTES);
    for r in records {
        out.extend_from_slice(&r.encode());
    }
    out
}

/// The records of a byte string, in order; `None` when its length is no multiple of a record's. A
/// record of a kind this reader does not know is **skipped by its fixed size** (RFC 014 rule 3):
/// a newer Host's kind costs the reader that record and no more.
pub fn decode_all(bytes: &[u8]) -> Option<Vec<Record>> {
    if !bytes.len().is_multiple_of(RECORD_BYTES) {
        return None;
    }
    Some(
        bytes
            .as_chunks::<RECORD_BYTES>()
            .0
            .iter()
            .filter_map(|c| Record::decode(c))
            .collect(),
    )
}

/// `enum(transport)` of RFC 007: what carries the stream to the display.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transport {
    /// The ring in shared memory, where the page is cross-origin isolated.
    Shared,
    /// One transferred message per Host tick.
    Messages,
}

impl Transport {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Shared => "shared",
            Self::Messages => "messages",
        }
    }
    /// The path records are dropped on, for `telemetry.dropped`.
    pub fn path(self) -> DisplayPath {
        match self {
            Self::Shared => DisplayPath::Ring,
            Self::Messages => DisplayPath::Messages,
        }
    }
}

/// `enum(display-path)` of RFC 007: where records were dropped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplayPath {
    Ring,
    Messages,
}

impl DisplayPath {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ring => "ring",
            Self::Messages => "messages",
        }
    }
}

/// An actor's activity folded over the batches read since the display last drew.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Activity {
    pub count: u32,
    pub faulted: bool,
    pub last: u64,
}

/// The reduction above the transport (rule 14), the same for both: the batches a display read
/// since it last drew, folded into one update. Every flight is kept, in order (what to draw of
/// them, to the display's ceiling, is the view model's choice); an actor's activity is summed;
/// every sample is kept, in order (they are bounded by the sensors' periods, RFC 014 rule 3); the
/// instant is the last reached.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reduced {
    pub instant: Option<u64>,
    pub flights: Vec<Record>,
    pub activity: BTreeMap<u32, Activity>,
    pub samples: Vec<Record>,
}

impl Reduced {
    /// Fold records into this reduction, in their order.
    pub fn fold(&mut self, records: &[Record]) {
        for r in records {
            match *r {
                Record::Instant { tick, .. } => self.instant = Some(tick),
                Record::Flight { .. } => self.flights.push(*r),
                Record::Sample { .. } => self.samples.push(*r),
                Record::Activity {
                    actor,
                    count,
                    faulted,
                    last,
                } => {
                    let a = self.activity.entry(actor).or_default();
                    a.count = a.count.saturating_add(u32::from(count));
                    a.faulted |= faulted;
                    a.last = a.last.max(last);
                }
            }
        }
    }
    /// Clear what was drawn, keeping nothing.
    pub fn clear(&mut self) {
        self.instant = None;
        self.flights.clear();
        self.activity.clear();
        self.samples.clear();
    }
}

#[cfg(test)]
mod tests;
