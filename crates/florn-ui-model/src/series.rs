//! Series (RFC 014 rules 3 to 5): what a report draws as a line over time, kept with retention.
//!
//! A series is one numeric field of an actor's reports that its domain declares (RFC 015 finding
//! C-2). It arrives as a display `sample` record (the live path: the index of the field among the
//! actor's fields of the domain's drawn kinds, counted in channel order and then field order, the
//! actor's place in id order, the value as a float of 32 bits, the tick) and can be decoded again from a trace window's report payloads (the second
//! path: the same index, the exact value, taken to the same float). A series keeps **a ring of the
//! most recent [`RING`] samples** and, for the window it is drawn in, **the minimum and maximum of
//! each pixel column** ([`Series::columns`]), so that drawing costs the window's width and not the
//! number of samples (rule 4). What lies before the ring is filled from `trace-window` when the
//! window is scrolled back ([`Series::backfill`]) and dropped again when it returns
//! ([`Series::forget_older`]).
//!
//! The model decides nothing a language decides: a label is the actor's name and the field's
//! (`m1.speed`, `pid.output`; rule 5), a unit is text (`rad/s`) the shell formats.
use std::collections::VecDeque;

use florn_control::message::{ActorSummary, ModuleSummary, ScenarioSummary, TraceEntry};

use crate::workspace::{ChannelSeries, Drawn, UnitOf, ValueKind};

/// The ring's size (RFC 014 rule 4 and its open question 1): 4,096 samples of a series, 16 bytes
/// each, 64 KiB; a sensor of one millisecond holds four seconds, and the window the person scrolls
/// back to is filled from the trace. It is a constant, not a profile field: a profile that held
/// more would make what the display shows depend on a setting that is not part of the run.
pub const RING: usize = 4_096;

/// One sample of a series: the tick of the report and the value as a float of 32 bits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub tick: u64,
    pub value: f32,
}

/// The samples of one pixel column of a window: the extremes, the first and the last, in time
/// order. A column nobody sampled in is `None` (the held value passes through it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Column {
    pub min: f32,
    pub max: f32,
    pub first: f32,
    pub last: f32,
}

/// Where a series' values come from: the actor, the field's index among the actor's fields of the
/// domain's drawn kinds, and so the channel and the field's byte offset in a report's payload.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub actor: u32,
    pub index: u8,
    pub channel: u32,
    /// The byte offset of the field in the report's payload.
    pub offset: usize,
    pub field: String,
    pub kind: ValueKind,
}

/// The pixel columns of a window, kept while the window and the width stay.
#[derive(Clone, Debug, PartialEq)]
struct Columns {
    from: u64,
    to: u64,
    cells: Vec<Option<Column>>,
}

impl Columns {
    /// The column of a tick of the window, by integer arithmetic.
    fn of(&self, tick: u64) -> Option<usize> {
        if tick < self.from || tick > self.to {
            return None;
        }
        let span = u128::from(self.to - self.from) + 1;
        let n = self.cells.len() as u128;
        Some(((u128::from(tick - self.from) * n) / span) as usize)
    }

    fn add(&mut self, s: Sample) {
        if let Some(i) = self.of(s.tick) {
            let c = &mut self.cells[i];
            *c = Some(match *c {
                None => Column {
                    min: s.value,
                    max: s.value,
                    first: s.value,
                    last: s.value,
                },
                Some(c) => Column {
                    min: c.min.min(s.value),
                    max: c.max.max(s.value),
                    first: c.first,
                    last: s.value,
                },
            });
        }
    }
}

