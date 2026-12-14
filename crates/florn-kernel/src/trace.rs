//! The trace and the digest (RFC 001 §10; RFC 005 §5): records in the canonical encoding with
//! payload digests computed once, a BLAKE3 chain stored at fixed intervals and at the end, the
//! comparison of two runs' stored chain values, and per-actor chains computed from kept records.

use crate::effect::Effect;
use crate::key::{EventKey, Identity};

/// A 32-byte BLAKE3 digest.
pub type Digest = [u8; 32];

/// The kinds of fault (RFC 002 rule 41), as the trace encodes them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum FaultKind {
    Trap = 1,
    Budget = 2,
    Stack = 3,
    Memory = 4,
    Quota = 5,
    Contract = 6,
}

/// A record of the trace (RFC 001 rule 44; RFC 005 rule 20).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Record {
    /// A handled event and what it committed.
    Handled {
        key: EventKey,
        target: Identity,
        metered: u64,
        draws: u32,
        effects: Vec<CommittedEffect>,
    },
    /// An activation that ended in a fault: nothing committed.
    Fault {
        key: EventKey,
        actor: Identity,
        kind: FaultKind,
        parameter: u32,
        metered: u64,
    },
    /// An intervention applied at the instant boundary.
    Intervention {
        key: EventKey,
        content_digest: Digest,
        content_len: u32,
    },
}

/// A committed effect with its sequence number (RFC 001 rule 17); payloads as digests (RFC 005 rule 21).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommittedEffect {
    Send {
        seq: u64,
        port: u32,
        len: u32,
        digest: Digest,
    },
    SetTimer {
        seq: u64,
        timer: u32,
        delay: u64,
    },
    CancelTimer {
        seq: u64,
        timer: u32,
    },
    Report {
        seq: u64,
        channel: u32,
        len: u32,
        digest: Digest,
    },
}

impl CommittedEffect {
    /// From an effect and its sequence number; the payload is hashed here, once.
    pub fn from_effect(seq: u64, e: &Effect) -> Self {
        match e {
            Effect::Send { port, payload } => Self::Send {
                seq,
                port: *port,
                len: payload.len() as u32,
                digest: *blake3::hash(payload).as_bytes(),
            },
            Effect::SetTimer { timer, delay } => Self::SetTimer {
                seq,
                timer: *timer,
                delay: *delay,
            },
            Effect::CancelTimer { timer } => Self::CancelTimer { seq, timer: *timer },
            Effect::Report { channel, payload } => Self::Report {
                seq,
                channel: *channel,
                len: payload.len() as u32,
                digest: *blake3::hash(payload).as_bytes(),
            },
        }
    }
    pub fn seq(&self) -> u64 {
        match self {
            Self::Send { seq, .. }
            | Self::SetTimer { seq, .. }
            | Self::CancelTimer { seq, .. }
            | Self::Report { seq, .. } => *seq,
        }
    }
}

/// The canonical encoding of a record (RFC 004 rule 30 applied to RFC 005 rule 20's formats).
pub fn encode(r: &Record) -> Vec<u8> {
    let mut w = Vec::with_capacity(96);
    fn key(w: &mut Vec<u8>, k: &EventKey) {
        w.extend_from_slice(&k.tick.to_le_bytes());
        w.extend_from_slice(&k.microstep.to_le_bytes());
        w.push(k.class);
        w.extend_from_slice(&k.tie.to_le_bytes());
        w.extend_from_slice(&k.origin.to_le_bytes());
        w.extend_from_slice(&k.seq.to_le_bytes());
    }
    match r {
        Record::Handled {
            key: k,
            target,
            metered,
            draws,
            effects,
        } => {
            w.push(1);
            key(&mut w, k);
            w.extend_from_slice(&target.to_le_bytes());
            w.extend_from_slice(&metered.to_le_bytes());
            w.extend_from_slice(&draws.to_le_bytes());
            w.extend_from_slice(&(effects.len() as u32).to_le_bytes());
            for e in effects {
                match e {
                    CommittedEffect::Send {
                        seq,
                        port,
                        len,
                        digest,
                    } => {
                        w.push(1);
                        w.extend_from_slice(&seq.to_le_bytes());
                        w.extend_from_slice(&port.to_le_bytes());
                        w.extend_from_slice(&len.to_le_bytes());
                        w.extend_from_slice(digest);
                    }
                    CommittedEffect::SetTimer { seq, timer, delay } => {
                        w.push(2);
                        w.extend_from_slice(&seq.to_le_bytes());
                        w.extend_from_slice(&timer.to_le_bytes());
                        w.extend_from_slice(&delay.to_le_bytes());
                    }
                    CommittedEffect::CancelTimer { seq, timer } => {
                        w.push(3);
                        w.extend_from_slice(&seq.to_le_bytes());
                        w.extend_from_slice(&timer.to_le_bytes());
                    }
                    CommittedEffect::Report {
                        seq,
                        channel,
                        len,
                        digest,
                    } => {
                        w.push(4);
                        w.extend_from_slice(&seq.to_le_bytes());
                        w.extend_from_slice(&channel.to_le_bytes());
                        w.extend_from_slice(&len.to_le_bytes());
                        w.extend_from_slice(digest);
                    }
                }
            }
        }
        Record::Fault {
            key: k,
            actor,
            kind,
            parameter,
            metered,
        } => {
            w.push(2);
            key(&mut w, k);
            w.extend_from_slice(&actor.to_le_bytes());
            w.push(*kind as u8);
            w.extend_from_slice(&parameter.to_le_bytes());
            w.extend_from_slice(&metered.to_le_bytes());
        }
        Record::Intervention {
            key: k,
            content_digest,
            content_len,
        } => {
            w.push(3);
            key(&mut w, k);
            w.extend_from_slice(&content_len.to_le_bytes());
            w.extend_from_slice(content_digest);
        }
    }
    w
}

