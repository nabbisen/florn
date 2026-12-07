//! The venue's book, accounts and matching (RFC 016 rules 4 to 9 and 11): a message that arrives
//! on a session goes in, and what the venue says and reports comes out, in order. It holds no
//! clock and draws nothing; latency, the throttle, publication, the notices and the bars are
//! around it, in the domain's `live` state.
//!
//! Every value is an integer. Rule 11's bounds make every sum fit: a price is at most 2²⁴ − 1
//! price steps, a position and an order at most 2³² − 1 lots, and no order is taken whose worst
//! case would carry a session's cash past ±2⁶². Products are made in 128 bits and converted
//! back with a check; a check that fails is the Host's defect ([`Arithmetic`]).

use std::collections::{BTreeMap, VecDeque};

use florn_control::{Code, Ends, Notification, Scope, Severity, Value};

use crate::SessionLimits;
use crate::wire::{
    Cancellation, FromVenue, Level, Liquidity, Rejection, Request, Side, ToVenue, decode_to_venue,
};

mod state;
#[cfg(test)]
mod tests;

pub(crate) use state::{VenueState, flag, read_level, write_level};

/// The furthest a session's cash may be able to go from zero (rule 11).
const CASH_RANGE: i128 = 1 << 62;

/// One execution, as the `trade` report says it (RFC 015 rule 8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trade {
    /// Price steps.
    pub price: i64,
    pub quantity: u64,
    /// The buyer's and the seller's actor identities.
    pub buyer: u32,
    pub seller: u32,
    /// The incoming order's side.
    pub aggressor: Side,
}

/// What an arrival makes the venue do, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Out {
    /// A message to a session's owner.
    Send { session: u32, message: FromVenue },
    /// A `trade` report.
    Trade(Trade),
}

/// A checked step failed: a defect of the Host, which no scenario reaches (rule 11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arithmetic {
    /// `execution-value`, `cash` or `position`.
    pub operation: &'static str,
}

impl Arithmetic {
    /// `market.arithmetic`, which ends the run with `host-fault`.
    pub fn notification(self) -> Notification {
        Notification::new(
            Code::MarketArithmetic.as_str(),
            Severity::Error,
            Scope::run(),
            Ends::Run,
        )
        .with("operation", Value::Text(self.operation.into()))
    }
}

/// A resting order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resting {
    pub session: u32,
    pub client_id: u64,
    pub remaining: u64,
}

/// A session's account (rule 1).
#[derive(Clone, Debug)]
pub struct Account {
    /// Lots, signed.
    pub position: i64,
    /// Price steps times lots, signed.
    pub cash: i64,
    /// The owner's actor identity.
    owner: u32,
    limits: SessionLimits,
    /// The resting orders' side and price, by `client-id`.
    orders: BTreeMap<u64, (Side, i64)>,
    /// The resting quantity of each side.
    buying: u64,
    selling: u64,
    /// The last `client-id` ordered with.
    last_client_id: u64,
    faulted: bool,
    /// A flow's session (RFC 016 rule 8): its orders may trade with one another.
    flow: bool,
}

impl Account {
    /// The resting quantity of a side.
    pub fn resting(&self, side: Side) -> u64 {
        match side {
            Side::Buy => self.buying,
            Side::Sell => self.selling,
        }
    }

    /// How many orders rest.
    pub fn resting_orders(&self) -> usize {
        self.orders.len()
    }

    /// The last `client-id` an order of the session arrived with, whether it was taken or not:
    /// an order sent with a higher one has not arrived yet.
    pub fn last_client_id(&self) -> u64 {
        self.last_client_id
    }

    fn resting_mut(&mut self, side: Side) -> &mut u64 {
        match side {
            Side::Buy => &mut self.buying,
            Side::Sell => &mut self.selling,
        }
    }
}

/// The market data of rule 4: the best bid and ask with the quantity at each, the last trade and
/// whether trading is halted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Data {
    pub bid: Option<Level>,
    pub ask: Option<Level>,
    pub last: Option<Level>,
    pub halted: bool,
}

/// One price of a side with all that rests there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Depth {
    pub price: i64,
    pub quantity: u64,
    pub orders: u64,
}

/// One side of the book: each price's orders in arrival order.
type Levels = BTreeMap<i64, VecDeque<Resting>>;

/// An order that has passed rule 4's checks.
struct Incoming {
    session: u32,
    client_id: u64,
    side: Side,
    /// `None` for a market order.
    limit: Option<i64>,
    remaining: u64,
}

