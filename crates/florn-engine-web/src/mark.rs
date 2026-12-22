//! The Host's mark of a function a guest called (RFC 005 rule 32, PR-74c). A guest's imports are
//! bound straight to the Host's own functions, so a trap or a panic inside one of them unwinds
//! through the guest's frames into the worker's `try` around the call into the guest, where it
//! would be taken as the guest's fault. The worker tells the two apart by this counter: it is raised
//! by the first thing such a function does and lowered by the last, its drops included, and a trap
//! leaves it raised, since nothing runs after one. The worker reads it with `florn_host_depth`
//! before a guest's call and after its trap: higher is the Host's.
//!
//! [`within`] is the whole of every such function's body, so that nothing the function does is
//! outside the mark: the lookup of a name (a `String` clone that allocates), the reads of the
//! call's state, the result checks, the drops. A deliberate refusal lowers it once, just before
//! its trap ([`lower_before_trap`]), which leaves the depth equal and the trap the guest's, as it
//! was. This module builds on every target so that its rules are tested natively; a trap runs no
//! `Drop` on the guest target (`panic = "abort"`), which the test models by a panic that unwinds
//! (`Drop` does nothing while the thread panics).

use std::cell::Cell;

thread_local! {
    static DEPTH: Cell<u32> = const { Cell::new(0) };
}

/// The depth: how many functions of the Host that a guest called have not returned.
pub fn depth() -> u32 {
    DEPTH.with(|d| d.get())
}

/// Lower the mark once, for a refusal that is about to trap on purpose.
pub fn lower_before_trap() {
    DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
}

/// Raised on creation, lowered on drop: declared first, it drops last.
struct Mark;

impl Mark {
    fn enter() -> Mark {
        DEPTH.with(|d| d.set(d.get() + 1));
        Mark
    }
}

impl Drop for Mark {
    fn drop(&mut self) {
        // A trap runs no destructor on the guest target; a native unwinding panic stands for it.
        if !std::thread::panicking() {
            lower_before_trap();
        }
    }
}

/// Run the body of a function that a guest called, from its first instruction to its last: the mark
/// is raised before `body` starts and lowered after everything `body` made has been dropped, so
/// `body` returns a plain value and makes its temporaries inside.
pub fn within<R: Copy>(body: impl FnOnce() -> R) -> R {
    let _mark = Mark::enter();
    body()
}

#[cfg(test)]
mod tests;