/// The inverse of [`encode`]: `None` for anything that is not exactly one record.
pub fn decode(bytes: &[u8]) -> Option<Record> {
    struct R<'a>(&'a [u8], usize);
    impl R<'_> {
        fn take(&mut self, n: usize) -> Option<&[u8]> {
            let s = self.0.get(self.1..self.1.checked_add(n)?)?;
            self.1 += n;
            Some(s)
        }
        fn u8(&mut self) -> Option<u8> {
            Some(self.take(1)?[0])
        }
        fn u32(&mut self) -> Option<u32> {
            Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
        }
        fn u64(&mut self) -> Option<u64> {
            Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
        }
        fn digest(&mut self) -> Option<Digest> {
            self.take(32)?.try_into().ok()
        }
        fn key(&mut self) -> Option<EventKey> {
            Some(EventKey {
                tick: self.u64()?,
                microstep: self.u32()?,
                class: self.u8()?,
                tie: self.u64()?,
                origin: self.u32()?,
                seq: self.u64()?,
            })
        }
    }
    let mut r = R(bytes, 0);
    let record = match r.u8()? {
        1 => {
            let key = r.key()?;
            let target = r.u32()?;
            let metered = r.u64()?;
            let draws = r.u32()?;
            let n = r.u32()? as usize;
            if n > bytes.len() {
                return None;
            }
            let mut effects = Vec::with_capacity(n);
            for _ in 0..n {
                effects.push(match r.u8()? {
                    1 => CommittedEffect::Send {
                        seq: r.u64()?,
                        port: r.u32()?,
                        len: r.u32()?,
                        digest: r.digest()?,
                    },
                    2 => CommittedEffect::SetTimer {
                        seq: r.u64()?,
                        timer: r.u32()?,
                        delay: r.u64()?,
                    },
                    3 => CommittedEffect::CancelTimer {
                        seq: r.u64()?,
                        timer: r.u32()?,
                    },
                    4 => CommittedEffect::Report {
                        seq: r.u64()?,
                        channel: r.u32()?,
                        len: r.u32()?,
                        digest: r.digest()?,
                    },
                    _ => return None,
                });
            }
            Record::Handled {
                key,
                target,
                metered,
                draws,
                effects,
            }
        }
        2 => {
            let key = r.key()?;
            let actor = r.u32()?;
            let kind = match r.u8()? {
                1 => FaultKind::Trap,
                2 => FaultKind::Budget,
                3 => FaultKind::Stack,
                4 => FaultKind::Memory,
                5 => FaultKind::Quota,
                6 => FaultKind::Contract,
                _ => return None,
            };
            Record::Fault {
                key,
                actor,
                kind,
                parameter: r.u32()?,
                metered: r.u64()?,
            }
        }
        3 => {
            let key = r.key()?;
            let content_len = r.u32()?;
            Record::Intervention {
                key,
                content_digest: r.digest()?,
                content_len,
            }
        }
        _ => return None,
    };
    (r.1 == bytes.len()).then_some(record)
}

