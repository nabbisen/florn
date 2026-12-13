//! The market of one run (RFC 016): the venue and what stands around it. A send of an owner or of
//! the venue is delivered a latency later (rule 2) through the throttle (rule 3); the venue's
//! activations answer arrivals, publish market data once per tick (rule 4), close price bars
//! (rule 12) and act on the notices of a change of the trading state and of a fault (rule 9).

use std::collections::BTreeMap;

use florn_abi::Val;
use florn_control::{Code, Notification, Scope, Value};
use florn_host::domain::{Action, BuiltinEvent, DomainEvent};
use florn_kernel::{Delivery, EventKind, Identity, Instant, Sink};
use florn_model::Manifest;
use florn_model::manifest::ActorKind;

use crate::venue::{Data, Out, Trade, Venue};
use crate::wire::{
    FromVenue, Rejection, Side, Status, ToVenue, decode_from_venue, decode_to_venue,
};
use crate::{
    CLASS_ARRIVAL, CLASS_NOTICE, CLASS_REPORT, Config, FLOW, Instrument, NAME, SessionLimits, VENUE,
};

mod bars;
mod flow;
mod notice;
mod state;
mod throttle;

pub(crate) use bars::Bars;
pub(crate) use flow::{Flow, Held};
use flow::{Reason, TIMER};
use notice::Notice;
pub(crate) use throttle::Traffic;

#[cfg(test)]
mod tests;

/// The venue's two timers.
const PUBLISH: u32 = 1;
const BAR: u32 = 2;
/// The venue's two channels (RFC 015 rule 8).
pub(crate) const TRADE_CHANNEL: u32 = 1;
pub(crate) const BAR_CHANNEL: u32 = 2;

/// One session: who is on its two ends, what its limits are and how its owner is served.
#[derive(Clone, Debug)]
pub(crate) struct Link {
    pub venue_port: u32,
    pub owner: Identity,
    pub owner_port: u32,
    pub owner_name: String,
    /// A flow's session: no market data goes to it.
    pub flow: bool,
    pub limits: SessionLimits,
    pub traffic: Traffic,
    /// The tick of the owner's fault, and how many orders rested then.
    pub faulted: Option<(u64, u64)>,
}

/// Which way a send on a market port goes.
#[derive(Clone, Copy, Debug)]
enum Way {
    FromVenue,
    ToVenue,
}

#[derive(Clone, Debug)]
pub(crate) struct Live {
    pub instrument: Instrument,
    pub venue: Venue,
    pub venue_actor: Identity,
    world: Identity,
    /// By the session's identity, which orders everything done for every session.
    pub links: BTreeMap<u32, Link>,
    ports: BTreeMap<(Identity, u32), (u32, Way)>,
    published: Data,
    pending: bool,
    pub bars: Bars,
    /// The flows' model of a fair price (rule 1): beside the venue, which never reads it.
    pub model_price: Option<i64>,
    pub has_flow: bool,
    /// The flows, by their identity, and the end of the scenario, where no timer is set.
    pub flows: BTreeMap<Identity, Flow>,
    end: u64,
    /// What no action carries (RFC 015 finding C-5 (b)), and who has lost a first message.
    notices: Vec<Notification>,
    first_losses: Vec<u32>,
    /// A checked step failed: the run ends with `host-fault`.
    failed: bool,
}