/// One series.
#[derive(Clone, Debug, PartialEq)]
pub struct Series {
    pub source: Source,
    /// The actor's name and the field's, `m1.speed` (rule 5).
    pub label: String,
    /// The unit as text (`rad/s`); `None` is the axis of dimensionless values (rule 5).
    pub unit: Option<String>,
    /// The catalogue's key for the field's name, when the domain declares one.
    pub label_key: Option<&'static str>,
    /// A controller's series: off by default in the plots panel (rule 7); a sensor's are on.
    pub controller: bool,
    ring: VecDeque<Sample>,
    /// What was loaded from the trace before the ring's oldest sample, in time order.
    older: Vec<Sample>,
    /// The samples this series produced in the run, the ring's and those it let go.
    count: u64,
    /// The tick of the newest sample the series let go (the ring's oldest, or one `fill` cut):
    /// every sample at or before it may be missing, none after it is. `None` while the series
    /// has let nothing go, and again when a move back is replayed from a checkpoint that
    /// rewrites what it had let go.
    lost_to: Option<u64>,
    /// The tick of the newest sample the full ring let go of.
    evicted_to: Option<u64>,
    /// The values, at the ring's newest tick, that a fill from the trace put there before the
    /// display stream brought them: the stream's own copy of each is not taken again.
    ahead: Vec<u32>,
    /// After a move back, the tick of the newest sample kept: the way forward is told again, and
    /// what the series has is not taken twice.
    heard: Option<u64>,
    /// The ring has let samples go in this run: what a move back cuts from it cannot be counted
    /// on to have what came before.
    overflowed: bool,
    columns: Option<Columns>,
}

impl Series {
    pub(crate) fn new(
        source: Source,
        label: String,
        unit: Option<String>,
        controller: bool,
    ) -> Self {
        Self {
            source,
            label,
            unit,
            label_key: None,
            controller,
            ring: VecDeque::new(),
            older: Vec::new(),
            count: 0,
            lost_to: None,
            evicted_to: None,
            ahead: Vec::new(),
            heard: None,
            overflowed: false,
            columns: None,
        }
    }

    /// Whether a fill that reads the trace from the instant reached backward, and has read all
    /// from `read_to` on, has given this series all it can hold: a full ring whose oldest sample
    /// is among what was read, or a ring that never let a sample go, and whose dropped samples,
    /// where the display dropped from `dropped`, are among what was read.
    fn filled_back_to(&self, read_to: u64, dropped: Option<u64>) -> bool {
        match self.ring.front() {
            Some(oldest) if self.ring.len() == RING => read_to < oldest.tick,
            _ => !self.overflowed && dropped.is_none_or(|d| read_to < d),
        }
    }

    /// A sample of the run, in time order. The oldest of a full ring goes.
    pub fn push(&mut self, s: Sample) {
        // A series is in time order: an earlier tick is the run told again.
        if self.heard.is_some_and(|t| s.tick <= t)
            || self.ring.back().is_some_and(|l| s.tick < l.tick)
        {
            return;
        }
        if self.ring.back().is_some_and(|l| l.tick == s.tick) {
            if let Some(i) = self.ahead.iter().position(|&b| b == s.value.to_bits()) {
                self.ahead.swap_remove(i);
                return;
            }
        } else {
            self.ahead.clear();
        }
        if self.ring.len() == RING
            && let Some(gone) = self.ring.pop_front()
        {
            self.lost_to = self.lost_to.max(Some(gone.tick));
            self.evicted_to = self.evicted_to.max(Some(gone.tick));
            self.overflowed = true;
            if self.columns.as_ref().is_some_and(|c| gone.tick >= c.from) {
                // What the window counted of it is not in the ring any more: counted again at
                // the next draw.
                self.columns = None;
            }
        }
        self.ring.push_back(s);
        self.count += 1;
        if let Some(c) = &mut self.columns {
            c.add(s);
        }
    }

    /// The samples this series produced in the run: the ring holds the newest [`RING`] of them.
    pub fn count(&self) -> u64 {
        self.count
    }

    /// The tick of the newest sample this series let go, or `None` when it holds every sample
    /// the run produced from the start (or from where the last move back was replayed from): a
    /// span before it may have had samples the series does not hold.
    pub fn lost_to(&self) -> Option<u64> {
        self.lost_to
    }

    /// The newest sample.
    pub fn latest(&self) -> Option<Sample> {
        self.ring.back().copied()
    }

    /// The tick of the oldest sample the ring holds, or of the older ones loaded from the trace.
    pub fn oldest(&self) -> Option<u64> {
        self.older
            .first()
            .map(|s| s.tick)
            .or_else(|| self.ring.front().map(|s| s.tick))
    }