/// The actor a record concerns, for per-actor chains (RFC 005 rule 24).
pub fn actor_of(r: &Record) -> Option<Identity> {
    match r {
        Record::Handled { target, .. } => Some(*target),
        Record::Fault { actor, .. } => Some(*actor),
        Record::Intervention { .. } => None,
    }
}

/// The chain's state at a boundary: enough to continue the trace (RFC 001 rule 52).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TraceSnapshot {
    pub chain: Digest,
    pub records: u64,
    pub stored: Vec<(u64, Digest)>,
}

/// The trace of a run: the chain, the stored chain values, and optionally the records themselves.
#[derive(Clone, Debug)]
pub struct Trace {
    chain: Digest,
    records: u64,
    interval: u64,
    /// (record count at which it was stored, chain value) — at every multiple of `interval` and at the end.
    stored: Vec<(u64, Digest)>,
    /// Record counts a replay stores the chain at besides the interval's: the record's points
    /// (RFC 001 rule 50), so that a record exported before its run ended compares too.
    watched: Vec<u64>,
    recording: Option<Vec<Record>>,
    /// The encoded bytes and the count of the records pushed since this trace began (not carried
    /// by a checkpoint): what the mean record weighs, for the size of an export before it is
    /// assembled. Not part of the chain.
    tally: (u64, u64),
}

impl Trace {
    /// The chain interval (RFC 005 rule 23), as measured in Phase 1.
    /// The interval of RFC 005 rule 23 as measured in Phase 1: 40 bytes per 1,000 records,
    /// and a divergence localised within about ten milliseconds of work.
    pub const DEFAULT_INTERVAL: u64 = 1_000;

    pub fn new(interval: u64, record: bool) -> Self {
        Self {
            chain: [0; 32],
            records: 0,
            interval: interval.max(1),
            stored: Vec::new(),
            watched: Vec::new(),
            recording: if record { Some(Vec::new()) } else { None },
            tally: (0, 0),
        }
    }

    /// Store the chain at these record counts as well (a replay's reference points).
    pub fn watch(&mut self, mut counts: Vec<u64>) {
        counts.sort_unstable();
        counts.dedup();
        self.watched = counts;
    }

    /// Append a record: hash it into the chain (RFC 001 rule 48), store the chain at the interval.
    pub fn push(&mut self, r: Record) {
        let bytes = encode(&r);
        let mut h = blake3::Hasher::new();
        h.update(&self.chain);
        h.update(&bytes);
        self.chain = *h.finalize().as_bytes();
        self.records += 1;
        self.tally = (
            self.tally.0.saturating_add(bytes.len() as u64 + 4),
            self.tally.1 + 1,
        );
        if self.records.is_multiple_of(self.interval)
            || self.watched.binary_search(&self.records).is_ok()
        {
            self.stored.push((self.records, self.chain));
        }
        if let Some(v) = &mut self.recording {
            v.push(r);
        }
    }

    /// Store the chain's value now, as a point of the record, when the count is not stored yet
    /// (RFC 009 rule 10: a branch's record holds the point it branched at).
    pub fn mark(&mut self) {
        if self.stored.last().map(|(n, _)| *n) != Some(self.records) {
            self.stored.push((self.records, self.chain));
        }
    }

    /// The chain's state at a boundary, for a checkpoint (RFC 001 rule 51).
    pub fn snapshot(&self) -> TraceSnapshot {
        TraceSnapshot {
            chain: self.chain,
            records: self.records,
            stored: self.stored.clone(),
        }
    }

    /// A trace continuing from a snapshot (RFC 001 rule 52). Kept records start empty.
    pub fn restore(interval: u64, record: bool, s: TraceSnapshot) -> Self {
        Self {
            chain: s.chain,
            records: s.records,
            interval: interval.max(1),
            stored: s.stored,
            watched: Vec::new(),
            recording: if record { Some(Vec::new()) } else { None },
            tally: (0, 0),
        }
    }

    /// The weight tally (bytes and count) of the records pushed, to be carried over a restore of
    /// the same run: its mean is what the run's records weigh, which a restore does not change.
    pub fn tally(&self) -> (u64, u64) {
        self.tally
    }
    /// Take a tally from the trace this one replaces, when it holds more than this one does.
    pub fn carry_tally(&mut self, from: (u64, u64)) {
        if from.1 > self.tally.1 {
            self.tally = from;
        }
    }