impl Live {
    /// The market a checked scenario describes; `None` for one that has no venue or no
    /// instrument, which validation has refused.
    pub fn new(scenario: &Manifest, config: &Config, root_seed: u64) -> Option<Self> {
        let instrument = config.instrument()?.clone();
        let builtin = |id: u32, kind: &str| {
            scenario
                .actor(id)
                .is_some_and(|a| matches!(&a.kind, ActorKind::Builtin(k) if k == kind))
        };
        let venue_actor = scenario.actors.iter().find(|a| builtin(a.id, VENUE))?.id;
        let mut links = BTreeMap::new();
        let mut ports = BTreeMap::new();
        for (session, limits) in config.sessions() {
            let Some(c) = scenario.connection(*session) else {
                continue;
            };
            let venue = c.ports.iter().find(|p| p.actor == venue_actor);
            let owner = c.ports.iter().find(|p| p.actor != venue_actor);
            let (Some(venue), Some(owner)) = (venue, owner) else {
                continue;
            };
            ports.insert((venue.actor, venue.port), (*session, Way::FromVenue));
            ports.insert((owner.actor, owner.port), (*session, Way::ToVenue));
            let link = Link {
                venue_port: venue.port,
                owner: owner.actor,
                owner_port: owner.port,
                owner_name: scenario
                    .actor(owner.actor)
                    .map(|a| a.name.clone())
                    .unwrap_or_default(),
                flow: builtin(owner.actor, FLOW),
                limits: *limits,
                traffic: Traffic::default(),
                faulted: None,
            };
            links.insert(*session, link);
        }
        let mut venue = Venue::new(
            instrument.id,
            instrument.min_price,
            instrument.max_price,
            links.iter().map(|(id, l)| (*id, l.owner, l.limits)),
        );
        // A flow's session trades with its own orders (RFC 016 rule 8); an agent's does not.
        for (session, link) in &links {
            if link.flow {
                venue.set_flow(*session);
            }
        }
        let flows = config
            .flows()
            .iter()
            .filter_map(|(actor, params)| {
                let session = links.iter().find(|(_, l)| l.owner == *actor)?.0;
                Some((*actor, Flow::new(root_seed, *actor, *session, *params)))
            })
            .collect();
        Some(Self {
            model_price: instrument.model_price,
            flows,
            end: scenario.time.end,
            has_flow: !config.flows().is_empty(),
            instrument,
            venue,
            venue_actor,
            world: scenario.world_identity(NAME)?,
            links,
            ports,
            published: Data::default(),
            pending: false,
            bars: Bars::new(config.bar_span(), scenario.time.end),
            notices: Vec::new(),
            first_losses: Vec::new(),
            failed: false,
        })
    }

    /// Rules 2 and 3: a send on a session, a latency later; from an owner, only within the
    /// session's bound on the messages in flight.
    pub fn deliver(
        &mut self,
        now: Instant,
        origin: Identity,
        port: u32,
        payload: &[u8],
    ) -> Vec<Delivery> {
        let Some(&(session, way)) = self.ports.get(&(origin, port)) else {
            return Vec::new();
        };
        let Some(link) = self.links.get_mut(&session) else {
            return Vec::new();
        };
        let latency = link.limits.latency;
        let message = |target, class, port| Delivery {
            target,
            class,
            delay: latency,
            kind: EventKind::Message {
                port,
                payload: payload.to_vec(),
            },
        };
        match way {
            Way::FromVenue => vec![message(link.owner, CLASS_REPORT, link.owner_port)],
            Way::ToVenue => {
                if link.traffic.admit(now, link.limits.max_in_flight) {
                    return vec![message(self.venue_actor, CLASS_ARRIVAL, link.venue_port)];
                }
                // The first loss of an instant schedules the session's one notice; the first of
                // the run is said.
                let id = match decode_to_venue(payload) {
                    Ok(ToVenue::Order { client_id, .. } | ToVenue::Cancel { client_id, .. }) => {
                        client_id
                    }
                    Err(m) => m.client_id,
                };
                let lost = link.traffic.lose(now, id);
                if lost.first_of_run {
                    self.first_losses.push(session);
                }
                if !lost.first_of_instant {
                    return Vec::new();
                }
                vec![Delivery {
                    target: link.owner,
                    class: CLASS_REPORT,
                    delay: latency.saturating_mul(2),
                    kind: EventKind::Domain {
                        payload: Notice::Throttled { session, at: now }.encode(),
                    },
                }]
            }
        }
    }

    /// An activation of the venue.
    pub fn venue_event(&mut self, event: &BuiltinEvent<'_>, sink: &mut Sink) {
        match event {
            BuiltinEvent::Init { .. } => self.start(sink),
            BuiltinEvent::Message { port, payload } => self.arrival(*port, payload, sink),
            BuiltinEvent::Timer { timer: PUBLISH } => self.publish(sink),
            BuiltinEvent::Timer { timer: BAR } => {
                if let Some(report) = self.bars.close() {
                    // A refusal is the sink's to keep: the commit fails, which ends the run.
                    let _ = sink.report(BAR_CHANNEL, report);
                }
                if let Some(delay) = self.bars.next() {
                    let _ = sink.set_timer(BAR, delay);
                }
            }
            BuiltinEvent::Timer { .. } => {}
            BuiltinEvent::Domain(event) => self.noticed(event, sink),
        }
        self.mark(sink);
    }