    /// The ring's samples and the older ones, in time order.
    pub fn samples(&self) -> impl Iterator<Item = Sample> + '_ {
        self.older.iter().copied().chain(self.ring.iter().copied())
    }

    /// How many samples are kept (the ring's and the older).
    pub fn kept(&self) -> usize {
        self.older.len() + self.ring.len()
    }

    /// The last sample at or before `tick`: the value the plant holds there.
    pub fn held_at(&self, tick: u64) -> Option<Sample> {
        let at = self.ring.partition_point(|s| s.tick <= tick);
        if at > 0 {
            return self.ring.get(at - 1).copied();
        }
        let at = self.older.partition_point(|s| s.tick <= tick);
        at.checked_sub(1).and_then(|i| self.older.get(i).copied())
    }

    /// Fill what lies before the ring from a window of the trace: the samples older than the
    /// oldest kept, in time order, are put in front (a sample the series has is not taken twice).
    pub fn backfill(&mut self, samples: &[Sample]) {
        let before = self.oldest().unwrap_or(u64::MAX);
        let mut older: Vec<Sample> = samples
            .iter()
            .copied()
            .filter(|s| s.tick < before)
            .collect();
        if older.is_empty() {
            return;
        }
        older.extend(std::mem::take(&mut self.older));
        self.older = older;
        self.columns = None;
    }

    /// Fill what the display lost from a window of the trace (RFC 017 rule 3): the samples the
    /// series lacks, wherever in time they lie, are put among those it has, so that it holds what
    /// a run without drops would have held. A sample is lacking when the series has no sample of
    /// that tick and value (two of one tick are two). The ring keeps the newest [`RING`]; what
    /// `backfill` loaded stays where it was older than the ring. Returns how many were added.
    pub fn fill(&mut self, samples: &[Sample]) -> usize {
        let mut theirs = samples.to_vec();
        theirs.sort_by_key(|s| s.tick);
        let mut merged: Vec<Sample> = Vec::with_capacity(self.ring.len() + theirs.len());
        let mut ours = self.ring.iter().copied().peekable();
        let mut other = theirs.into_iter().peekable();
        let mut added = 0;
        // What this adds at the newest tick of the merge: the stream may still bring it.
        let mut ahead = Vec::new();
        loop {
            let tick = match (ours.peek(), other.peek()) {
                (None, None) => break,
                (Some(a), None) => a.tick,
                (None, Some(b)) => b.tick,
                (Some(a), Some(b)) => a.tick.min(b.tick),
            };
            ahead.clear();
            let from = merged.len();
            while let Some(x) = ours.next_if(|x| x.tick == tick) {
                merged.push(x);
            }
            let have = merged.len();
            let mut group: Vec<Sample> = Vec::new();
            while let Some(y) = other.next_if(|y| y.tick == tick) {
                group.push(y);
            }
            // Of the samples of this tick and value the trace has, the series holds as many: the
            // series' own are counted, and each one more is added.
            let mut seen: Vec<u32> = Vec::new();
            for y in &group {
                let bits = y.value.to_bits();
                if seen.contains(&bits) {
                    continue;
                }
                seen.push(bits);
                let need = group.iter().filter(|g| g.value.to_bits() == bits).count();
                let own = merged[from..have]
                    .iter()
                    .filter(|x| x.value.to_bits() == bits)
                    .count();
                for _ in own..need {
                    merged.push(*y);
                    ahead.push(bits);
                    added += 1;
                }
            }
        }
        if added == 0 {
            return 0;
        }
        // Those that were ahead at this tick already stay so.
        let newest = merged.last().map(|x| x.tick);
        if self.ring.back().map(|x| x.tick) != newest {
            self.ahead.clear();
        }
        self.ahead.append(&mut ahead);
        let split = merged.len().saturating_sub(RING);
        if let Some(cut) = split.checked_sub(1).and_then(|i| merged.get(i)) {
            self.lost_to = self.lost_to.max(Some(cut.tick));
            self.evicted_to = self.evicted_to.max(Some(cut.tick));
            self.overflowed = true;
        }
        let start = merged.get(split).map_or(u64::MAX, |x| x.tick);
        self.older.retain(|x| x.tick < start);
        self.ring = merged.split_off(split).into();
        self.count += added as u64;
        self.columns = None;
        added
    }

    /// The series may lack any sample before `tick`: it is about to be read again from the
    /// trace, or the run came from a checkpoint and never had it.
    pub fn unread_before(&mut self, tick: u64) {
        self.lost_to = self.lost_to.max(tick.checked_sub(1));
    }

    /// Every record the trace has, from the instant `tick` on, has been filled in: what the
    /// series lacks now is what lies before `tick`, and what its ring cannot keep, everything
    /// before the oldest sample of a full one.
    pub fn refilled(&mut self, tick: u64, unreadable_to: Option<u64>) {
        self.lost_to = if self.ring.len() < RING {
            // What the ring let go of from before the run's first record is not read again.
            let gone = self.evicted_to.zip(unreadable_to).map(|(e, u)| e.min(u));
            tick.checked_sub(1).max(gone)
        } else {
            self.ring.front().and_then(|s| s.tick.checked_sub(1))
        };
    }

    /// Let go of what `backfill` loaded: the window is on the run again.
    pub fn forget_older(&mut self) {
        if !self.older.is_empty() {
            self.older.clear();
            self.columns = None;
        }
    }

    /// The extremes of the samples of the window `from..=to` in `width` pixel columns. Kept while
    /// the window and the width stay, and updated by each sample that arrives; built again, from
    /// the ring, when they change. The cells are at most `width`: what is drawn does not grow with
    /// the samples.
    pub fn columns(&mut self, from: u64, to: u64, width: usize) -> &[Option<Column>] {
        let width = width.max(1);
        let to = to.max(from);
        let fresh = self
            .columns
            .as_ref()
            .is_some_and(|c| c.from == from && c.to == to && c.cells.len() == width);
        if !fresh {
            let mut c = Columns {
                from,
                to,
                cells: vec![None; width],
            };
            for s in self.older.iter().chain(self.ring.iter()) {
                c.add(*s);
            }
            self.columns = Some(c);
        }
        match &self.columns {
            Some(c) => &c.cells,
            None => &[],
        }
    }

    /// The values and the ticks over all kept samples: for a fit.
    pub fn extent(&self) -> Option<(f32, f32)> {
        self.samples().map(|s| s.value).fold(None, |e, v| match e {
            None => Some((v, v)),
            Some((lo, hi)) => Some((lo.min(v), hi.max(v))),
        })
    }

    /// A move backward (RFC 009 rule 7): the run is as it stood at the start of the instant `tick`,
    /// every event before it handled and none at it, so the samples from `tick` on are not of the
    /// run any more.
    ///
    /// The replay starts at the checkpoint at `replay_from` and writes the display again from it;
    /// when the cut leaves nothing, what the series had let go and the replay rewrites is not
    /// missing any more, and only what lies before `replay_from` may be.
    pub fn truncate_from(&mut self, tick: u64, replay_from: u64) {
        let before = self.ring.len() + self.older.len();
        self.ahead.clear();
        while self.ring.back().is_some_and(|s| s.tick >= tick) {
            self.ring.pop_back();
        }
        self.older.retain(|s| s.tick < tick);
        self.heard = self.ring.back().or(self.older.last()).map(|s| s.tick);
        let gone = before - self.ring.len() - self.older.len();
        self.count = self.count.saturating_sub(gone as u64);
        if gone > 0 {
            self.columns = None;
        }
        if self.ring.is_empty() && self.older.is_empty() {
            self.lost_to = self
                .lost_to
                .and_then(|l| replay_from.checked_sub(1).map(|c| l.min(c)));
        }
    }

    /// Forget the run's samples: the series stays, as the scenario declares it.
    fn clear(&mut self) {
        self.ring.clear();
        self.older.clear();
        self.count = 0;
        self.lost_to = None;
        self.evicted_to = None;
        self.ahead.clear();
        self.heard = None;
        self.overflowed = false;
        self.columns = None;
    }
}

