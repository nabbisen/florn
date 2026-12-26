//! A market of script agents (`market_script`) around one venue, and what each was told: the
//! harness of the venue's cases (RFC 016 section 10). Tick 1ns; instrument 7, prices in steps of
//! 0.01CR from 1 to 100,000 steps.
//!
//! The venue is actor 1; the agents are actors 2, 3 and so on in the order they are added, each
//! on a session of its own, whose connection is `98 + actor` (100, 101, …).
#![allow(dead_code)] // Each test file uses a part.

use florn_conformance::scenario::Scenario;
use florn_conformance::{guests, host};
use florn_control::message::{Amount, InspectCell, InspectValue};
use florn_domain_market::wire::{
    Cancellation, FromVenue, Level, Liquidity, Rejection, Request, Status, decode_from_venue,
};
use florn_host::Options;
use florn_model::canonical::Encoder;
use florn_model::manifest::{DomainMap, DomainValue};

pub mod flow;

pub const VENUE: u32 = 1;
pub const INSTRUMENT: u32 = 7;
/// The identity of `world:market`, the second domain declared.
pub const WORLD: u32 = 0xF000_0011;

pub struct Agent {
    name: String,
    latency: u64,
    script: String,
    react: String,
    trap_init: bool,
    attrs: String,
    /// The module: the scripted agent, or one of the ladder's.
    module: &'static str,
    /// The `[actors.config]` lines of a module of the ladder.
    config: String,
}

pub fn agent(name: &str, latency: u64, script: &str) -> Agent {
    Agent {
        name: name.to_string(),
        latency,
        script: script.to_string(),
        react: String::new(),
        trap_init: false,
        attrs: String::new(),
        module: "script",
        config: String::new(),
    }
}

/// An agent of the ladder (RFC 015 rule 14), by its example's name, with its parameters as
/// `key = value` lines.
pub fn shipped(module: &'static str, name: &str, latency: u64, config: &str) -> Agent {
    Agent {
        module,
        config: config.to_string(),
        ..agent(name, latency, "")
    }
}

impl Agent {
    pub fn react(mut self, steps: &str) -> Self {
        self.react = steps.to_string();
        self
    }
    pub fn trap_init(mut self) -> Self {
        self.trap_init = true;
        self
    }
    /// More attributes of the session, as `key = value` lines.
    pub fn attrs(mut self, attrs: &str) -> Self {
        self.attrs = attrs.to_string();
        self
    }
}

pub struct Market {
    pub agents: Vec<Agent>,
    pub end: u64,
    pub tie: &'static str,
    pub seed: u64,
    /// Ticks; zero for one less than the end, the longest the venue takes.
    pub bar_span: u64,
    /// Lines of the `[market]` table.
    pub table: String,
    /// Lines of `[order]` beside the tie.
    pub order: String,
    /// Text after the connections: changes.
    pub changes: String,
    /// A flow on a session of its own, after the agents.
    pub flow: bool,
    /// More attributes of the flow's session.
    pub flow_attrs: String,
    /// The flow's parameters, as `key = value` lines.
    pub flow_config: String,
    /// More flows, each on a session of its own after the first: their parameters.
    pub more_flows: Vec<String>,
    /// The venue's identity, and the first agent's (the next ones follow, then the flow).
    pub venue: u32,
    pub first: u32,
    /// The instrument's price step, which is also its lowest price.
    pub step: &'static str,
}

pub fn market(agents: Vec<Agent>) -> Market {
    Market {
        agents,
        end: 100,
        tie: "by-identity",
        seed: 1,
        bar_span: 0,
        table: String::new(),
        order: String::new(),
        changes: String::new(),
        flow: false,
        flow_attrs: String::new(),
        flow_config: "mean-gap = \"10ns\"\n".to_string(),
        more_flows: Vec::new(),
        venue: VENUE,
        first: 2,
        step: "0.01CR",
    }
}

/// A scheduled change of the market's world.
pub fn change(at: u64, kind: &str, key: &str, value: &str) -> String {
    format!(
        "\n[[changes]]\nat = \"{at}ns\"\ntarget = \"world:market\"\nkind = \"{kind}\"\n[changes.payload]\n{key} = \"{value}\"\n"
    )
}