    /// An activation of a flow (rule 10): its first timer at the start, a report of the venue
    /// followed, a timer drawn, a notice of its session done with.
    pub fn flow_event(&mut self, actor: Identity, event: &BuiltinEvent<'_>, sink: &mut Sink) {
        match event {
            BuiltinEvent::Init { .. } => {
                let end = self.end;
                if let Some(delay) = self.flows.get_mut(&actor).and_then(|f| f.start(end)) {
                    let _ = sink.set_timer(TIMER, delay);
                }
            }
            BuiltinEvent::Message { payload, .. } => {
                if let (Some(flow), Some(message)) =
                    (self.flows.get_mut(&actor), decode_from_venue(payload))
                {
                    flow.report(&message);
                }
            }
            BuiltinEvent::Timer { timer: TIMER } => self.flow_timer(actor, sink),
            BuiltinEvent::Timer { .. } => {}
            BuiltinEvent::Domain(event) => {
                self.event(event, true);
            }
        }
    }

    /// Rule 10: the five draws and the gap are made whatever follows; what the flow does with
    /// the order it drew is decided here, from what it can read of its own account.
    fn flow_timer(&mut self, actor: Identity, sink: &mut Sink) {
        let Some(mut flow) = self.flows.remove(&actor) else {
            return;
        };
        let bounds = self.venue.bounds();
        let mut model = self.model_price.unwrap_or(bounds.0);
        let draw = flow.draw(&mut model, bounds, self.end);
        if self.model_price.is_some() {
            self.model_price = Some(model);
        }
        if let Some(delay) = draw.delay {
            let _ = sink.set_timer(TIMER, delay);
        }
        match self.plan(&flow, &draw, model) {
            Err(reason) => {
                flow.not_sent = flow.not_sent.saturating_add(1);
                flow.reason = Some(reason);
            }
            Ok((cancel, price)) => {
                let port = self.links.get(&flow.session).map_or(0, |l| l.owner_port);
                let instrument = self.instrument.id;
                if let Some(client_id) = cancel {
                    let message = ToVenue::Cancel {
                        instrument,
                        client_id,
                    };
                    let _ = sink.send(port, message.encode());
                    if let Some(h) = flow.held.iter_mut().find(|h| h.client_id == client_id) {
                        h.cancelling = true;
                    }
                }
                let client_id = flow.next_client_id;
                flow.next_client_id = client_id.saturating_add(1);
                let order = ToVenue::Order {
                    instrument,
                    client_id,
                    side: draw.side,
                    price,
                    quantity: draw.quantity,
                };
                let _ = sink.send(port, order.encode());
                flow.held.push(Held {
                    client_id,
                    side: draw.side,
                    price,
                    quantity: draw.quantity,
                    cancelling: false,
                });
            }
        }
        self.flows.insert(actor, flow);
    }

    /// Rule 10: the flow does not send what the venue would refuse. The cancel of its oldest
    /// order, if it holds as many as its session allows, and the limit price of the order.
    fn plan(
        &self,
        flow: &Flow,
        draw: &flow::Draw,
        model: i64,
    ) -> Result<(Option<u64>, Option<i64>), Reason> {
        if self.venue.halted() {
            return Err(Reason::Halted);
        }
        let (least, most) = self.venue.bounds();
        let price = (!draw.market).then(|| match draw.side {
            Side::Buy => model.saturating_sub(draw.offset),
            Side::Sell => model.saturating_add(draw.offset),
        });
        if price.is_some_and(|p| !(least..=most).contains(&p)) {
            return Err(Reason::PriceBound);
        }
        let (Some(link), Some(account)) = (
            self.links.get(&flow.session),
            self.venue.account(flow.session),
        ) else {
            return Err(Reason::InFlight);
        };
        let pending = flow.pending(account.last_client_id());
        match self
            .venue
            .foresee(flow.session, draw.side, draw.quantity, pending)
        {
            Some(Rejection::PositionLimit) => return Err(Reason::PositionLimit),
            Some(_) => return Err(Reason::CashRange),
            None => {}
        }
        let limits = link.limits;
        let mut cancel = None;
        if price.is_some() {
            let mut resting = flow
                .held
                .iter()
                .filter(|h| h.price.is_some() && !h.cancelling);
            if resting.clone().count() >= limits.max_resting as usize {
                cancel = resting.next().map(|h| h.client_id);
            }
        }
        let needed = 1 + u32::from(cancel.is_some());
        if link.traffic.in_flight().saturating_add(needed) > limits.max_in_flight {
            return Err(Reason::InFlight);
        }
        Ok((cancel, price))
    }

