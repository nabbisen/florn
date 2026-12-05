//! The market's checkpoint (RFC 016 rule 16; RFC 015 rule 20): the one list, in the canonical
//! encoding with a version byte first. Pending arrivals, reports, notices and timers are events
//! of the kernel's queue and travel with it; what is here is what the market itself holds. A
//! restore reads and checks the whole of the bytes before it changes anything, and takes only a
//! state that `export` could have produced for this scenario: the same sessions, the same flows,
//! a book that matching could have left.

use florn_model::canonical::{Decoder, Encoder};

use super::flow::Reason;
use super::{Held, Live, Traffic};
use crate::venue::{Data, VenueState};
use crate::venue::{flag, read_level, write_level};
use crate::wire::{Level, Side};

/// The version of the state's layout.
const VERSION: u8 = 1;

/// What a checkpoint holds of one session besides its traffic and its account.
struct LinkState {
    session: u32,
    faulted: Option<(u64, u64)>,
    traffic: Traffic,
}

struct FlowState {
    actor: u32,
    drawn: u64,
    next: Option<u64>,
    next_client_id: u64,
    not_sent: u64,
    reason: Option<Reason>,
    held: Vec<Held>,
}

struct State {
    venue: VenueState,
    model_price: Option<i64>,
    published: Data,
    pending: bool,
    bar: (u64, Option<super::bars::Bar>),
    links: Vec<LinkState>,
    flows: Vec<FlowState>,
}

fn write_data(e: &mut Encoder, data: &Data) {
    for level in [data.bid, data.ask, data.last] {
        e.option(level, |e, l| write_level(e, &l));
    }
    e.u8(u8::from(data.halted));
}

fn read_data(d: &mut Decoder<'_>) -> Option<Data> {
    Some(Data {
        bid: d.option(read_level)?,
        ask: d.option(read_level)?,
        last: d.option(read_level)?,
        halted: flag(d)?,
    })
}

impl Live {
    pub(crate) fn export(&self) -> Vec<u8> {
        let mut e = Encoder::default();
        e.u8(VERSION);
        self.venue.write(&mut e);
        e.option(self.model_price, |e, price| e.i64(price));
        write_data(&mut e, &self.published);
        e.u8(u8::from(self.pending));
        self.bars.write(&mut e);
        e.u32(self.links.len() as u32);
        for (session, link) in &self.links {
            e.u32(*session);
            e.option(link.faulted, |e, (tick, resting)| {
                e.u64(tick);
                e.u64(resting);
            });
            link.traffic.write(&mut e);
        }
        e.u32(self.flows.len() as u32);
        for (actor, flow) in &self.flows {
            e.u32(*actor);
            e.u64(flow.drawn());
            e.option(flow.next, |e, tick| e.u64(tick));
            e.u64(flow.next_client_id);
            e.u64(flow.not_sent);
            e.u8(flow.reason.map_or(0, Reason::code));
            e.u32(flow.held.len() as u32);
            for h in &flow.held {
                e.u64(h.client_id);
                e.u8(if h.side == Side::Buy { 1 } else { 2 });
                e.option(h.price, |e, price| e.i64(price));
                e.u64(h.quantity);
                e.u8(u8::from(h.cancelling));
            }
        }
        e.finish()
    }

    /// Read, check, then take: a refusal changes nothing.
    pub(crate) fn restore(&mut self, bytes: &[u8]) -> bool {
        let Some(state) = self.read(bytes) else {
            return false;
        };
        if !self.accepts(&state) {
            return false;
        }
        self.venue.apply(state.venue);
        self.model_price = state.model_price;
        self.published = state.published;
        self.pending = state.pending;
        (self.bars.start, self.bars.current) = state.bar;
        for s in state.links {
            if let Some(link) = self.links.get_mut(&s.session) {
                link.faulted = s.faulted;
                link.traffic = s.traffic;
            }
        }
        for s in state.flows {
            if let Some(flow) = self.flows.get_mut(&s.actor) {
                flow.set_drawn(s.drawn);
                flow.next = s.next;
                flow.next_client_id = s.next_client_id;
                flow.not_sent = s.not_sent;
                flow.reason = s.reason;
                flow.held = s.held;
            }
        }
        // What was waiting to be written or told belongs to the run that is left behind.
        self.notices.clear();
        self.first_losses.clear();
        self.failed = false;
        true
    }