/// The content of a request of a kind with one text field.
pub fn content(kind: &str, key: &str, value: &str) -> Vec<u8> {
    let mut m = DomainMap::new();
    m.insert("kind".into(), DomainValue::Text(kind.into()));
    m.insert(key.into(), DomainValue::Text(value.into()));
    let mut e = Encoder::default();
    florn_model::canonical::domain_map(&mut e, &m);
    e.finish()
}

/// The name of the `i`-th flow.
fn flow_name_ref(i: usize) -> &'static str {
    ["flow", "flow2", "flow3", "flow4"][i]
}

impl Market {
    /// The parameters of every flow, the first first.
    fn flow_configs(&self) -> Vec<String> {
        let first = self.flow.then(|| self.flow_config.clone());
        first.into_iter().chain(self.more_flows.clone()).collect()
    }

    /// The identity of the `i`-th flow, after the agents.
    pub fn flow_identity(&self, i: usize) -> u32 {
        self.first + (self.agents.len() + i) as u32
    }

    /// The venue's port (and the connection's place) of the `i`-th flow's session.
    pub fn flow_session(&self, i: usize) -> u32 {
        (self.agents.len() + i) as u32
    }

    pub fn scenario(&self) -> Scenario {
        let flows = self.flow_configs();
        let sessions = self.agents.len() + flows.len();
        let ports: Vec<String> = (0..sessions)
            .map(|i| format!("{{ id = {i}, name = \"s{i}\", type = \"market/session\" }}"))
            .collect();
        let flow_price = if !flows.is_empty() {
            "model-price = \"100.00CR\"\n"
        } else {
            ""
        };
        // A module is declared when an agent runs it.
        let mut modules: Vec<&'static str> = Vec::new();
        for a in &self.agents {
            if !modules.contains(&a.module) {
                modules.push(a.module);
            }
        }
        let script_module: String = modules
            .iter()
            .map(|m| {
                format!(
                    "[modules.{m}]\nsha256 = \"@{m}@\"\ncontract = \"florn:market/agent@0.1.0\"\n\n"
                )
            })
            .collect();
        let mut text = format!(
            "florn = 1\nname = \"venue\"\ndomains = [\"core\", \"market\"]\n\n\
             [time]\ntick = \"1ns\"\nend = \"{}ns\"\n\n[order]\ntie = \"{}\"\n{}\n\
             [seed]\nroot = {}\n\n[limits.default]\nmemory = \"2MiB\"\n\n\
             [market]\nbar-span = \"{}ns\"\n{}\n\
             [[market.instruments]]\nid = {INSTRUMENT}\nname = \"ACME\"\ncurrency = \"CR\"\n\
             price-step = \"{step}\"\nmin-price = \"{step}\"\nmax-price = \"1000.00CR\"\n{flow_price}\n\
             {script_module}[[actors]]\nid = {}\nname = \"venue\"\nkind = \"builtin\"\n\
             builtin = \"market/venue\"\nports = [{}]\n",
            self.end,
            self.tie,
            self.order,
            self.seed,
            match self.bar_span {
                0 => self.end - 1,
                span => span,
            },
            self.table,
            self.venue,
            ports.join(", "),
            step = self.step,
        );
        for (i, a) in self.agents.iter().enumerate() {
            let config = if a.module == "script" {
                format!(
                    "script = \"{}\"\nreact = \"{}\"\ntrap-init = {}\n",
                    a.script, a.react, a.trap_init
                )
            } else {
                a.config.clone()
            };
            text.push_str(&format!(
                "\n[[actors]]\nid = {}\nname = \"{}\"\nkind = \"module\"\nmodule = \"{}\"\n\
                 ports = [{{ id = 0, name = \"venue\", type = \"market/session\" }}]\n\
                 [actors.config]\n{config}",
                self.first + i as u32,
                a.name,
                a.module,
            ));
        }
        for (i, config) in flows.iter().enumerate() {
            let id = self.flow_identity(i);
            let name = flow_name_ref(i);
            text.push_str(&format!(
                "\n[[actors]]\nid = {id}\nname = \"{name}\"\nkind = \"builtin\"\n\
                 builtin = \"market/flow\"\n\
                 ports = [{{ id = 0, name = \"venue\", type = \"market/session\" }}]\n\
                 [actors.config]\n{config}"
            ));
        }
        let ends = self
            .agents
            .iter()
            .map(|a| (a.name.as_str(), a.latency, a.attrs.as_str()))
            .chain((0..flows.len()).map(|i| (flow_name_ref(i), 5, self.flow_attrs.as_str())));
        for (i, (name, latency, attrs)) in ends.enumerate() {
            text.push_str(&format!(
                "\n[[connections]]\nid = {}\nname = \"{name}\"\ntype = \"market/session\"\n\
                 ports = [\"venue.s{i}\", \"{name}.venue\"]\n[connections.attrs]\n\
                 latency = \"{latency}ns\"\n{attrs}\n",
                100 + i,
            ));
        }
        text.push_str(&self.changes);
        // The kit starts a run with the scenario's `seed`, not the text's root.
        let mut scenario = Scenario::raw("venue", self.end, text, &modules).seed(self.seed);
        for m in modules {
            let file = if m == "script" { "market_script" } else { m };
            scenario = scenario.module(m, guests::bytes(file));
        }
        scenario
    }

