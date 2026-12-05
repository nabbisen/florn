//! The venue's book, accounts and matching (RFC 016 rules 4 to 8 and 11): a message that arrives
//! on a session goes in, and what the venue says and reports comes out, in order. It holds no
//! clock and draws nothing.
//!
//! **The matching is not written yet**: this is what the hand-worked cases of RFC 016 section 10
//! are written against.

use std::collections::BTreeMap;

use crate::SessionLimits;
use crate::wire::{FromVenue, Level, Side};

#[cfg(test)]
mod tests;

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

/// A checked step failed: a defect of the Host, which no scenario reaches (RFC 016 rule 11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arithmetic {
    pub operation: &'static str,
}

/// A resting order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resting {
    pub session: u32,
    pub client_id: u64,
    pub remaining: u64,
}

/// A session's account.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Account {
    /// Lots, signed.
    pub position: i64,
    /// Price steps times lots, signed.
    pub cash: i64,
}

/// The venue of the one instrument.
pub struct Venue {
    accounts: BTreeMap<u32, Account>,
}

impl Venue {
    /// An open venue with an empty book. Each session is its connection's identity, its owner's
    /// actor identity and its limits.
    pub fn new(
        _instrument: u32,
        _min_price: i64,
        _max_price: i64,
        sessions: impl IntoIterator<Item = (u32, u32, SessionLimits)>,
    ) -> Self {
        let accounts = sessions
            .into_iter()
            .map(|(session, _, _)| (session, Account::default()))
            .collect();
        Self { accounts }
    }

    /// A message that arrived on a session.
    pub fn arrival(&mut self, _session: u32, _payload: &[u8]) -> Result<Vec<Out>, Arithmetic> {
        Ok(Vec::new())
    }

    pub fn set_halted(&mut self, _halted: bool) {}

    /// Mark a session's owner faulted: its resting orders are never filled again (rule 9).
    pub fn set_faulted(&mut self, _session: u32) {}

    /// The resting orders of a side with their prices, in the order they would be met.
    pub fn orders(&self, _side: Side) -> Vec<(i64, Resting)> {
        Vec::new()
    }

    pub fn account(&self, session: u32) -> Option<&Account> {
        self.accounts.get(&session)
    }

    /// The last trade; none before the first.
    pub fn last(&self) -> Option<Level> {
        None
    }

    #[cfg(test)]
    fn account_mut(&mut self, session: u32) -> &mut Account {
        self.accounts.get_mut(&session).expect("a session")
    }
}