    /// What the whole trace weighs in a run record, estimated: every record at the mean of those
    /// pushed since this trace began, each with its 4-byte length (the file's framing), or at 96
    /// bytes before any was.
    pub fn estimated_file_bytes(&self) -> u64 {
        let (bytes, count) = self.tally;
        let mean = if count == 0 {
            96
        } else {
            bytes.div_ceil(count)
        };
        self.records.saturating_mul(mean)
    }

    /// The chain value now.
    pub fn chain(&self) -> Digest {
        self.chain
    }
    pub fn chain_hex(&self) -> String {
        hex(&self.chain)
    }
    pub fn records(&self) -> u64 {
        self.records
    }
    pub fn interval(&self) -> u64 {
        self.interval
    }
    /// The stored values, with the end added (RFC 001 rule 48).
    pub fn stored(&self) -> Vec<(u64, Digest)> {
        let mut v = self.stored.clone();
        if v.last().map(|(n, _)| *n) != Some(self.records) {
            v.push((self.records, self.chain));
        }
        v
    }
    pub fn kept_records(&self) -> Option<&[Record]> {
        self.recording.as_deref()
    }
    /// The record counts watched besides the interval's (a replay's reference points).
    pub fn watched(&self) -> &[u64] {
        &self.watched
    }
    /// Keep every record from here on (RFC 001 rule 55: detail for a window by replay with
    /// recording switched on); `stop_recording` drops them and switches it off again.
    pub fn start_recording(&mut self) {
        if self.recording.is_none() {
            self.recording = Some(Vec::new());
        }
    }
    pub fn stop_recording(&mut self) {
        self.recording = None;
    }
    /// Whether records are kept.
    pub fn is_recording(&self) -> bool {
        self.recording.is_some()
    }
    /// The kept records after a restore in place (RFC 009 rule 7): the prefix up to the
    /// snapshot's count, when records are kept at all.
    pub fn set_kept(&mut self, mut records: Vec<Record>) {
        if self.recording.is_some() {
            records.truncate(usize::try_from(self.records).unwrap_or(usize::MAX));
            self.recording = Some(records);
        }
    }

    /// The chain over the records of one actor, from kept records (RFC 005 rule 24).
    pub fn actor_chain(&self, actor: Identity) -> Option<Digest> {
        let records = self.recording.as_ref()?;
        let mut chain = [0u8; 32];
        for r in records.iter().filter(|r| actor_of(r) == Some(actor)) {
            let mut h = blake3::Hasher::new();
            h.update(&chain);
            h.update(&encode(r));
            chain = *h.finalize().as_bytes();
        }
        Some(chain)
    }

    /// Compare this run's stored values with another's (RFC 001 rule 50).
    pub fn compare(&self, other: &[(u64, Digest)]) -> Comparison {
        compare(&self.stored(), other)
    }
}

/// The result of comparing two runs' stored chain values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Comparison {
    /// Equal at every stored point.
    Matched { points: u64 },
    /// The first stored point that differs lies after `from` records and at `to`.
    Diverged { from: u64, to: u64 },
    /// One run has stored points the other has not (different interval or length).
    Incomparable,
}

/// Compare a run's stored points with a record's: at every point the record holds, the run
/// must hold the same chain (it stored them: `watch`); a point the run never reached makes
/// the two incomparable.
pub fn compare_reference(mine: &[(u64, Digest)], reference: &[(u64, Digest)]) -> Comparison {
    let mut last_equal = 0u64;
    let mut points = 0u64;
    for (k, d) in reference {
        let Some((_, own)) = mine.iter().find(|(n, _)| n == k) else {
            return Comparison::Incomparable;
        };
        if own != d {
            return Comparison::Diverged {
                from: last_equal,
                to: *k,
            };
        }
        last_equal = *k;
        points += 1;
    }
    Comparison::Matched { points }
}

pub fn compare(a: &[(u64, Digest)], b: &[(u64, Digest)]) -> Comparison {
    let mut last_equal = 0u64;
    let mut points = 0u64;
    for (x, y) in a.iter().zip(b) {
        if x.0 != y.0 {
            return Comparison::Incomparable;
        }
        if x.1 != y.1 {
            return Comparison::Diverged {
                from: last_equal,
                to: x.0,
            };
        }
        last_equal = x.0;
        points += 1;
    }
    if a.len() != b.len() {
        Comparison::Incomparable
    } else {
        Comparison::Matched { points }
    }
}

pub fn hex(d: &[u8]) -> String {
    d.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests;
