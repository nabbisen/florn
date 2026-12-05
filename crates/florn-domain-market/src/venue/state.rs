//! The venue's part of the market's checkpoint (RFC 016 rule 16; RFC 015 rule 20): the trading
//! state, the last trade, both sides of the book level by level with each queue in order, and
//! each account's position, cash, last `client-id` and faulted mark. An account's resting orders
//! and its resting quantities are read from the book, so that the two cannot disagree.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use florn_model::canonical::{Decoder, Encoder};

use super::{CASH_RANGE, Levels, Resting, Venue};
use crate::wire::{Level, Side};

#[cfg(test)]
mod tests;

/// A byte that is a flag: 0 or 1, nothing else.
pub(crate) fn flag(d: &mut Decoder<'_>) -> Option<bool> {
    match d.u8()? {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

pub(crate) fn write_level(e: &mut Encoder, level: &Level) {
    e.i64(level.price);
    e.u64(level.quantity);
}

pub(crate) fn read_level(d: &mut Decoder<'_>) -> Option<Level> {
    Some(Level {
        price: d.i64()?,
        quantity: d.u64()?,
    })
}

/// One account as a checkpoint holds it.
struct AccountState {
    session: u32,
    position: i64,
    cash: i64,
    last_client_id: u64,
    faulted: bool,
}

/// What a checkpoint holds of the venue, read and not yet checked against the scenario.
pub(crate) struct VenueState {
    halted: bool,
    last: Option<Level>,
    bids: Vec<(i64, Vec<Resting>)>,
    asks: Vec<(i64, Vec<Resting>)>,
    accounts: Vec<AccountState>,
}

impl Venue {
    pub(crate) fn write(&self, e: &mut Encoder) {
        e.u8(u8::from(self.halted));
        e.option(self.last, |e, level| write_level(e, &level));
        for levels in [&self.bids, &self.asks] {
            e.u32(levels.len() as u32);
            for (price, queue) in levels {
                e.i64(*price);
                e.u32(queue.len() as u32);
                for o in queue {
                    e.u32(o.session);
                    e.u64(o.client_id);
                    e.u64(o.remaining);
                }
            }
        }
        e.u32(self.accounts.len() as u32);
        for (session, a) in &self.accounts {
            e.u32(*session);
            e.i64(a.position);
            e.i64(a.cash);
            e.u64(a.last_client_id);
            e.u8(u8::from(a.faulted));
        }
    }

    /// Whether the state is one of this venue's, which has these accounts with these limits: it
    /// is what the venue could have come to by the rules of RFC 016, so a restore of it cannot
    /// carry the matching engine where its checks do not hold.
    pub(crate) fn accepts(&self, s: &VenueState) -> bool {
        let same = s.accounts.len() == self.accounts.len()
            && s.accounts
                .iter()
                .zip(&self.accounts)
                .all(|(state, (session, _))| state.session == *session);
        if !same {
            return false;
        }
        let account = |session: u32| s.accounts.iter().find(|a| a.session == session);
        let mut seen = BTreeSet::new();
        let mut resting: BTreeMap<u32, (u64, u64, usize)> = BTreeMap::new();
        for (side, levels) in [(Side::Buy, &s.bids), (Side::Sell, &s.asks)] {
            let mut before = None;
            for (price, queue) in levels {
                let ordered = before.is_none_or(|b| b < *price);
                before = Some(*price);
                if !ordered
                    || !(self.min_price..=self.max_price).contains(price)
                    || queue.is_empty()
                {
                    return false;
                }
                for o in queue {
                    let (Some(state), Some(held)) =
                        (account(o.session), self.accounts.get(&o.session))
                    else {
                        return false;
                    };
                    let known = (1..=state.last_client_id).contains(&o.client_id);
                    let size = (1..=u64::from(held.limits.max_order)).contains(&o.remaining);
                    if !known || !size || !seen.insert((o.session, o.client_id)) {
                        return false;
                    }
                    let r = resting.entry(o.session).or_default();
                    match side {
                        Side::Buy => r.0 = r.0.saturating_add(o.remaining),
                        Side::Sell => r.1 = r.1.saturating_add(o.remaining),
                    }
                    r.2 += 1;
                }
            }
        }
        // A book that has been matched is never crossed.
        if let (Some((bid, _)), Some((ask, _))) = (s.bids.last(), s.asks.first())
            && bid >= ask
        {
            return false;
        }
        if s.last.is_some_and(|l| {
            !(self.min_price..=self.max_price).contains(&l.price) || l.quantity == 0
        }) {
            return false;
        }
        let max = i128::from(self.max_price);
        s.accounts.iter().all(|state| {
            let Some(held) = self.accounts.get(&state.session) else {
                return false;
            };
            let (buying, selling, orders) =
                resting.get(&state.session).copied().unwrap_or_default();
            let (position, cash) = (i128::from(state.position), i128::from(state.cash));
            let max_position = i128::from(held.limits.max_position);
            orders <= held.limits.max_resting as usize
                && position.abs() <= max_position
                && position + i128::from(buying) <= max_position
                && i128::from(selling) - position <= max_position
                && cash.abs() <= CASH_RANGE
                && cash - max * i128::from(buying) >= -CASH_RANGE
                && cash + max * i128::from(selling) <= CASH_RANGE
        })
    }

    /// The state taken: only after `accepts` has said yes.
    pub(crate) fn apply(&mut self, s: VenueState) {
        self.halted = s.halted;
        self.last = s.last;
        let build = |levels: Vec<(i64, Vec<Resting>)>| -> Levels {
            levels
                .into_iter()
                .map(|(price, queue)| (price, VecDeque::from(queue)))
                .collect()
        };
        self.bids = build(s.bids);
        self.asks = build(s.asks);
        for state in s.accounts {
            if let Some(a) = self.accounts.get_mut(&state.session) {
                a.position = state.position;
                a.cash = state.cash;
                a.last_client_id = state.last_client_id;
                a.faulted = state.faulted;
                a.orders.clear();
                a.buying = 0;
                a.selling = 0;
            }
        }
        for (side, levels) in [(Side::Buy, &self.bids), (Side::Sell, &self.asks)] {
            for (price, queue) in levels {
                for o in queue {
                    if let Some(a) = self.accounts.get_mut(&o.session) {
                        a.orders.insert(o.client_id, (side, *price));
                        *a.resting_mut(side) += o.remaining;
                    }
                }
            }
        }
    }
}

impl VenueState {
    /// Whether the account of a session is marked faulted.
    pub(crate) fn faulted(&self, session: u32) -> bool {
        self.accounts
            .iter()
            .any(|a| a.session == session && a.faulted)
    }

    /// What `Venue::write` wrote. A count is held to the bytes that are left for it.
    pub(crate) fn read(d: &mut Decoder<'_>) -> Option<Self> {
        let halted = flag(d)?;
        let last = d.option(read_level)?;
        let mut sides = Vec::new();
        for _ in 0..2 {
            let n = d.u32()? as usize;
            if n > d.remaining() / 12 {
                return None;
            }
            let mut levels = Vec::with_capacity(n);
            for _ in 0..n {
                let price = d.i64()?;
                let count = d.u32()? as usize;
                if count > d.remaining() / 20 {
                    return None;
                }
                let mut queue = Vec::with_capacity(count);
                for _ in 0..count {
                    queue.push(Resting {
                        session: d.u32()?,
                        client_id: d.u64()?,
                        remaining: d.u64()?,
                    });
                }
                levels.push((price, queue));
            }
            sides.push(levels);
        }
        let asks = sides.pop()?;
        let bids = sides.pop()?;
        let accounts = d.list(|d| {
            Some(AccountState {
                session: d.u32()?,
                position: d.i64()?,
                cash: d.i64()?,
                last_client_id: d.u64()?,
                faulted: flag(d)?,
            })
        })?;
        Some(Self {
            halted,
            last,
            bids,
            asks,
            accounts,
        })
    }
}