/// The series of a scenario, in the order of their declaration.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SeriesSet {
    /// The scenario's actor ids in id order: a `sample` record's actor is a place in it.
    ids: Vec<u32>,
    series: Vec<Series>,
}

impl SeriesSet {
    /// The series of a scenario: for each actor in id order, each field its domain declares
    /// ([`Drawn`]). A guest module's layouts are in its summary; a built-in's are the domain's.
    pub fn of(s: &ScenarioSummary, drawn: &Drawn) -> Self {
        let mut ids: Vec<u32> = s.actors.iter().map(|a| a.id).collect();
        ids.sort_unstable();
        let mut actors: Vec<&ActorSummary> = s.actors.iter().collect();
        actors.sort_by_key(|a| a.id);
        let mut series = Vec::new();
        for a in actors {
            match (&a.module, &a.builtin) {
                (Some(module), _) => {
                    if let Some(m) = s.modules.iter().find(|m| m.name == *module) {
                        guest_series(a, m, drawn, &mut series);
                    }
                }
                (None, Some(builtin)) => builtin_series(s, a, builtin, drawn, &mut series),
                (None, None) => {}
            }
        }
        Self { ids, series }
    }

    pub fn list(&self) -> &[Series] {
        &self.series
    }
    pub fn list_mut(&mut self) -> &mut [Series] {
        &mut self.series
    }
    pub fn is_empty(&self) -> bool {
        self.series.is_empty()
    }