    pub fn start_with(&self, options: Options) -> host::Host {
        host::try_start(&self.scenario(), options).unwrap_or_else(|e| panic!("{e}"))
    }

    pub fn start(&self) -> host::Host {
        self.start_with(host::options())
    }

    pub fn run(&self) -> host::Host {
        let mut run = self.start();
        run.run_to_end();
        run
    }
}

fn number(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().expect("eight bytes"))
}

/// What an agent was told, with the tick, in the order it was told.
pub fn told(run: &host::Host, actor: u32) -> Vec<(u64, FromVenue)> {
    host::reports(run, actor, 1)
        .into_iter()
        .map(|(at, report)| {
            // A text field: its length, then its bytes.
            let hex = std::str::from_utf8(&report[4..]).expect("text");
            let bytes = florn_host::world::unhex(hex).expect("hexadecimal");
            let message = decode_from_venue(&bytes).expect("a message of the venue");
            (at.tick, message)
        })
        .collect()
}

/// What the venue sent through a session's port, whether it arrived or not.
pub fn venue_sent(run: &host::Host, session: u32) -> Vec<(u64, FromVenue)> {
    host::sends(run, VENUE)
        .into_iter()
        .filter(|(_, port, _)| *port == session)
        .map(|(at, _, bytes)| (at.tick, decode_from_venue(&bytes).expect("a message")))
        .collect()
}

/// A `trade` report: the tick, then price, quantity, buyer, seller, aggressor's side.
pub fn trades(run: &host::Host) -> Vec<(u64, [u64; 5])> {
    host::reports(run, VENUE, 1)
        .into_iter()
        .map(|(at, b)| {
            assert_eq!(b.len(), 40);
            (at.tick, std::array::from_fn(|i| number(&b, 8 * i)))
        })
        .collect()
}

/// A `bar` report: the tick, then start, open, high, low, close, volume, trades.
pub fn bars(run: &host::Host) -> Vec<(u64, [u64; 7])> {
    host::reports(run, VENUE, 2)
        .into_iter()
        .map(|(at, b)| {
            assert_eq!(b.len(), 56);
            (at.tick, std::array::from_fn(|i| number(&b, 8 * i)))
        })
        .collect()
}

/// A notification as its code and its parameters as text.
pub fn coded(n: &florn_control::Notification) -> (String, Vec<(String, String)>) {
    n.check().unwrap_or_else(|e| panic!("{}: {e:?}", n.code));
    let params = n
        .params
        .iter()
        .map(|(k, v)| {
            let v = match v {
                florn_control::Value::Name(s) | florn_control::Value::Text(s) => s.clone(),
                florn_control::Value::Count(c) => c.to_string(),
                other => format!("{other:?}"),
            };
            (k.clone(), v)
        })
        .collect();
    (n.code.clone(), params)
}

