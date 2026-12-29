//! The plots' state (RFC 014 rule 7): the time window the waveforms are drawn in, which series are
//! on, and the cursor. A second viewport beside the topology's: time against value, where the
//! topology's is a plane. The window follows the run while it advances and is released when the
//! person pans or zooms; "fit" returns it.
//!
//! The window is in ticks, as the run is; a tick's length in seconds comes from the scenario
//! (`time_base`) so that the shell can write the axis in the run's time unit. Nothing here is
//! part of the run: it is what a person looks at (a per-browser convenience, rule 7).
use std::collections::BTreeSet;

use crate::series::{Series, SeriesSet};
use crate::topology::Point;

/// The room the axes take in the panel: the value axis's labels on the left, the time axis's under
/// the lanes, a little air above and on the right (a lane's legend and its axis' unit are inside the area, in the strip above its frame).
pub const MARGIN_LEFT: f32 = 64.0;
pub const MARGIN_BOTTOM: f32 = 28.0;
pub const MARGIN_TOP: f32 = 16.0;
pub const MARGIN_RIGHT: f32 = 12.0;

/// The window the run starts with, in ticks, before any sample says more.
pub const DEFAULT_SPAN: u64 = 1_000_000;

/// The window of the plots and the panel's size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlotViewport {
    /// The first tick of the window.
    pub from: u64,
    /// The window's length in ticks, at least 1.
    pub span: u64,
    /// The window follows the run (rule 7): its end is the run's instant.
    pub follow: bool,
    /// The person asked for the whole run ("Fit"), not only its newest part: a new run keeps it,
    /// until a pan, a zoom or "Follow the run". The market's chart reads it: its window would
    /// else hold the latest bars (RFC 017 rule 1).
    pub whole: bool,
    /// The panel's size in pixels.
    pub size: Point,
}

impl Default for PlotViewport {
    fn default() -> Self {
        Self {
            from: 0,
            span: DEFAULT_SPAN,
            follow: true,
            whole: false,
            size: Point { x: 640.0, y: 360.0 },
        }
    }
}

impl PlotViewport {
    /// The plot area inside the margins: `[x, y, width, height]`, never smaller than one pixel.
    pub fn area(&self) -> [f32; 4] {
        let w = (self.size.x - MARGIN_LEFT - MARGIN_RIGHT).max(1.0);
        let h = (self.size.y - MARGIN_TOP - MARGIN_BOTTOM).max(1.0);
        [MARGIN_LEFT, MARGIN_TOP, w, h]
    }

    /// The last tick of the window.
    pub fn to(&self) -> u64 {
        self.from.saturating_add(self.span - 1)
    }

    /// The window's width in whole pixel columns.
    pub fn columns(&self) -> usize {
        self.area()[2].floor().max(1.0) as usize
    }

    /// The x of a tick in screen pixels (left of the area for ticks before the window).
    pub fn x_of(&self, tick: u64) -> f32 {
        let [x, _, w, _] = self.area();
        let k = (tick as f64 - self.from as f64) / self.span as f64;
        x + (k * f64::from(w)) as f32
    }

    /// The tick under an x in screen pixels, clamped to the run's start.
    pub fn tick_at(&self, px: f32) -> u64 {
        let [x, _, w, _] = self.area();
        let k = f64::from(px - x) / f64::from(w);
        let t = self.from as f64 + k * self.span as f64;
        if t <= 0.0 { 0 } else { t as u64 }
    }

    /// The run is at `now`: a following window ends there, with its length kept; before the window
    /// has filled it starts at 0.
    pub fn follow_run(&mut self, now: u64) {
        if self.follow {
            self.from = (now + 1).saturating_sub(self.span);
        }
    }

    /// Pan by a screen-space delta (a drag): the window is released.
    pub fn pan_by(&mut self, dx: f32) {
        let [_, _, w, _] = self.area();
        let shift = f64::from(dx) / f64::from(w) * self.span as f64;
        let from = self.from as f64 - shift;
        self.from = if from <= 0.0 { 0 } else { from as u64 };
        self.release();
    }

    /// The person took the window: it neither follows the run nor holds the whole of it.
    fn release(&mut self) {
        self.follow = false;
        self.whole = false;
    }

    /// Zoom by `factor` (above 1 shows less time) keeping the tick under `px` where it is: the
    /// window is released.
    pub fn zoom_at(&mut self, px: f32, factor: f32) {
        let [x, _, w, _] = self.area();
        let k = f64::from(px - x) / f64::from(w);
        let anchor = self.from as f64 + k * self.span as f64;
        let span = (self.span as f64 / f64::from(factor.max(1e-3))).clamp(2.0, 1.0e15);
        let from = anchor - k * span;
        self.span = span as u64;
        self.from = if from <= 0.0 { 0 } else { from as u64 };
        self.release();
    }

