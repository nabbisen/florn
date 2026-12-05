//! The guest library for a trading agent (RFC 015 rules 11 to 13). An agent is a guest of the
//! world `florn:market/agent@0.1.0`, which includes the core world and adds nothing to it:
//! everything it exchanges with the venue is a message on its `market/session` port. This crate
//! holds those messages ([`Order`], [`Cancel`], [`VenueMessage`]), the [`Session`] that keeps an
//! agent's own book from the venue's reports and checks a message before it is sent
//! ([`Session::would_send`]), the [`Agent`] trait the venue's messages arrive on, and the
//! [`agent!`] macro that declares the world and exports.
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

mod session;
mod wire;

pub use session::{Outgoing, Resting, Session, WouldRefuse};

pub use wire::{
    Cancel, Cancellation, Cancelled, Filled, InstrumentInfo, LAYOUT, Level, Liquidity, MarketData,
    Order, OrderKind, Rejected, Rejection, Request, Rested, Side, Status, Throttled, VenueMessage,
};

/// The world of an agent, as its module manifest names it (RFC 015 rule 11).
pub const WORLD: &str = "florn:market/agent@0.1.0";

/// A trading agent: what it does when each of the venue's messages arrives. Every hook is given
/// the agent's [`Session`], already told of the message (its position, resting orders and
/// messages in flight are as the message leaves them), through which it sends orders and cancels
/// with the check of [`Session::would_send`] before them.
///
/// A message that is none of the venue's is not handed on: a line is written to the log. A test
/// intervention may send an agent any bytes (RFC 015 rule 17), so an agent never has to trust
/// them.
pub trait Agent: Sized {
    /// The first activation. `config` holds the declared parameters, for the `Config` type
    /// `agent!` generated. The session has not been told anything yet: the instrument and its
    /// limits arrive as the first message.
    fn init(actor: ActorId, config: &[u8]) -> Self;
    /// The instrument and the session's limits.
    fn on_instrument(&mut self, _session: &mut Session, _message: &InstrumentInfo) {}
    /// The best bid and ask and the last trade, as the venue published them.
    fn on_market_data(&mut self, _session: &mut Session, _message: &MarketData) {}
    /// Some or all of an order traded.
    fn on_filled(&mut self, _session: &mut Session, _message: &Filled) {}
    /// An order, or what is left of it, rests on the book.
    fn on_rested(&mut self, _session: &mut Session, _message: &Rested) {}
    /// An order left the book without trading.
    fn on_cancelled(&mut self, _session: &mut Session, _message: &Cancelled) {}
    /// The venue refused an order or a cancel.
    fn on_rejected(&mut self, _session: &mut Session, _message: &Rejected) {}
    /// Messages of this agent were not sent: it had too many on the way.
    fn on_throttled(&mut self, _session: &mut Session, _message: &Throttled) {}
    /// A timer of the agent's own.
    fn on_timer(&mut self, _session: &mut Session, _timer: TimerId) {}
}

/// An [`Agent`] as the core world's actor: it reads each message of the session, tells the
/// session and calls the agent. [`agent!`] exports it; it is not written by hand.
#[doc(hidden)]
pub struct Trader<A> {
    agent: A,
    session: Session,
}

impl<A: Agent> florn_guest::Actor for Trader<A> {
    fn init(actor: ActorId, ports: &[florn_guest::Port], config: &[u8]) -> Self {
        // The one port kind has one port (`min = 1`, `max = 1`).
        match ports.first() {
            Some(port) => Self {
                agent: A::init(actor, config),
                session: Session::new(port.id),
            },
            None => florn_guest::actor::trap(),
        }
    }

    fn on_message(&mut self, _port: PortId, payload: &[u8]) {
        let Some(message) = VenueMessage::decode(payload) else {
            florn_guest::host::log("a message that is not the venue's was not read");
            return;
        };
        self.session.observe(&message);
        let (agent, session) = (&mut self.agent, &mut self.session);
        match message {
            VenueMessage::Instrument(m) => agent.on_instrument(session, &m),
            VenueMessage::MarketData(m) => agent.on_market_data(session, &m),
            VenueMessage::Filled(m) => agent.on_filled(session, &m),
            VenueMessage::Rested(m) => agent.on_rested(session, &m),
            VenueMessage::Cancelled(m) => agent.on_cancelled(session, &m),
            VenueMessage::Rejected(m) => agent.on_rejected(session, &m),
            VenueMessage::Throttled(m) => agent.on_throttled(session, &m),
        }
    }

    fn on_timer(&mut self, timer: TimerId) {
        self.agent.on_timer(&mut self.session, timer);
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
