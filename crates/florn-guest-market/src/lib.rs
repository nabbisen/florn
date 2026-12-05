//! The guest library for a trading agent (RFC 015 rules 11 to 13). An agent is a guest of the
//! world `florn:market/agent@0.1.0`, which includes the core world and adds nothing to it:
//! everything it exchanges with the venue is a message on its `market/session` port. This crate
//! holds those messages ([`Order`], [`Cancel`], [`VenueMessage`]), the [`Agent`] trait the
//! venue's messages arrive on, and the [`agent!`] macro that declares the world and exports.
//!
//! Prices are whole numbers of the instrument's price steps and quantities whole numbers of
//! lots: no floating point is used here (RFC 015 rule 13).
//!
//! An agent depends on `florn-guest` too: the exports `agent!` writes name it.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub use florn_guest::{ActorId, PortId, TimerId};

#[doc(hidden)]
pub use florn_guest as __florn_guest;

mod wire;

pub use wire::{
    Cancel, Cancellation, Cancelled, Filled, InstrumentInfo, LAYOUT, Level, Liquidity, MarketData,
    Order, OrderKind, Rejected, Rejection, Request, Rested, Side, Status, Throttled, VenueMessage,
};

/// The world of an agent, as its module manifest names it (RFC 015 rule 11).
pub const WORLD: &str = "florn:market/agent@0.1.0";

/// A trading agent: what it does when each of the venue's messages arrives. `session` is its one
/// `market/session` port, through which it sends [`Order`]s and [`Cancel`]s with
/// [`Order::send`] and [`Cancel::send`].
///
/// A message that is none of the venue's is not handed on: a line is written to the log. A test
/// intervention may send an agent any bytes (RFC 015 rule 17), so an agent never has to trust
/// them.
pub trait Agent: Sized {
    /// The first activation. `config` holds the declared parameters, for the `Config` type
    /// `agent!` generated.
    fn init(actor: ActorId, session: PortId, config: &[u8]) -> Self;
    /// The instrument and the session's limits.
    fn on_instrument(&mut self, _message: &InstrumentInfo) {}
    /// The best bid and ask and the last trade, as the venue published them.
    fn on_market_data(&mut self, _message: &MarketData) {}
    /// Some or all of an order traded.
    fn on_filled(&mut self, _message: &Filled) {}
    /// An order, or what is left of it, rests on the book.
    fn on_rested(&mut self, _message: &Rested) {}
    /// An order left the book without trading.
    fn on_cancelled(&mut self, _message: &Cancelled) {}
    /// The venue refused an order or a cancel.
    fn on_rejected(&mut self, _message: &Rejected) {}
    /// Messages of this agent were not sent: it had too many on the way.
    fn on_throttled(&mut self, _message: &Throttled) {}
    /// A timer of the agent's own.
    fn on_timer(&mut self, _timer: TimerId) {}
}

/// An [`Agent`] as the core world's actor: it reads each message of the session and calls the
/// agent. [`agent!`] exports it; it is not written by hand.
#[doc(hidden)]
pub struct Trader<A>(A);

impl<A: Agent> florn_guest::Actor for Trader<A> {
    fn init(actor: ActorId, ports: &[florn_guest::Port], config: &[u8]) -> Self {
        // The one port kind has one port (`min = 1`, `max = 1`).
        match ports.first() {
            Some(session) => Self(A::init(actor, session.id, config)),
            None => florn_guest::actor::trap(),
        }
    }

    fn on_message(&mut self, _port: PortId, payload: &[u8]) {
        match VenueMessage::decode(payload) {
            Some(VenueMessage::Instrument(m)) => self.0.on_instrument(&m),
            Some(VenueMessage::MarketData(m)) => self.0.on_market_data(&m),
            Some(VenueMessage::Filled(m)) => self.0.on_filled(&m),
            Some(VenueMessage::Rested(m)) => self.0.on_rested(&m),
            Some(VenueMessage::Cancelled(m)) => self.0.on_cancelled(&m),
            Some(VenueMessage::Rejected(m)) => self.0.on_rejected(&m),
            Some(VenueMessage::Throttled(m)) => self.0.on_throttled(&m),
            None => florn_guest::host::log("a message that is not the venue's was not read"),
        }
    }

    fn on_timer(&mut self, timer: TimerId) {
        self.0.on_timer(timer);
    }
}

/// Declare an agent and export it (RFC 015 rules 11 and 13): the module manifest, with the world
/// `florn:market/agent@0.1.0`, the table `[market]` with `kind = "agent"` and the one port
/// `venue` of type `market/session`; the `Config` and telemetry types, as `florn_guest::declare!`
/// writes them; and the exports. A telemetry field is a whole number, a bool or a text: the Host
/// refuses a floating-point one.
///
/// ```ignore
/// florn_guest_market::agent! {
///     agent: Taker,
///     kind: "taker",
///     description: "Takes what is offered",
///     params: [(period, "period", ticks, false, default = "10ms")],
///     telemetry: [],
///     resources: [("memory", "1MiB"), ("pending-timers", 1)],
/// }
/// ```
#[macro_export]
macro_rules! agent {
    (
        agent: $agent:ty,
        kind: $kind:literal,
        description: $description:literal,
        params: [ $($params:tt)* ],
        telemetry: [ $($telemetry:tt)* ],
        resources: [ $($resources:tt)* ] $(,)?
    ) => {
        $crate::__florn_guest::declare! {
            world: "florn:market/agent@0.1.0",
            kind: $kind,
            description: $description,
            ports: [("venue", "market/session", 1, 1)],
            params: [ $($params)* ],
            telemetry: [ $($telemetry)* ],
            resources: [ $($resources)* ],
            tables: [("market", [("kind", "agent")])],
        }
        $crate::__florn_guest::actor!($crate::Trader<$agent>);
    };
}