    /// "Fit": the whole of what the run has produced, following it again.
    pub fn fit(&mut self, first: u64, now: u64) {
        self.from = first.min(now);
        self.span = (now - self.from + 1).max(2);
        self.follow = true;
    }
}

/// One row of the table that is the plots' accessible twin (RFC 014 rule 8): a visible series, its
/// unit and its value at the cursor.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub actor: u32,
    pub index: u8,
    pub label: String,
    /// The catalogue's key for the field's name, when the domain declares one.
    pub label_key: Option<&'static str>,
    pub unit: Option<String>,
    /// Drawn from an integer field: its text is exact or marked ([`Row::integer_text`]).
    pub integer: bool,
    /// The value held at the cursor: the last sample at or before it; `None` before the first.
    pub value: Option<f32>,
    /// The tick of that sample.
    pub at: Option<u64>,
    /// The series the arrow keys move the cursor along.
    pub focused: bool,
}

/// The first magnitude at which a float of 32 bits is no longer every integer: 2²⁴.
const EXACT_BELOW: f32 = 16_777_216.0;

impl Row {
    /// An integer series' value as text (RFC 015 finding C-2 (c)): the integer itself below 2²⁴
    /// in magnitude, where the sample is exact, and marked "≈" at or above it. `None` for a real
    /// series, whose number the front end writes as it writes any real, and before a value.
    pub fn integer_text(&self) -> Option<String> {
        let v = self.value.filter(|_| self.integer)?;
        let mark = if v.abs() < EXACT_BELOW { "" } else { "≈" };
        Some(format!("{mark}{v:.0}"))
    }
}

/// What the plots show: the window, the toggles and the cursor.
#[derive(Clone, Debug, PartialEq)]
pub struct Plots {
    pub viewport: PlotViewport,
    /// The series whose state differs from its default (sensors on, controllers off; rule 7).
    toggled: BTreeSet<(u32, u8)>,
    /// The cursor's tick, set by the arrow keys or a pointer; `None` follows the run's instant.
    pub cursor: Option<u64>,
    /// A tick's length in seconds, from the scenario.
    pub seconds_per_tick: f64,
    /// The series the keyboard moves the cursor along, by actor and index; the first shown when
    /// none is.
    pub focus: Option<(u32, u8)>,
}

impl Default for Plots {
    fn default() -> Self {
        Self {
            viewport: PlotViewport::default(),
            toggled: BTreeSet::new(),
            cursor: None,
            seconds_per_tick: 1e-9,
            focus: None,
        }
    }
}

impl Plots {
    /// Whether a series is drawn.
    pub fn shown(&self, s: &Series) -> bool {
        let default = !s.controller;
        default != self.toggled.contains(&(s.source.actor, s.source.index))
    }

    /// Turn a series on or off.
    pub fn toggle(&mut self, actor: u32, index: u8) {
        if !self.toggled.remove(&(actor, index)) {
            self.toggled.insert((actor, index));
        }
    }

