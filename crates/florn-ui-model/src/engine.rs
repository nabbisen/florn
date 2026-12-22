//! The browser's engine stopped the Host's module (RFC 005 rule 32, PR-74c). A trap in a call into
//! the Host's WebAssembly leaves the instance halfway through whatever it was doing, so nothing
//! may call it again: the page's worker says so once (`host-failed`), and from then on this view
//! sends nothing, shows one notice with a code of its own (`host.engine-trapped`, RFC 007 §4.3),
//! and says that it has stopped. What it showed up to then stays as it was; what the run would
//! have reached is not shown, and no digest is kept as reached.
use super::*;

impl ViewModel {
    /// The Host's module was stopped by the engine, with the first line of what the engine said.
    /// The first time only: a second message changes nothing.
    pub fn engine_trapped(&mut self, text: &str) {
        if self.engine_trap.is_some() {
            return;
        }
        self.engine_trap = Some(text.to_string());
        // Nothing waits for an answer that will not come, and nothing is sent.
        self.outbox.clear();
        self.run.chain = None;
        self.run.answer_pending = false;
        self.run.reproducible = false;
        let n = Notification::new(
            "host.engine-trapped",
            Severity::Error,
            Scope::run(),
            Ends::Run,
        )
        .with("text", Value::Text(text.into()));
        self.notices.push(Notice { notification: n });
    }

    /// Whether the engine stopped the Host's module: every control that would reach the Host is
    /// then disabled, and the page is to be reloaded.
    pub fn engine_failed(&self) -> bool {
        self.engine_trap.is_some()
    }
}

#[cfg(test)]
mod tests;