    /// Rule 9: `instrument` to every session, the first message each receives; rule 12: the
    /// first bar's timer.
    fn start(&mut self, sink: &mut Sink) {
        let status = if self.venue.halted() {
            Status::Halted
        } else {
            Status::Open
        };
        for link in self.links.values() {
            let message = FromVenue::Instrument {
                instrument: self.instrument.id,
                min_price: self.instrument.min_price,
                max_price: self.instrument.max_price,
                max_order: link.limits.max_order.into(),
                max_position: link.limits.max_position.into(),
                max_resting: link.limits.max_resting.into(),
                max_in_flight: link.limits.max_in_flight.into(),
                status,
            };
            let _ = sink.send(link.venue_port, message.encode());
        }
        if let Some(delay) = self.bars.next() {
            let _ = sink.set_timer(BAR, delay);
        }
    }

    /// Rule 4: one arrival, in flight no longer, and what the venue says of it, in order.
    fn arrival(&mut self, port: u32, payload: &[u8], sink: &mut Sink) {
        let Some(&(session, Way::FromVenue)) = self.ports.get(&(self.venue_actor, port)) else {
            return;
        };
        if let Some(link) = self.links.get_mut(&session) {
            link.traffic.arrived();
        }
        match self.venue.arrival(session, payload) {
            Ok(out) => self.say(out, sink),
            Err(a) => {
                self.notices.push(a.notification());
                self.failed = true;
            }
        }
    }

    fn say(&mut self, out: Vec<Out>, sink: &mut Sink) {
        for o in out {
            match o {
                Out::Send { session, message } => {
                    if let Some(link) = self.links.get(&session) {
                        let _ = sink.send(link.venue_port, message.encode());
                        // RFC 016 rule 4: each refusal is also a notice of the log, which is how the
                        // timeline shows it (a message in the trace is only its digest).
                        if let FromVenue::Rejected {
                            client_id,
                            request,
                            reason,
                            ..
                        } = message
                        {
                            self.notices.push(Code::MarketOrderRejected.notification(
                                Scope::actor(link.owner),
                                vec![
                                    Value::Name(link.owner_name.clone()),
                                    Value::Count(client_id),
                                    Value::Enum(request.name().to_string()),
                                    Value::Enum(reason.name().to_string()),
                                ],
                            ));
                        }
                    }
                }
                Out::Trade(trade) => {
                    self.bars.trade(trade.price, trade.quantity);
                    let _ = sink.report(TRADE_CHANNEL, report(trade));
                }
            }
        }
    }

    /// Rule 4: a change of the market data sets a timer of one tick, unless one is set.
    fn mark(&mut self, sink: &mut Sink) {
        if !self.pending && !self.failed && self.venue.data() != self.published {
            self.pending = true;
            let _ = sink.set_timer(PUBLISH, 1);
        }
    }

    /// Rule 4: one `market-data` to every agent's session, if the data differs from the last.
    fn publish(&mut self, sink: &mut Sink) {
        self.pending = false;
        let data = self.venue.data();
        if data == self.published {
            return;
        }
        self.published = data;
        let message = FromVenue::MarketData {
            instrument: self.instrument.id,
            bid: data.bid,
            ask: data.ask,
            last: data.last,
            halted: data.halted,
        }
        .encode();
        for link in self.links.values().filter(|l| !l.flow) {
            let _ = sink.send(link.venue_port, message.clone());
        }
    }