    /// The series the keyboard moves along: the focused one if it is shown, else the first shown.
    pub fn focused<'a>(&self, set: &'a SeriesSet) -> Option<&'a Series> {
        let shown = || set.list().iter().filter(|s| self.shown(s));
        self.focus
            .and_then(|(a, i)| shown().find(|s| s.source.actor == a && s.source.index == i))
            .or_else(|| shown().next())
    }

    /// Focus a series (the person clicked its row or toggled it on).
    pub fn focus_on(&mut self, actor: u32, index: u8) {
        self.focus = Some((actor, index));
    }

    /// The cursor moves by `steps` samples of the focused series (negative: back): to the next
    /// sample after the cursor, or the previous before it, and stops at the ends. The cursor is
    /// the person's from then on (it no longer follows the instant), and the window is released
    /// to show it if it lies outside.
    pub fn step_cursor(&mut self, set: &SeriesSet, now: u64, steps: i64) {
        let Some(s) = self.focused(set) else {
            return;
        };
        let mut at = self.cursor.unwrap_or(now);
        for _ in 0..steps.unsigned_abs() {
            let next = if steps > 0 {
                s.samples().map(|p| p.tick).find(|t| *t > at)
            } else {
                s.samples().map(|p| p.tick).take_while(|t| *t < at).last()
            };
            match next {
                Some(t) => at = t,
                None => break,
            }
        }
        self.put_cursor(at);
    }

    /// Home and End: the cursor goes to the series' first or last sample.
    pub fn cursor_to_end(&mut self, set: &SeriesSet, last: bool) {
        let Some(s) = self.focused(set) else {
            return;
        };
        let t = if last {
            s.latest().map(|p| p.tick)
        } else {
            s.oldest()
        };
        if let Some(t) = t {
            self.put_cursor(t);
        }
    }

    /// Page up and page down: the cursor moves by the window's length, to the sample at or before
    /// the tick it lands on.
    pub fn page_cursor(&mut self, set: &SeriesSet, now: u64, forward: bool) {
        let Some(s) = self.focused(set) else {
            return;
        };
        let at = self.cursor.unwrap_or(now);
        let span = self.viewport.span;
        let target = if forward {
            at.saturating_add(span)
        } else {
            at.saturating_sub(span)
        };
        let landed = s.held_at(target).map(|p| p.tick);
        // A page always moves: if the sample at or before the landing is where the cursor is (or
        // beyond it, going back), the next one in the direction is taken.
        let t = match (forward, landed) {
            (true, Some(t)) if t > at => Some(t),
            (true, _) => s.samples().map(|p| p.tick).find(|t| *t > at),
            (false, Some(t)) if t < at => Some(t),
            // Landing before the first sample: the first.
            (false, None) => s.oldest().filter(|t| *t < at),
            (false, _) => s.samples().map(|p| p.tick).take_while(|t| *t < at).last(),
        };
        if let Some(t) = t {
            self.put_cursor(t);
        }
    }

    /// The cursor to `tick`, the window released to show it.
    pub fn put_cursor(&mut self, tick: u64) {
        self.cursor = Some(tick);
        let (from, to) = (self.viewport.from, self.viewport.to());
        if tick < from || tick > to {
            self.viewport.release();
            self.viewport.from = if tick < from {
                tick
            } else {
                tick.saturating_sub(self.viewport.span - 1)
            };
        }
    }

    /// The cursor goes back to following the run's instant.
    pub fn follow_instant(&mut self) {
        self.cursor = None;
    }

    /// The table that is the plots' twin: a row for each shown series with its value at the
    /// cursor (the instant when none is set).
    pub fn rows(&self, set: &SeriesSet, now: u64) -> Vec<Row> {
        let at = self.cursor.unwrap_or(now);
        let focused = self.focused(set).map(|s| (s.source.actor, s.source.index));
        set.list()
            .iter()
            .filter(|s| self.shown(s))
            .map(|s| {
                let held = s.held_at(at);
                Row {
                    actor: s.source.actor,
                    index: s.source.index,
                    label: s.label.clone(),
                    label_key: s.label_key,
                    unit: s.unit.clone(),
                    integer: s.source.kind.integer(),
                    value: held.map(|p| p.value),
                    at: held.map(|p| p.tick),
                    focused: focused == Some((s.source.actor, s.source.index)),
                }
            })
            .collect()
    }

    /// A new run: the window starts at 0 following the run, and the cursor follows it too; a
    /// "Fit" stays.
    pub fn new_run(&mut self) {
        self.viewport.from = 0;
        self.viewport.follow = true;
        self.cursor = None;
    }

    /// A new scenario: the toggles of the old one go (an id may mean another actor).
    pub fn reset(&mut self, tick: &str) {
        *self = Self {
            seconds_per_tick: time_base(tick).unwrap_or(1e-9),
            ..Self::default()
        };
    }
}

/// A tick's length in seconds, from the scenario's text (`1ns`, `100us`, `1ms`, `1s`).
pub fn time_base(tick: &str) -> Option<f64> {
    let digits = tick
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(tick.len());
    let (n, unit) = tick.split_at(digits);
    let n: f64 = n.parse().ok()?;
    // Divided by a power of ten, which is exact, and not multiplied by its inverse, which is not.
    let per_second = match unit {
        "s" => 1.0,
        "ms" => 1e3,
        "us" | "µs" => 1e6,
        "ns" => 1e9,
        "ps" => 1e12,
        _ => return None,
    };
    Some(n / per_second)
}

/// The step of an axis' ticks: the smallest of 1, 2 and 5 times a power of ten that gives at most
/// `max` ticks over `range`.
pub fn nice_step(range: f64, max: usize) -> f64 {
    let raw = range / max.max(1) as f64;
    if raw.is_nan() || raw <= 0.0 || !raw.is_finite() {
        return 1.0;
    }
    let mut scale = 1.0;
    while scale > raw {
        scale /= 10.0;
    }
    while scale * 10.0 <= raw {
        scale *= 10.0;
    }
    [1.0, 2.0, 5.0, 10.0]
        .iter()
        .map(|m| m * scale)
        .find(|s| *s >= raw)
        .unwrap_or(scale * 10.0)
}

#[cfg(test)]
mod tests;
