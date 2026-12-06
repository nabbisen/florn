//! The session's book-keeping (RFC 015 rule 13): what an agent knows of its own session, kept
//! from the venue's reports, and a check before sending that answers with the reason the venue
//! would give, so that the safe path is the easy one.
//!
//! **The check can be overtaken.** A message takes the session's latency each way (RFC 016
//! rule 2), so the venue may halt, fill or cancel something while an order is on its way: the
//! agent's picture is the venue's of one latency ago, and a message the check let through may
//! still be refused. The check is exact about what the agent has itself sent and been told, and
//! cautious about the rest: an order in flight is counted as if it will rest and fill whole.
//! The cash range (RFC 016 rule 11) is checked as the venue checks it, from the cash the fills
//! bring (each carries its price and quantity; a session starts with none).

use alloc::vec::Vec;

use crate::{
    Cancel, Cancellation, Filled, InstrumentInfo, MarketData, Order, OrderKind, PortId, Rejection,
    Request, Side, Status, Throttled, VenueMessage,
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

/// The most messages the session remembers as sent and not answered. `max-in-flight` is at most
/// 1,000 (RFC 015 rule 3), and the check answers `in-flight` at this many whatever the venue
/// said, so a send the check let through is always remembered. An agent that sends without the
/// check and floods is remembered up to here and no further, so that its memory is bounded: past
/// it a send takes its `client-id` and is not remembered. What is forgotten is the newest of
/// more than 4,096 sends not answered, which the venue, letting 1,000 at most be in flight,
/// loses to the throttle; the notice that names them clears what the library remembers of the
/// run.
const REMEMBERED: usize = 4_096;

/// RFC 016 rule 11's range of a session's cash: plus or minus 2^62.
const CASH_RANGE: i128 = 1 << 62;

/// What an agent knows of its session.
#[derive(Clone, Debug)]
pub struct Session {
    port: PortId,
    info: Option<InstrumentInfo>,
    data: Option<MarketData>,
    next_client_id: u64,
    position: i64,
    cash: i128,
    sent: Vec<Sent>,
    /// A send was not remembered, past the bound, and the run of it is not told yet.
    forgot: bool,
    resting: Vec<Resting>,
    not_sent: u64,
}

impl Session {
    /// A session at its start, on the agent's one port.
    pub fn new(port: PortId) -> Self {
        Self {
            port,
            info: None,
            data: None,
            next_client_id: 1,
            position: 0,
            cash: 0,
            sent: Vec::new(),
            forgot: false,
            resting: Vec::new(),
            not_sent: 0,
        }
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
        match (&self.data, &self.info) {
            (Some(data), _) => data.halted,
            (None, Some(info)) => info.status == Status::Halted,
            (None, None) => false,
        }
    }

    /// The position the agent's fills have brought it to: lots bought less lots sold.
    pub fn position(&self) -> i64 {
        self.position
    }

    /// The cash the agent's fills have brought it to, in money's smallest unit (price steps times
    /// lots): what it received for what it sold less what it paid for what it bought.
    pub fn cash(&self) -> i128 {
        self.cash
    }

    /// The messages sent and not answered: what counts against `max-in-flight`.
    pub fn in_flight(&self) -> u64 {
        self.sent.len() as u64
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
        let (buying, selling) = self.pending();
        (
            self.position.saturating_sub_unsigned(selling),
            self.position.saturating_add_unsigned(buying),
        )
    }

    /// The lots that could still be bought and sold: resting, and on their way.
    fn pending(&self) -> (u64, u64) {
        let resting = self.resting.iter().map(|r| (r.side, r.quantity));
        let flying = self
            .sent
            .iter()
            .filter(|m| !m.cancel)
            .map(|m| (m.side, m.quantity));
        let (mut buying, mut selling) = (0u64, 0u64);
        for (side, quantity) in resting.chain(flying) {
            let total = if side == Side::Buy {
                &mut buying
            } else {
                &mut selling
            };
            *total = total.saturating_add(quantity);
        }
        (buying, selling)
    }

    /// Whether the venue would take the message, by the venue's checks in the venue's order
    /// (RFC 016 rule 4) after the throttle's: `Ok` or the reason. A cancel is for an order the
    /// reports say rests and is not being cancelled; one still on its way is `order-unknown`
    /// here, since it may yet be refused.
    pub fn would_send(&self, request: &Outgoing) -> Result<(), WouldRefuse> {
        let info = self.info.as_ref().ok_or(WouldRefuse::NotTold)?;
        if self.in_flight() >= info.max_in_flight.min(REMEMBERED as u64) {
            return Err(WouldRefuse::InFlight);
        }
        let refuse = |r| Err(WouldRefuse::Rejection(r));
        match request {
            Outgoing::Order(order) => {
                if order.client_id < self.next_client_id {
                    return refuse(Rejection::IdNotIncreasing);
                }
                if order.instrument != info.instrument {
                    return refuse(Rejection::InstrumentUnknown);
                }
                if self.halted() {
                    return refuse(Rejection::Halted);
                }
                if order.quantity == 0 {
                    return refuse(Rejection::QuantityZero);
                }
                if order.quantity > info.max_order {
                    return refuse(Rejection::SizeLimit);
                }
                if let OrderKind::Limit(price) = order.kind {
                    if price < info.min_price || price > info.max_price {
                        return refuse(Rejection::PriceRange);
                    }
                    let flying = self
                        .sent
                        .iter()
                        .filter(|m| !m.cancel && m.price.is_some())
                        .count();
                    if (self.resting.len() + flying) as u64 >= info.max_resting {
                        return refuse(Rejection::RestingLimit);
                    }
                }
                let (buying, selling) = self.pending();
                let limit = i128::from(info.max_position);
                let quantity = i128::from(order.quantity);
                let reach = match order.side {
                    Side::Buy => i128::from(self.position) + i128::from(buying) + quantity,
                    Side::Sell => -(i128::from(self.position) - i128::from(selling) - quantity),
                };
                if reach > limit {
                    return refuse(Rejection::PositionLimit);
                }
                // Rule 11.2: the two worst cases of cash, with this order counted among the
                // resting, as the venue does.
                let counted = |side| {
                    let held = if side == Side::Buy { buying } else { selling };
                    i128::from(held) + if order.side == side { quantity } else { 0 }
                };
                let max = i128::from(info.max_price);
                if self.cash - max * counted(Side::Buy) < -CASH_RANGE
                    || self.cash + max * counted(Side::Sell) > CASH_RANGE
                {
                    return refuse(Rejection::CashRange);
                }
                Ok(())
            }
            Outgoing::Cancel(cancel) => {
                if cancel.instrument != info.instrument {
                    return refuse(Rejection::InstrumentUnknown);
                }
                match self
                    .resting
                    .iter()
                    .find(|r| r.client_id == cancel.client_id)
                {
                    Some(r) if !r.cancelling => Ok(()),
                    _ => refuse(Rejection::OrderUnknown),
                }
            }
        }
    }

    /// Take a message of the venue into account: reports end the flight of what they answer,
    /// fills move the position, a `throttled` notice takes what was lost out of the flight.
    pub fn observe(&mut self, message: &VenueMessage) {
        match *message {
            VenueMessage::Instrument(info) => self.info = Some(info),
            VenueMessage::MarketData(data) => self.data = Some(data),
            VenueMessage::Rejected(r) => match r.request {
                Request::Order => self.forget_sent(false, r.client_id),
                Request::Cancel => {
                    self.forget_sent(true, r.client_id);
                    self.set_cancelling(r.client_id, false);
                }
                Request::Unreadable => {}
            },
            VenueMessage::Rested(r) => {
                if let Some(at) = self.resting.iter().position(|h| h.client_id == r.client_id) {
                    self.resting[at].quantity = r.quantity;
                } else if let Some(sent) = self.take_sent(false, r.client_id)
                    && let Some(price) = sent.price
                {
                    self.resting.push(Resting {
                        client_id: r.client_id,
                        side: sent.side,
                        price,
                        quantity: r.quantity,
                        cancelling: false,
                    });
                }
            }
            VenueMessage::Filled(f) => self.fill(&f),
            VenueMessage::Cancelled(c) => {
                self.resting.retain(|h| h.client_id != c.client_id);
                self.forget_sent(false, c.client_id);
                if c.reason == Cancellation::Requested {
                    self.forget_sent(true, c.client_id);
                }
            }
            VenueMessage::Throttled(t) => self.lose(&t),
        }
    }

    /// An execution: the position moves, and what is left of the order is what rests.
    fn fill(&mut self, f: &Filled) {
        let side = if let Some(at) = self.resting.iter().position(|h| h.client_id == f.client_id) {
            self.resting[at].quantity = f.remaining;
            self.resting[at].side
        } else if let Some(sent) = self.take_sent(false, f.client_id) {
            // An incoming order that traded: what is left of a limit order rests (a `rested`
            // follows), and a market order's remainder is cancelled.
            if let (Some(price), true) = (sent.price, f.remaining > 0) {
                self.resting.push(Resting {
                    client_id: f.client_id,
                    side: sent.side,
                    price,
                    quantity: f.remaining,
                    cancelling: false,
                });
            }
            sent.side
        } else {
            return;
        };
        if f.remaining == 0 {
            self.resting.retain(|h| h.client_id != f.client_id);
        }
        let money = i128::from(f.price) * i128::from(f.quantity);
        (self.position, self.cash) = match side {
            Side::Buy => (
                self.position.saturating_add_unsigned(f.quantity),
                self.cash - money,
            ),
            Side::Sell => (
                self.position.saturating_sub_unsigned(f.quantity),
                self.cash + money,
            ),
        };
    }

    /// The run of sends a `throttled` notice names was not sent: the first send naming `first`
    /// and the one `dropped - 1` after it naming `last` (they are one unbroken run of the sends
    /// not answered yet, RFC 016 rule 3). A cancel that was not sent leaves its order as it was.
    fn lose(&mut self, t: &Throttled) {
        self.not_sent = t.total;
        let count = usize::try_from(t.dropped).unwrap_or(usize::MAX);
        let len = self.sent.len();
        // The run ends where `last` says, or past what is remembered: an unchecked flood is
        // remembered up to a bound and the run's end may be beyond it.
        let found = (0..len).find(|&i| {
            self.sent[i].client_id == t.first
                && count > 0
                && match i.checked_add(count) {
                    Some(end) if end <= len => self.sent[end - 1].client_id == t.last,
                    _ => self.forgot,
                }
        });
        let Some(start) = found else { return };
        let end = start.saturating_add(count).min(len);
        if start.saturating_add(count) > len {
            self.forgot = false;
        }
        for m in self.sent.drain(start..end).collect::<Vec<_>>() {
            if m.cancel {
                self.set_cancelling(m.client_id, false);
            }
        }
    }

    /// Take the first unanswered send of the kind that names `client_id`.
    fn take_sent(&mut self, cancel: bool, client_id: u64) -> Option<Sent> {
        let at = self
            .sent
            .iter()
            .position(|m| m.cancel == cancel && m.client_id == client_id)?;
        let taken = self.sent.remove(at);
        if self.sent.is_empty() {
            self.forgot = false;
        }
        Some(taken)
    }

    fn forget_sent(&mut self, cancel: bool, client_id: u64) {
        let _ = self.take_sent(cancel, client_id);
    }

    fn set_cancelling(&mut self, client_id: u64, on: bool) {
        if let Some(h) = self.resting.iter_mut().find(|h| h.client_id == client_id) {
            h.cancelling = on;
        }
    }

    /// Book an order the check allows, with the next `client-id`, and give it back to be sent
    /// ([`Self::send_order`] does both). A refused order takes no `client-id`.
    pub fn order(
        &mut self,
        side: Side,
        kind: OrderKind,
        quantity: u64,
    ) -> Result<Order, WouldRefuse> {
        let order = self.draft(side, kind, quantity);
        self.would_send(&Outgoing::Order(order))?;
        Ok(self.book_order(order))
    }

    /// Book a cancel of a resting order the check allows.
    pub fn cancel(&mut self, client_id: u64) -> Result<Cancel, WouldRefuse> {
        let cancel = self.draft_cancel(client_id);
        self.would_send(&Outgoing::Cancel(cancel))?;
        Ok(self.book_cancel(cancel))
    }

    /// Book an order without the check, for an agent that means to break a limit.
    pub fn order_unchecked(&mut self, side: Side, kind: OrderKind, quantity: u64) -> Order {
        let order = self.draft(side, kind, quantity);
        self.book_order(order)
    }

    /// Book a cancel without the check.
    pub fn cancel_unchecked(&mut self, client_id: u64) -> Cancel {
        let cancel = self.draft_cancel(client_id);
        self.book_cancel(cancel)
    }

    /// The order with the next `client-id`, not booked yet.
    fn draft(&self, side: Side, kind: OrderKind, quantity: u64) -> Order {
        Order {
            instrument: self.info.map_or(0, |i| i.instrument),
            client_id: self.next_client_id,
            side,
            kind,
            quantity,
        }
    }

    fn draft_cancel(&self, client_id: u64) -> Cancel {
        Cancel {
            instrument: self.info.map_or(0, |i| i.instrument),
            client_id,
        }
    }

    fn book_order(&mut self, order: Order) -> Order {
        self.next_client_id = order.client_id.saturating_add(1);
        if self.sent.len() >= REMEMBERED {
            self.forgot = true;
            return order;
        }
        self.sent.push(Sent {
            cancel: false,
            client_id: order.client_id,
            side: order.side,
            price: match order.kind {
                OrderKind::Limit(price) => Some(price),
                OrderKind::Market => None,
            },
            quantity: order.quantity,
        });
        order
    }

    fn book_cancel(&mut self, cancel: Cancel) -> Cancel {
        let side = self
            .resting
            .iter()
            .find(|r| r.client_id == cancel.client_id)
            .map_or(Side::Buy, |r| r.side);
        self.set_cancelling(cancel.client_id, true);
        if self.sent.len() >= REMEMBERED {
            self.forgot = true;
            return cancel;
        }
        self.sent.push(Sent {
            cancel: true,
            client_id: cancel.client_id,
            side,
            price: None,
            quantity: 0,
        });
        cancel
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
