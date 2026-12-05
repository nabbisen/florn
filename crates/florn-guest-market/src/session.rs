//! The session's book-keeping (RFC 015 rule 13): what an agent knows of its own session, kept
//! from the venue's reports, and a check before sending that answers with the reason the venue
//! would give, so that the safe path is the easy one.
//!
//! **The check can be overtaken.** A message takes the session's latency each way (RFC 016
//! rule 2), so the venue may halt, fill or cancel something while an order is on its way: the
//! agent's picture is the venue's of one latency ago, and a message the check let through may
//! still be refused. The check is exact about what the agent has itself sent and been told, and
//! cautious about the rest: an order in flight is counted as if it will rest and fill whole.
//! `cash-range` (RFC 016 rule 11) is not checked: it is not a risk setting and in practice
//! unreachable.

use alloc::vec::Vec;

use crate::{
    Cancel, InstrumentInfo, MarketData, Order, OrderKind, PortId, Rejection, Side, VenueMessage,
};

#[cfg(test)]
mod tests;

/// A message an agent means to send, for [`Session::would_send`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outgoing {
    Order(Order),
    Cancel(Cancel),
}

/// Why [`Session::would_send`] says no.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WouldRefuse {
    /// The venue's `instrument` has not arrived yet, so the session's limits are not known. It is
    /// the first message of a session (RFC 016 rule 9), so only an agent that sends from `init`
    /// meets it.
    NotTold,
    /// The throttle: the session has `max-in-flight` messages on their way, and one more would
    /// not be sent (RFC 016 rule 3).
    InFlight,
    /// The reason the venue would reject it with (RFC 016 rule 5).
    Rejection(Rejection),
}

impl WouldRefuse {
    /// The name of the reason: the enumeration's for a rejection, `in-flight` for the throttle,
    /// `not-told` before the instrument.
    pub fn name(self) -> &'static str {
        match self {
            Self::NotTold => "not-told",
            Self::InFlight => "in-flight",
            Self::Rejection(r) => r.name(),
        }
    }
}

/// An order of the session that rests on the book, as the reports say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resting {
    pub client_id: u64,
    pub side: Side,
    pub price: i64,
    /// What is left of it.
    pub quantity: u64,
    /// A cancel of it has been sent and not answered.
    pub cancelling: bool,
}

/// A message sent and not answered yet: the venue has not handled it, or its answer is on the
/// way back, or it was lost to the throttle and the notice has not arrived.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Sent {
    cancel: bool,
    client_id: u64,
    side: Side,
    /// `None` for a market order.
    price: Option<i64>,
    quantity: u64,
}

/// What an agent knows of its session.
#[allow(dead_code)] // The first commit of PR-69 has the cases and the signatures; the code follows.
#[derive(Clone, Debug)]
pub struct Session {
    port: PortId,
    info: Option<InstrumentInfo>,
    data: Option<MarketData>,
    next_client_id: u64,
    position: i64,
    sent: Vec<Sent>,
    resting: Vec<Resting>,
    not_sent: u64,
}

impl Session {
    /// A session at its start, on the agent's one port.
    pub fn new(port: PortId) -> Self {
        let _ = port;
        todo!("PR-69")
    }

    /// The port the agent sends through.
    pub fn port(&self) -> PortId {
        self.port
    }

    /// The instrument and the limits, once the venue has told them.
    pub fn info(&self) -> Option<&InstrumentInfo> {
        self.info.as_ref()
    }

    /// The last market data the agent was given.
    pub fn data(&self) -> Option<&MarketData> {
        self.data.as_ref()
    }

    /// Whether trading was halted as far as the agent has been told: the `instrument`'s status or
    /// the last market data's flag. The venue may have changed it since.
    pub fn halted(&self) -> bool {
        todo!("PR-69")
    }

    /// The position the agent's fills have brought it to: lots bought less lots sold.
    pub fn position(&self) -> i64 {
        self.position
    }

    /// The messages sent and not answered: what counts against `max-in-flight`.
    pub fn in_flight(&self) -> u64 {
        todo!("PR-69")
    }

    /// The `client-id` the next order will take: greater than every one sent, from 1.
    pub fn next_client_id(&self) -> u64 {
        self.next_client_id
    }

    /// How many messages of the agent were not sent so far, as the last `throttled` said.
    pub fn not_sent(&self) -> u64 {
        self.not_sent
    }

    /// The orders resting on the book, oldest first.
    pub fn resting(&self) -> &[Resting] {
        &self.resting
    }

    /// The lowest and the highest position the agent could reach if everything it has resting or
    /// in flight filled whole (RFC 016 rule 7): the position less the lots it sells, and plus the
    /// lots it buys.
    pub fn worst_position(&self) -> (i64, i64) {
        todo!("PR-69")
    }

    /// Whether the venue would take the message, by the venue's checks in the venue's order
    /// (RFC 016 rule 4) after the throttle's: `Ok` or the reason. A cancel is for an order the
    /// reports say rests and is not being cancelled; one still on its way is `order-unknown`
    /// here, since it may yet be refused.
    pub fn would_send(&self, request: &Outgoing) -> Result<(), WouldRefuse> {
        let _ = request;
        todo!("PR-69")
    }

    /// Take a message of the venue into account: reports end the flight of what they answer,
    /// fills move the position, a `throttled` notice takes what was lost out of the flight.
    pub fn observe(&mut self, message: &VenueMessage) {
        let _ = message;
        todo!("PR-69")
    }

    /// Book an order the check allows, with the next `client-id`, and give it back to be sent
    /// ([`Self::send_order`] does both). A refused order takes no `client-id`.
    pub fn order(
        &mut self,
        side: Side,
        kind: OrderKind,
        quantity: u64,
    ) -> Result<Order, WouldRefuse> {
        let _ = (side, kind, quantity);
        todo!("PR-69")
    }

    /// Book a cancel of a resting order the check allows.
    pub fn cancel(&mut self, client_id: u64) -> Result<Cancel, WouldRefuse> {
        let _ = client_id;
        todo!("PR-69")
    }

    /// Book an order without the check, for an agent that means to break a limit.
    pub fn order_unchecked(&mut self, side: Side, kind: OrderKind, quantity: u64) -> Order {
        let _ = (side, kind, quantity);
        todo!("PR-69")
    }

    /// Book a cancel without the check.
    pub fn cancel_unchecked(&mut self, client_id: u64) -> Cancel {
        let _ = client_id;
        todo!("PR-69")
    }

    /// Check, book and send an order; the `client-id` it took.
    pub fn send_order(
        &mut self,
        side: Side,
        kind: OrderKind,
        quantity: u64,
    ) -> Result<u64, WouldRefuse> {
        let order = self.order(side, kind, quantity)?;
        order.send(self.port);
        Ok(order.client_id)
    }

    /// Check, book and send a cancel.
    pub fn send_cancel(&mut self, client_id: u64) -> Result<(), WouldRefuse> {
        self.cancel(client_id)?.send(self.port);
        Ok(())
    }

    /// Book and send an order without the check; the `client-id` it took.
    pub fn send_order_unchecked(&mut self, side: Side, kind: OrderKind, quantity: u64) -> u64 {
        let order = self.order_unchecked(side, kind, quantity);
        order.send(self.port);
        order.client_id
    }

    /// Book and send a cancel without the check.
    pub fn send_cancel_unchecked(&mut self, client_id: u64) {
        self.cancel_unchecked(client_id).send(self.port);
    }
}