    /// The series of an actor's field.
    pub fn get(&self, actor: u32, index: u8) -> Option<&Series> {
        self.series
            .iter()
            .find(|s| s.source.actor == actor && s.source.index == index)
    }

    /// A display `sample` record (the live path). A record of a series the scenario does not
    /// declare is not kept: the display is a view, and what it says that is not known is not drawn.
    pub fn display(&mut self, actor: u16, index: u8, value: f32, tick: u64) -> bool {
        let Some(&id) = self.ids.get(usize::from(actor)) else {
            return false;
        };
        let Some(s) = self
            .series
            .iter_mut()
            .find(|s| s.source.actor == id && s.source.index == index)
        else {
            return false;
        };
        s.push(Sample { tick, value });
        true
    }

    /// The samples a window of the trace holds, by series (the second path): the committed
    /// reports that carry their payloads, each drawn field taken to a float of 32 bits as the
    /// display does. Entries with no payload give nothing.
    pub fn decode(&self, entries: &[TraceEntry]) -> Vec<(usize, Sample)> {
        let mut out = Vec::new();
        for e in entries {
            let TraceEntry::Handled {
                at,
                target,
                reports,
                ..
            } = e
            else {
                continue;
            };
            for r in reports {
                let Some(payload) = &r.payload else {
                    continue;
                };
                for (i, s) in self.series.iter().enumerate() {
                    if s.source.actor != *target || s.source.channel != r.channel {
                        continue;
                    }
                    let Some(bytes) = payload.get(s.source.offset..s.source.offset + 8) else {
                        continue;
                    };
                    let Ok(bytes) = <[u8; 8]>::try_from(bytes) else {
                        continue;
                    };
                    out.push((
                        i,
                        Sample {
                            tick: at.tick,
                            value: s.source.kind.sample(bytes),
                        },
                    ));
                }
            }
        }
        out
    }

    /// Fill what the ring lacks from a window of the trace (the person scrolled back).
    pub fn backfill(&mut self, entries: &[TraceEntry]) {
        let mut by: Vec<Vec<Sample>> = vec![Vec::new(); self.series.len()];
        for (i, s) in self.decode(entries) {
            by[i].push(s);
        }
        for (s, samples) in self.series.iter_mut().zip(&by) {
            s.backfill(samples);
        }
    }

    /// Fill what the display lost from a window of the trace (RFC 017 rule 3): the samples each
    /// series lacks are put among those it has. Returns how many were added, in all.
    pub fn fill(&mut self, entries: &[TraceEntry]) -> usize {
        let mut by: Vec<Vec<Sample>> = vec![Vec::new(); self.series.len()];
        for (i, s) in self.decode(entries) {
            by[i].push(s);
        }
        self.series
            .iter_mut()
            .zip(&by)
            .map(|(s, samples)| s.fill(samples))
            .sum()
    }

    /// Whether a fill read backward to `read_to` has given every series all it can hold
    /// ([`Series::filled_back_to`]).
    pub fn filled_back_to(&self, read_to: u64, dropped: Option<u64>) -> bool {
        self.series
            .iter()
            .all(|s| s.filled_back_to(read_to, dropped))
    }

    /// Let go of every series' older samples.
    pub fn forget_older(&mut self) {
        for s in &mut self.series {
            s.forget_older();
        }
    }

    /// A move backward: the samples from the instant it reached on go. The replay writes the
    /// display again from the checkpoint at `replay_from`. True when a series had let samples
    /// go: the way back cannot be counted on to have them.
    pub fn truncate_from(&mut self, tick: u64, replay_from: u64) -> bool {
        let lost = self.series.iter().any(|s| s.lost_to().is_some());
        for s in &mut self.series {
            s.truncate_from(tick, replay_from);
        }
        lost
    }

