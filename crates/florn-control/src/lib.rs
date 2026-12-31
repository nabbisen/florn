//! The control interface: commands, queries, subscriptions, notifications, and the code catalogue
//! with typed parameters (RFC 005 §6; RFC 007).
//!
//! One definition, as Rust types, with the canonical binary encoding over every transport and
//! a version (RFC 005 rule 25); the catalogue of codes with typed parameters (RFC 007 §4). No
//! text: the front end's catalogue renders. Implemented by PR-07 (the notification) and PR-08 of
//! `rfcs/handoffs/005-host-architecture/task-breakdown-pr-plan.md`.
#![forbid(unsafe_code)]

pub mod catalogue;
pub mod display;
pub mod message;
pub mod notification;

pub use catalogue::{
    CATALOGUE, CLAUSES, Code, Entry, FaultCode, ParamType, ScopeKind, with_clauses,
};
pub use display::{DisplayPath, Record as DisplayRecord, Reduced, Transport};
pub use florn_model::{TargetRefusal, target_ticks};
pub use message::{
    Answer, CONTROL_VERSION, ChangeSummary, ChannelSummary, Command, DecodeError, DisplayPosition,
    Envelope, ExportKind, FieldValue, FileKind, Message, Pacing, Progress, Query, Residency,
    RunState, SeedChoice, SendSummary, Subscription, SubscriptionKind, TraceLeftOut, Unit, decode,
    encode, intervention_content,
};
pub use notification::{At, Ends, Notification, Scope, Severity, Value};