/// Every entry of the log with a code: the tick and its parameters as text.
pub fn logged(run: &host::Host, code: &str) -> Vec<(u64, Vec<(String, String)>)> {
    run.log()
        .entries()
        .iter()
        .filter(|e| e.notification.code == code)
        .map(|e| {
            let n = &e.notification;
            (n.at.map_or(0, |a| a.tick), coded(n).1)
        })
        .collect()
}

pub fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

// The venue's messages, as expected.

pub fn instrument(max_resting: u64, max_in_flight: u64) -> FromVenue {
    FromVenue::Instrument {
        instrument: INSTRUMENT,
        min_price: 1,
        max_price: 100_000,
        max_order: 100,
        max_position: 1_000,
        max_resting,
        max_in_flight,
        status: Status::Open,
    }
}

/// The instrument of a session with the default limits.
pub fn welcome() -> FromVenue {
    instrument(100, 16)
}

pub fn rested(client_id: u64, quantity: u64) -> FromVenue {
    FromVenue::Rested {
        instrument: INSTRUMENT,
        client_id,
        quantity,
    }
}

pub fn filled(
    client_id: u64,
    price: i64,
    quantity: u64,
    remaining: u64,
    liquidity: Liquidity,
) -> FromVenue {
    FromVenue::Filled {
        instrument: INSTRUMENT,
        client_id,
        price,
        quantity,
        remaining,
        liquidity,
    }
}

pub fn cancelled(client_id: u64, quantity: u64, reason: Cancellation) -> FromVenue {
    FromVenue::Cancelled {
        instrument: INSTRUMENT,
        client_id,
        quantity,
        reason,
    }
}

pub fn halted_order(client_id: u64) -> FromVenue {
    FromVenue::Rejected {
        instrument: INSTRUMENT,
        client_id,
        request: Request::Order,
        reason: Rejection::Halted,
    }
}

/// A level as a price and a quantity.
pub type At = Option<(i64, u64)>;

pub fn data(bid: At, ask: At, last: At, halted: bool) -> FromVenue {
    let level = |at: At| at.map(|(price, quantity)| Level { price, quantity });
    FromVenue::MarketData {
        instrument: INSTRUMENT,
        bid: level(bid),
        ask: level(ask),
        last: level(last),
        halted,
    }
}

pub fn throttled(dropped: u64, first: u64, last: u64, total: u64) -> FromVenue {
    FromVenue::Throttled {
        instrument: INSTRUMENT,
        dropped,
        first,
        last,
        total,
    }
}

// An inspection as text.

fn amount(a: &Amount) -> String {
    format!("{} {}", a.scale.number(a.value), a.unit)
        .trim_end()
        .to_string()
}

fn real(value: f64, unit: &str) -> String {
    format!("{value} {unit}").trim_end().to_string()
}

/// The fields of an inspection as name and text; a table as its rows, each its cells joined by
/// `|`, the rows by `;`, with its columns' names as a field `<name>.columns`.
pub fn inspect(run: &host::Host, target: u32) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for f in run.inspect(target).expect("an inspection").fields {
        let value = match &f.value {
            InspectValue::Text(t) => t.clone(),
            InspectValue::Real { value, unit } => real(*value, unit),
            InspectValue::Amount(a) => amount(a),
            InspectValue::Table(t) => {
                out.push((format!("{}.columns", f.name), t.columns.join("|")));
                let cell = |c: &InspectCell| match c {
                    InspectCell::Text(t) => t.clone(),
                    InspectCell::Real { value, unit } => real(*value, unit),
                    InspectCell::Amount(a) => amount(a),
                };
                t.rows
                    .iter()
                    .map(|r| r.iter().map(cell).collect::<Vec<_>>().join("|"))
                    .collect::<Vec<_>>()
                    .join(";")
            }
        };
        out.push((f.name, value));
    }
    out
}

/// One field of an inspection.
pub fn field(run: &host::Host, target: u32, name: &str) -> String {
    let all = inspect(run, target);
    all.iter()
        .find(|(n, _)| n == name)
        .unwrap_or_else(|| panic!("no {name} in {all:?}"))
        .1
        .clone()
}