    /// A new run: the samples go, the series stay.
    pub fn clear_run(&mut self) {
        for s in &mut self.series {
            s.clear();
        }
    }
}

/// The declared fields of a guest's channels, with their indexes (counted over every field of the
/// domain's drawn kinds) and byte offsets (RFC 002 rule 16: a `bool` is one byte, `u64`, `s64`
/// and `f64` eight, a field of variable size ends the fixed prefix).
fn guest_series(a: &ActorSummary, m: &ModuleSummary, drawn: &Drawn, out: &mut Vec<Series>) {
    let mut index = 0usize;
    for c in &m.channels {
        let mut at = Some(0usize);
        for (name, ty) in &c.fields {
            let offset = at;
            at = match (ty.as_str(), at) {
                ("bool", Some(o)) => Some(o + 1),
                (_, Some(o)) if ValueKind::of(ty).is_some() => Some(o + 8),
                _ => None,
            };
            let Some(kind) = ValueKind::of(ty).filter(|k| drawn.kinds.contains(k)) else {
                continue;
            };
            let i = index;
            index += 1;
            let (Some(offset), Ok(i)) = (offset, u8::try_from(i)) else {
                continue;
            };
            let Some(declared) = drawn
                .channels
                .iter()
                .find(|d| d.channel == c.name && d.field.is_none_or(|f| f == name))
            else {
                continue;
            };
            let mut series = Series::new(
                Source {
                    actor: a.id,
                    index: i,
                    channel: c.channel,
                    offset,
                    field: name.clone(),
                    kind,
                },
                format!("{}.{name}", a.name),
                unit_of(declared, m, name),
                true,
            );
            series.label_key = declared.label;
            out.push(series);
        }
    }
}

/// A built-in's series, as its domain declares them. The label is the actor's name and its
/// `signal-out` port's (the field's when it has none), and the unit is the signal's own when the
/// scenario writes one, else the declared one.
fn builtin_series(
    s: &ScenarioSummary,
    a: &ActorSummary,
    builtin: &str,
    drawn: &Drawn,
    out: &mut Vec<Series>,
) {
    for declared in drawn.builtins.iter().filter(|b| b.builtin == builtin) {
        let port = a.ports.iter().find(|p| p.ty.ends_with("signal-out"));
        let field = port.map_or(declared.field, |p| p.name.as_str());
        let signal_unit = port.and_then(|p| {
            s.connections
                .iter()
                .find(|c| c.ports.contains(&(a.id, p.id)))
                .and_then(|c| c.attrs.iter().find(|(k, _)| k == "unit"))
                .map(|(_, v)| v.clone())
        });
        let mut series = Series::new(
            Source {
                actor: a.id,
                index: declared.index,
                channel: declared.channel,
                offset: declared.offset,
                field: field.to_string(),
                kind: declared.kind,
            },
            format!("{}.{field}", a.name),
            signal_unit.or_else(|| declared.unit.map(str::to_string)),
            false,
        );
        series.label_key = declared.label;
        out.push(series);
    }
}

/// A guest series' unit, from where the domain says it comes.
fn unit_of(declared: &ChannelSeries, m: &ModuleSummary, field: &str) -> Option<String> {
    match declared.unit {
        UnitOf::None => None,
        UnitOf::Fixed(unit) => Some(unit.to_string()),
        UnitOf::Table(table, key) => table_unit(m, table, key, field),
    }
}

/// A unit for a field from a module's domain table, as the module summary carries it: an entry
/// that is a table written as inline TOML. A field the table leaves out is dimensionless.
fn table_unit(m: &ModuleSummary, table: &str, key: &str, field: &str) -> Option<String> {
    let (_, entries) = m.tables.iter().find(|(name, _)| name == table)?;
    let (_, units) = entries.iter().find(|(k, _)| k == key)?;
    // Inline TOML, `{ input = "rad/s", error = "rad/s" }` (RFC 012 finding F-19).
    let inner = units.trim().strip_prefix('{')?.strip_suffix('}')?;
    inner.split(',').find_map(|pair| {
        let (k, v) = pair.split_once('=')?;
        if k.trim() != field {
            return None;
        }
        let unit = v.trim().strip_prefix('"')?.strip_suffix('"')?;
        (!unit.is_empty()).then(|| unit.to_string())
    })
}

#[cfg(test)]
mod tests;