    /// Rule 9: the venue acts on news from outside the book. A change of the trading state has
    /// only to be published; a faulted owner's orders are cancelled and the fault is said.
    fn noticed(&mut self, event: &DomainEvent, sink: &mut Sink) {
        let Some(Notice::Faulted { session }) = Notice::decode(&event.payload) else {
            return;
        };
        let out = self.venue.cancel_faulted(session);
        self.say(out, sink);
        if let Some(link) = self.links.get(&session)
            && let Some((_, resting)) = link.faulted
        {
            self.notices.push(Code::MarketAgentFaulted.notification(
                Scope::actor(link.owner),
                vec![Value::Name(link.owner_name.clone()), Value::Count(resting)],
            ));
        }
    }

    /// Rule 3: the `throttled` notice reaches its owner, written now from what was lost at its
    /// instant and what the session has not sent so far.
    pub fn event(&mut self, event: &DomainEvent, alive: bool) -> Vec<Action> {
        let Some(Notice::Throttled { session, at }) = Notice::decode(&event.payload) else {
            return Vec::new();
        };
        let Some(link) = self.links.get_mut(&session) else {
            return Vec::new();
        };
        let Some(loss) = link.traffic.take(at) else {
            return Vec::new();
        };
        if !alive || link.flow {
            return Vec::new();
        }
        let message = FromVenue::Throttled {
            instrument: self.instrument.id,
            dropped: loss.count,
            first: loss.first,
            last: loss.last,
            total: link.traffic.not_sent(),
        };
        vec![Action::Call {
            actor: link.owner,
            export: florn_abi::core_world::EXPORT_ON_MESSAGE.to_string(),
            values: vec![
                Val::U64(event.key.tick),
                Val::U32(link.owner_port),
                Val::bytes(&message.encode()),
            ],
        }]
    }

    /// Rule 9: an owner faulted. Its session is marked at once, so that no later arrival meets
    /// its orders, and the venue is told at the next microstep.
    pub fn faulted(&mut self, now: Instant, actor: Identity) -> Vec<Action> {
        let mut marked = Vec::new();
        for (session, link) in &mut self.links {
            if link.owner != actor || link.faulted.is_some() {
                continue;
            }
            let resting = self
                .venue
                .account(*session)
                .map_or(0, |a| a.resting_orders() as u64);
            link.faulted = Some((now.tick, resting));
            self.venue.set_faulted(*session);
            marked.push(*session);
        }
        marked
            .into_iter()
            .map(|session| self.notify_venue(Notice::Faulted { session }))
            .collect()
    }

    /// A class-11 `notice` for the venue on the next microstep (RFC 015 rule 9).
    fn notify_venue(&self, notice: Notice) -> Action {
        Action::Schedule {
            origin: self.world,
            delay: 0,
            class: CLASS_NOTICE,
            target: self.venue_actor,
            payload: notice.encode(),
        }
    }

    /// Rule 9: the trading state, and the notice of its change.
    pub fn set_halted(&mut self, halted: bool) -> Vec<Action> {
        if self.venue.halted() == halted {
            return Vec::new();
        }
        self.venue.set_halted(halted);
        vec![self.notify_venue(Notice::Trading)]
    }

    pub fn take_notices(&mut self) -> Vec<Notification> {
        for session in std::mem::take(&mut self.first_losses) {
            if let Some(link) = self.links.get(&session) {
                self.notices.push(Code::MarketThrottled.notification(
                    Scope::actor(link.owner),
                    vec![
                        Value::Name(link.owner_name.clone()),
                        Value::Count(link.traffic.not_sent()),
                    ],
                ));
            }
        }
        std::mem::take(&mut self.notices)
    }

    /// The identity of `world:market`.
    pub fn world(&self) -> Identity {
        self.world
    }

    /// The request to end the run for a failed checked step, once.
    pub fn take_failure(&mut self) -> bool {
        std::mem::take(&mut self.failed)
    }
}

/// The `trade` report (RFC 015 rule 8): five fields of eight bytes.
fn report(trade: Trade) -> Vec<u8> {
    let mut out = Vec::with_capacity(40);
    out.extend_from_slice(&trade.price.to_le_bytes());
    out.extend_from_slice(&trade.quantity.to_le_bytes());
    out.extend_from_slice(&u64::from(trade.buyer).to_le_bytes());
    out.extend_from_slice(&u64::from(trade.seller).to_le_bytes());
    out.extend_from_slice(&(trade.aggressor as u64).to_le_bytes());
    out
}
