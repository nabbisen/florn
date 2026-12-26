//! The market's chart follows the run (RFC 017 rule 1). While the window follows, it holds the
//! **latest bars**, as many as can be told apart at the panel's width, and ends where the span in
//! progress ends, so that it moves a bar at a time. After "Fit" it holds the **whole run** and
//! grows with it, as it does once the run has ended (RFC 014 rule 7). A pan or a zoom releases it;
//! "Follow the run" takes it up again.
//!
//! The window is the plots' own (`vm.plots.viewport`). The waveforms' keeps its length and
//! slides, and nothing here changes it: without a venue these calls leave it to
//! [`PlotViewport::follow_run`](crate::plot::PlotViewport::follow_run).
use florn_control::RunState;

use crate::ViewModel;

/// The width a bar's column has in a window that holds the latest bars: wide enough that a
/// hollow body shows its inside beside a filled one (the body takes seven tenths of it).
pub const LATEST_COLUMN_PX: f32 = 8.0;

impl ViewModel {
    /// The run is at `now`: a following window follows it.
    pub(crate) fn follow_window(&mut self, now: u64) {
        if !self.plots.viewport.follow {
            return;
        }
        let Some(bar) = self.bar_span() else {
            self.plots.viewport.follow_run(now);
            return;
        };
        // A display batch may be read after the progress of a later instant: a market's window
        // does not go back for it, as nothing would move it forward again after the run's end.
        let now = now.max(self.run.now.map_or(0, |a| a.tick));
        if self.run.state == RunState::Ended {
            self.fit_to(now);
            return;
        }
        // The end of the span that holds `now`: the bar in progress is drawn whole.
        let end = (now / bar).saturating_add(1).saturating_mul(bar);
        if self.plots.viewport.whole {
            self.fit_to(end - 1);
            return;
        }
        let columns = (self.plots.viewport.area()[2] / LATEST_COLUMN_PX)
            .floor()
            .max(1.0) as u64;
        let span = bar.saturating_mul(columns).max(2);
        self.plots.viewport.span = span;
        self.plots.viewport.from = end.saturating_sub(span);
    }

    /// The market's window again, where it follows: after its size, the run's place or the
    /// scenario changed. Nothing for a scenario without a venue.
    pub fn refollow(&mut self) {
        if self.bar_span().is_some() {
            self.follow_window(self.run.now.map_or(0, |a| a.tick));
        }
    }

    /// "Follow the run": the cursor follows the instant, and the window the newest part of the
    /// run.
    pub fn follow_latest(&mut self) {
        self.plots.follow_instant();
        self.plots.viewport.follow = true;
        self.plots.viewport.whole = false;
        self.follow_window(self.run.now.map_or(0, |a| a.tick));
    }

    /// "Fit": the whole run, and the window holds the whole run as it goes on.
    pub fn fit_whole(&mut self) {
        self.plots.viewport.follow = true;
        self.plots.viewport.whole = true;
        self.fit_plots();
        self.refollow();
    }
}
