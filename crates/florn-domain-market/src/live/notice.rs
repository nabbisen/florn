//! The payloads of the market's domain events: the venue's notices (RFC 016 rule 9) and the
//! `throttled` notice of a session (rule 3). Written and read by the domain only; the kernel
//! carries them.

use florn_kernel::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Notice {
    /// The trading state changed.
    Trading,
    /// The session's owner faulted.
    Faulted { session: u32 },
    /// The session lost messages at an instant.
    Throttled { session: u32, at: Instant },
}

impl Notice {
    /// A tag, then the session, the tick and the microstep, each zero where there is none.
    pub fn encode(self) -> Vec<u8> {
        let (tag, session, at) = match self {
            Self::Trading => (1, 0, Instant::ZERO),
            Self::Faulted { session } => (2, session, Instant::ZERO),
            Self::Throttled { session, at } => (3, session, at),
        };
        let mut out = vec![tag];
        out.extend_from_slice(&u32::to_le_bytes(session));
        out.extend_from_slice(&at.tick.to_le_bytes());
        out.extend_from_slice(&at.microstep.to_le_bytes());
        out
    }

    pub fn decode(bytes: &[u8]) -> Option<Self> {
        let session = u32::from_le_bytes(bytes.get(1..5)?.try_into().ok()?);
        let at = Instant {
            tick: u64::from_le_bytes(bytes.get(5..13)?.try_into().ok()?),
            microstep: u32::from_le_bytes(bytes.get(13..17)?.try_into().ok()?),
        };
        match bytes.first()? {
            1 => Some(Self::Trading),
            2 => Some(Self::Faulted { session }),
            3 => Some(Self::Throttled { session, at }),
            _ => None,
        }
    }
}
