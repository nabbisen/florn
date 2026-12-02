//! The target of "Go to…" (RFC 009 rule 19): a number of ticks, or a time with its unit (`1s`,
//! `250ms`), read as RFC 004 rule 23 reads a quantity and converted as rule 25 converts a time: by
//! exact decimal arithmetic, to a whole number of the scenario's ticks, or refused at the field.
//!
//! There is one conversion, the core's (`florn_model::target_ticks`, which `florn-control`
//! re-exports for the front ends). This module names it for the shell and keeps the vocabulary of
//! the field's refusals; it holds no copy of the arithmetic, so that two cannot drift (decision
//! D5 of Phase 5).

/// Why a target is refused at the field.
pub use florn_control::TargetRefusal as Problem;

/// The tick a person asked for: `text` is a count of ticks or a time, `tick` is the scenario's tick
/// length as written (`1ns`).
pub use florn_control::target_ticks;

#[cfg(test)]
mod tests;