/// The venue of the one instrument.
#[derive(Clone, Debug)]
pub struct Venue {
    instrument: u32,
    min_price: i64,
    max_price: i64,
    halted: bool,
    bids: Levels,
    asks: Levels,
    last: Option<Level>,
    accounts: BTreeMap<u32, Account>,
    /// The fault-injection switch of the domain crate's tests (RFC 015 rule 19): the operation
    /// whose check is made to fail. Only the crate's tests set it.
    pub(crate) fail: Option<&'static str>,
}

impl Venue {
    /// An open venue with an empty book. Each session is its connection's identity, its owner's
    /// actor identity and its limits.
    pub fn new(
        instrument: u32,
        min_price: i64,
        max_price: i64,
        sessions: impl IntoIterator<Item = (u32, u32, SessionLimits)>,
    ) -> Self {
        let accounts: BTreeMap<u32, Account> = sessions
            .into_iter()
            .map(|(session, owner, limits)| {
                // Rule 11.1: what validation's two maxima give.
                debug_assert!(
                    [limits.max_position, limits.max_order]
                        .iter()
                        .all(|lots| i128::from(max_price) * i128::from(*lots) <= 1 << 61),
                );
                let account = Account {
                    position: 0,
                    cash: 0,
                    owner,
                    limits,
                    orders: BTreeMap::new(),
                    buying: 0,
                    selling: 0,
                    last_client_id: 0,
                    faulted: false,
                    flow: false,
                };
                (session, account)
            })
            .collect();
        Self {
            instrument,
            min_price,
            max_price,
            halted: false,
            bids: Levels::new(),
            asks: Levels::new(),
            last: None,
            accounts,
            fail: None,
        }
    }

    /// Mark a session as a flow's: self-trade prevention (decision D3) is for an agent's session
    /// (rule 8). It is a property of the scenario, not of the state a checkpoint holds.
    pub fn set_flow(&mut self, session: u32) {
        if let Some(a) = self.accounts.get_mut(&session) {
            a.flow = true;
        }
    }

    /// Whether a session is a flow's.
    fn is_flow(&self, session: u32) -> bool {
        self.accounts.get(&session).is_some_and(|a| a.flow)
    }

    pub fn halted(&self) -> bool {
        self.halted
    }

    /// The lowest and the highest price.
    pub fn bounds(&self) -> (i64, i64) {
        (self.min_price, self.max_price)
    }

    /// The limit that would refuse an order of `quantity` lots on `side` from a session, were
    /// `pending` lots (buying, selling) of its orders not yet arrived to rest as well: rule 7's
    /// position and rule 11's cash, which a flow checks before it sends (rule 10).
    pub fn foresee(
        &self,
        session: u32,
        side: Side,
        quantity: u64,
        pending: (u64, u64),
    ) -> Option<Rejection> {
        let account = self.accounts.get(&session)?;
        limits_refuse(account, self.max_price, side, quantity, pending)
    }

    pub fn set_halted(&mut self, halted: bool) {
        self.halted = halted;
    }

    /// Mark a session's owner faulted: its resting orders are never filled again (rule 9).
    pub fn set_faulted(&mut self, session: u32) {
        if let Some(a) = self.accounts.get_mut(&session) {
            a.faulted = true;
        }
    }