    fn read(&self, bytes: &[u8]) -> Option<State> {
        let mut d = Decoder::new(bytes);
        if d.u8()? != VERSION {
            return None;
        }
        let venue = VenueState::read(&mut d)?;
        let model_price = d.option(Decoder::i64)?;
        let published = read_data(&mut d)?;
        let pending = flag(&mut d)?;
        let bar = self.bars.read(&mut d)?;
        let n = d.u32()? as usize;
        if n > d.remaining() / 6 {
            return None;
        }
        let mut links = Vec::with_capacity(n);
        for _ in 0..n {
            links.push(LinkState {
                session: d.u32()?,
                faulted: d.option(|d| Some((d.u64()?, d.u64()?)))?,
                traffic: Traffic::read(&mut d)?,
            });
        }
        let n = d.u32()? as usize;
        if n > d.remaining() / 34 {
            return None;
        }
        let mut flows = Vec::with_capacity(n);
        for _ in 0..n {
            let actor = d.u32()?;
            let drawn = d.u64()?;
            let next = d.option(Decoder::u64)?;
            let next_client_id = d.u64()?;
            let not_sent = d.u64()?;
            let reason = match d.u8()? {
                0 => None,
                code => Some(Reason::of(code)?),
            };
            let held = d.list(|d| {
                let client_id = d.u64()?;
                let side = match d.u8()? {
                    1 => Side::Buy,
                    2 => Side::Sell,
                    _ => return None,
                };
                Some(Held {
                    client_id,
                    side,
                    price: d.option(Decoder::i64)?,
                    quantity: d.u64()?,
                    cancelling: flag(d)?,
                })
            })?;
            flows.push(FlowState {
                actor,
                drawn,
                next,
                next_client_id,
                not_sent,
                reason,
                held,
            });
        }
        d.done().then_some(State {
            venue,
            model_price,
            published,
            pending,
            bar,
            links,
            flows,
        })
    }

    /// Whether the state is one of this market's: its sessions and flows are the scenario's, and
    /// what it holds is what a run can have come to.
    fn accepts(&self, s: &State) -> bool {
        if !self.venue.accepts(&s.venue) {
            return false;
        }
        let (least, most) = self.venue.bounds();
        if s.model_price.is_some() != self.model_price.is_some()
            || s.model_price.is_some_and(|p| !(least..=most).contains(&p))
        {
            return false;
        }
        let in_range = |level: Option<Level>| {
            level.is_none_or(|l| (least..=most).contains(&l.price) && l.quantity > 0)
        };
        if ![s.published.bid, s.published.ask, s.published.last]
            .into_iter()
            .all(in_range)
        {
            return false;
        }
        let links_agree = s.links.len() == self.links.len()
            && s.links
                .iter()
                .zip(&self.links)
                .all(|(state, (session, link))| {
                    // A session is marked faulted in both places or in neither.
                    state.session == *session
                        && state.faulted.is_some() == s.venue.faulted(*session)
                        && state.traffic.in_flight() <= link.limits.max_in_flight
                });
        if !links_agree {
            return false;
        }
        s.flows.len() == self.flows.len()
            && s.flows
                .iter()
                .zip(&self.flows)
                .all(|(state, (actor, flow))| {
                    state.actor == *actor && self.flow_accepts(state, flow)
                })
    }

    fn flow_accepts(&self, s: &FlowState, flow: &super::Flow) -> bool {
        let (least, most) = self.venue.bounds();
        let mut before = 0;
        for h in &s.held {
            let priced = h.price.is_none_or(|p| (least..=most).contains(&p));
            if h.client_id <= before
                || h.client_id >= s.next_client_id
                || h.quantity == 0
                || !priced
            {
                return false;
            }
            before = h.client_id;
        }
        let max_order = self
            .links
            .get(&flow.session)
            .map_or(0, |l| u64::from(l.limits.max_order));
        s.next_client_id >= 1
            && s.held.iter().all(|h| h.quantity <= max_order)
            && s.next.is_none_or(|tick| tick < self.end)
    }
}
