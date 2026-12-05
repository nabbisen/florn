//! The throttle of one session (RFC 016 rule 3): the messages in flight to the venue, and what was
//! not sent, instant by instant, until each instant's notice is written.

use std::collections::BTreeMap;

use florn_kernel::Instant;

/// What one instant lost: how many, and the first and the last by `client-id`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Loss {
    pub count: u64,
    pub first: u64,
    pub last: u64,
}

/// What a loss is the first of.
pub(crate) struct Lost {
    pub first_of_instant: bool,
    pub first_of_run: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Traffic {
    in_flight: u32,
    not_sent: u64,
    /// The instant of the last loss: every later send of that instant is lost too.
    last_loss: Option<(u64, u32)>,
    /// The instants whose notice is not written yet.
    losses: BTreeMap<(u64, u32), Loss>,
}

impl Traffic {
    pub fn in_flight(&self) -> u32 {
        self.in_flight
    }

    /// How many messages were not sent so far in the run.
    pub fn not_sent(&self) -> u64 {
        self.not_sent
    }

    /// Whether a send at `now` is delivered; if it is, it is in flight.
    pub fn admit(&mut self, now: Instant, most: u32) -> bool {
        let sticky = self.last_loss == Some((now.tick, now.microstep));
        if sticky || self.in_flight >= most {
            return false;
        }
        self.in_flight += 1;
        true
    }

    /// The venue has handled an arrival.
    pub fn arrived(&mut self) {
        self.in_flight = self.in_flight.saturating_sub(1);
    }

    /// A send at `now` that was not admitted, named by its `client-id`.
    pub fn lose(&mut self, now: Instant, client_id: u64) -> Lost {
        let at = (now.tick, now.microstep);
        let first_of_run = self.not_sent == 0;
        self.not_sent = self.not_sent.saturating_add(1);
        self.last_loss = Some(at);
        let first_of_instant = !self.losses.contains_key(&at);
        let loss = self.losses.entry(at).or_insert(Loss {
            count: 0,
            first: client_id,
            last: client_id,
        });
        loss.count = loss.count.saturating_add(1);
        loss.last = client_id;
        Lost {
            first_of_instant,
            first_of_run,
        }
    }

    /// What an instant lost, once: its notice is being written.
    pub fn take(&mut self, at: Instant) -> Option<Loss> {
        self.losses.remove(&(at.tick, at.microstep))
    }
}