    /// The resting orders of a side with their prices, in the order they would be met.
    pub fn orders(&self, side: Side) -> Vec<(i64, Resting)> {
        fn of<'a>(
            levels: impl Iterator<Item = (&'a i64, &'a VecDeque<Resting>)>,
        ) -> Vec<(i64, Resting)> {
            levels
                .flat_map(|(price, queue)| queue.iter().map(|o| (*price, *o)))
                .collect()
        }
        match side {
            Side::Buy => of(self.bids.iter().rev()),
            Side::Sell => of(self.asks.iter()),
        }
    }

    /// A side's levels from the best price: bids from the highest, asks from the lowest.
    pub fn depth(&self, side: Side) -> Vec<Depth> {
        let level = |(price, queue): (&i64, &VecDeque<Resting>)| Depth {
            price: *price,
            // Bounded by the sessions' position limits, which 64 bits hold many times over.
            quantity: queue.iter().map(|o| o.remaining).sum(),
            orders: queue.len() as u64,
        };
        match side {
            Side::Buy => self.bids.iter().rev().map(level).collect(),
            Side::Sell => self.asks.iter().map(level).collect(),
        }
    }

    /// The market data as the book stands.
    pub fn data(&self) -> Data {
        let best = |found: Option<(&i64, &VecDeque<Resting>)>| {
            found.map(|(price, queue)| Level {
                price: *price,
                quantity: queue.iter().map(|o| o.remaining).sum(),
            })
        };
        Data {
            bid: best(self.bids.last_key_value()),
            ask: best(self.asks.first_key_value()),
            last: self.last,
            halted: self.halted,
        }
    }

    /// Cancel what a faulted owner still has resting, by `client-id` (rule 9).
    pub fn cancel_faulted(&mut self, session: u32) -> Vec<Out> {
        let orders: Vec<(u64, (Side, i64))> = match self.accounts.get(&session) {
            Some(a) if a.faulted => a.orders.iter().map(|(id, at)| (*id, *at)).collect(),
            _ => Vec::new(),
        };
        orders
            .into_iter()
            .filter_map(|(client_id, (side, price))| {
                let order = self.remove(side, price, session, client_id)?;
                Some(self.cancelled(session, client_id, order.remaining, Cancellation::Faulted))
            })
            .collect()
    }

    pub fn account(&self, session: u32) -> Option<&Account> {
        self.accounts.get(&session)
    }

    /// The last trade; none before the first.
    pub fn last(&self) -> Option<Level> {
        self.last
    }

    /// A message that arrived on a session (rule 4). A session the venue does not have is
    /// answered by nothing.
    pub fn arrival(&mut self, session: u32, payload: &[u8]) -> Result<Vec<Out>, Arithmetic> {
        let Some(account) = self.accounts.get_mut(&session) else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        // Nothing of a faulted session trades after its fault (rule 4): an order that arrives is
        // cancelled with no check, and nothing else draws an answer.
        if account.faulted {
            if let Ok(ToVenue::Order {
                client_id,
                quantity,
                ..
            }) = decode_to_venue(payload)
            {
                out.push(self.cancelled(session, client_id, quantity, Cancellation::Faulted));
            }
            return Ok(out);
        }
        match decode_to_venue(payload) {
            Err(m) => {
                // A malformed order's readable id is used up too; a cancel's names an order.
                if m.request == Request::Order {
                    account.last_client_id = account.last_client_id.max(m.client_id);
                }
                out.push(self.rejected(session, m.client_id, m.request, Rejection::Malformed));
            }
            Ok(ToVenue::Order {
                instrument,
                client_id,
                side,
                price,
                quantity,
            }) => {
                let order = Incoming {
                    session,
                    client_id,
                    side,
                    limit: price,
                    remaining: quantity,
                };
                match self.check(instrument, &order) {
                    Err(reason) => {
                        out.push(self.rejected(session, client_id, Request::Order, reason));
                    }
                    Ok(()) => self.take(order, &mut out)?,
                }
            }
            Ok(ToVenue::Cancel {
                instrument,
                client_id,
            }) => out.push(self.cancel(session, instrument, client_id)),
        }
        Ok(out)
    }

    /// Rule 4's checks of an order, in its order; the first that fails rejects. The `client-id`
    /// is first, and one that passes it is used up, whatever follows.
    fn check(&mut self, instrument: u32, order: &Incoming) -> Result<(), Rejection> {
        let Some(account) = self.accounts.get_mut(&order.session) else {
            return Ok(());
        };
        if order.client_id <= account.last_client_id {
            return Err(Rejection::IdNotIncreasing);
        }
        account.last_client_id = order.client_id;
        let limits = account.limits;
        let quantity = order.remaining;
        if instrument != self.instrument {
            return Err(Rejection::InstrumentUnknown);
        }
        if self.halted {
            return Err(Rejection::Halted);
        }
        if quantity == 0 {
            return Err(Rejection::QuantityZero);
        }
        if quantity > u64::from(limits.max_order) {
            return Err(Rejection::SizeLimit);
        }
        if let Some(price) = order.limit {
            if !(self.min_price..=self.max_price).contains(&price) {
                return Err(Rejection::PriceRange);
            }
            if account.orders.len() >= limits.max_resting as usize {
                return Err(Rejection::RestingLimit);
            }
        }
        if let Some(reason) = limits_refuse(account, self.max_price, order.side, quantity, (0, 0)) {
            return Err(reason);
        }
        Ok(())
    }

    /// Match an order that passed the checks, then rest or cancel what is left (rule 8).
    fn take(&mut self, mut order: Incoming, out: &mut Vec<Out>) -> Result<(), Arithmetic> {
        let mut own = false;
        while order.remaining > 0 {
            let (against, best) = match order.side {
                Side::Buy => (Side::Sell, self.asks.first_key_value()),
                Side::Sell => (Side::Buy, self.bids.last_key_value()),
            };
            let Some((&price, queue)) = best else { break };
            let beyond = order.limit.is_some_and(|limit| match order.side {
                Side::Buy => price > limit,
                Side::Sell => price < limit,
            });
            let Some(&head) = queue.front() else { break };
            if beyond {
                break;
            }
            // A faulted owner's order is cancelled when it is met, never filled (rules 4, 9).
            if self.accounts.get(&head.session).is_some_and(|a| a.faulted) {
                self.remove(against, price, head.session, head.client_id);
                out.push(self.cancelled(
                    head.session,
                    head.client_id,
                    head.remaining,
                    Cancellation::Faulted,
                ));
                continue;
            }
            // Self-trades are prevented for an agent: matching stops at the session's own order.
            // A flow is the model of many owners, and its orders trade with one another (rule 8).
            if head.session == order.session && !self.is_flow(order.session) {
                own = true;
                break;
            }
            self.execute(&mut order, against, price, head, out)?;
        }
        if order.remaining == 0 {
            return Ok(());
        }
        let end = |reason| self.cancelled(order.session, order.client_id, order.remaining, reason);
        match order.limit {
            _ if own => out.push(end(Cancellation::SelfTrade)),
            None => out.push(end(Cancellation::NoLiquidity)),
            Some(price) => self.rest(&order, price, out),
        }
        Ok(())
    }

    /// One execution at the resting order's price, for the smaller of the two quantities.
    fn execute(
        &mut self,
        order: &mut Incoming,
        against: Side,
        price: i64,
        head: Resting,
        out: &mut Vec<Out>,
    ) -> Result<(), Arithmetic> {
        let quantity = order.remaining.min(head.remaining);
        let value = self.checked(
            "execution-value",
            i64::try_from(i128::from(price) * i128::from(quantity)).ok(),
        )?;
        let (buyer, seller) = match order.side {
            Side::Buy => (order.session, head.session),
            Side::Sell => (head.session, order.session),
        };
        let (Some(b), Some(s)) = (self.accounts.get(&buyer), self.accounts.get(&seller)) else {
            return Ok(());
        };
        let (buyer_owner, seller_owner) = (b.owner, s.owner);
        // A flow's execution with its own order: the same session buys and sells, so its cash and
        // position move by zero (rule 10); nothing is computed, and nothing can overflow.
        if buyer != seller {
            let bought = (
                self.checked("position", b.position.checked_add_unsigned(quantity))?,
                self.checked("cash", b.cash.checked_sub(value))?,
            );
            let sold = (
                self.checked("position", s.position.checked_sub_unsigned(quantity))?,
                self.checked("cash", s.cash.checked_add(value))?,
            );
            for (session, (position, cash)) in [(buyer, bought), (seller, sold)] {
                if let Some(a) = self.accounts.get_mut(&session) {
                    a.position = position;
                    a.cash = cash;
                }
            }
        }
        order.remaining -= quantity;
        let left = head.remaining - quantity;
        self.fill(against, price, head, quantity);
        self.last = Some(Level { price, quantity });
        for (session, client_id, remaining, liquidity) in [
            (head.session, head.client_id, left, Liquidity::Resting),
            (
                order.session,
                order.client_id,
                order.remaining,
                Liquidity::Incoming,
            ),
        ] {
            out.push(Out::Send {
                session,
                message: FromVenue::Filled {
                    instrument: self.instrument,
                    client_id,
                    price,
                    quantity,
                    remaining,
                    liquidity,
                },
            });
        }
        out.push(Out::Trade(Trade {
            price,
            quantity,
            buyer: buyer_owner,
            seller: seller_owner,
            aggressor: order.side,
        }));
        Ok(())
    }

    /// Take `quantity` off the first order of a level; an order with nothing left leaves.
    fn fill(&mut self, side: Side, price: i64, head: Resting, quantity: u64) {
        if quantity == head.remaining {
            self.remove(side, price, head.session, head.client_id);
            return;
        }
        let levels = match side {
            Side::Buy => &mut self.bids,
            Side::Sell => &mut self.asks,
        };
        if let Some(first) = levels.get_mut(&price).and_then(VecDeque::front_mut) {
            first.remaining -= quantity;
        }
        if let Some(a) = self.accounts.get_mut(&head.session) {
            *a.resting_mut(side) -= quantity;
        }
    }

    /// A resting order off the book and out of its account.
    fn remove(&mut self, side: Side, price: i64, session: u32, client_id: u64) -> Option<Resting> {
        let levels = match side {
            Side::Buy => &mut self.bids,
            Side::Sell => &mut self.asks,
        };
        let queue = levels.get_mut(&price)?;
        let at = queue
            .iter()
            .position(|o| o.session == session && o.client_id == client_id)?;
        let order = queue.remove(at)?;
        if queue.is_empty() {
            levels.remove(&price);
        }
        if let Some(a) = self.accounts.get_mut(&session) {
            a.orders.remove(&client_id);
            *a.resting_mut(side) -= order.remaining;
        }
        Some(order)
    }

    /// What is left of a limit order rests behind the orders already at its price.
    fn rest(&mut self, order: &Incoming, price: i64, out: &mut Vec<Out>) {
        let levels = match order.side {
            Side::Buy => &mut self.bids,
            Side::Sell => &mut self.asks,
        };
        levels.entry(price).or_default().push_back(Resting {
            session: order.session,
            client_id: order.client_id,
            remaining: order.remaining,
        });
        if let Some(a) = self.accounts.get_mut(&order.session) {
            a.orders.insert(order.client_id, (order.side, price));
            *a.resting_mut(order.side) += order.remaining;
        }
        out.push(Out::Send {
            session: order.session,
            message: FromVenue::Rested {
                instrument: self.instrument,
                client_id: order.client_id,
                quantity: order.remaining,
            },
        });
    }

    /// A cancel, handled while halted too (rule 4): the instrument, then the session's order.
    fn cancel(&mut self, session: u32, instrument: u32, client_id: u64) -> Out {
        let refused = |reason| self.rejected(session, client_id, Request::Cancel, reason);
        if instrument != self.instrument {
            return refused(Rejection::InstrumentUnknown);
        }
        let found = self
            .accounts
            .get(&session)
            .and_then(|a| a.orders.get(&client_id))
            .copied();
        let Some(order) =
            found.and_then(|(side, price)| self.remove(side, price, session, client_id))
        else {
            return self.rejected(session, client_id, Request::Cancel, Rejection::OrderUnknown);
        };
        self.cancelled(session, client_id, order.remaining, Cancellation::Requested)
    }

    fn rejected(&self, session: u32, client_id: u64, request: Request, reason: Rejection) -> Out {
        Out::Send {
            session,
            message: FromVenue::Rejected {
                instrument: self.instrument,
                client_id,
                request,
                reason,
            },
        }
    }

    fn cancelled(&self, session: u32, client_id: u64, quantity: u64, reason: Cancellation) -> Out {
        Out::Send {
            session,
            message: FromVenue::Cancelled {
                instrument: self.instrument,
                client_id,
                quantity,
                reason,
            },
        }
    }

    /// The conversion back from rule 11's arithmetic; a failure names the operation.
    fn checked<T>(&self, operation: &'static str, value: Option<T>) -> Result<T, Arithmetic> {
        if self.fail == Some(operation) {
            return Err(Arithmetic { operation });
        }
        value.ok_or(Arithmetic { operation })
    }
}

/// Rule 7's position limit and rule 11's two worst cases of cash, for an order of `quantity` lots
/// on `side`, as if every order resting on the account, `extra` lots more (buying, selling) and
/// this one, filled.
fn limits_refuse(
    account: &Account,
    max_price: i64,
    side: Side,
    quantity: u64,
    extra: (u64, u64),
) -> Option<Rejection> {
    let on = |s: Side| {
        let more = if s == Side::Buy { extra.0 } else { extra.1 };
        i128::from(account.resting(s)) + i128::from(more)
    };
    let position = i128::from(account.position);
    let after = on(side) + i128::from(quantity);
    let furthest = match side {
        Side::Buy => position + after,
        Side::Sell => -(position - after),
    };
    if furthest > i128::from(account.limits.max_position) {
        return Some(Rejection::PositionLimit);
    }
    // Rule 11.2: the two worst cases, with this order counted among the resting.
    let counted = |s: Side| on(s) + if side == s { i128::from(quantity) } else { 0 };
    let cash = i128::from(account.cash);
    let max = i128::from(max_price);
    if cash - max * counted(Side::Buy) < -CASH_RANGE
        || cash + max * counted(Side::Sell) > CASH_RANGE
    {
        return Some(Rejection::CashRange);
    }
    None
}
