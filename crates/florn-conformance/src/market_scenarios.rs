//! The market scenarios the kit ships (RFC 015 rule 15), written as manifest text: the venue,
//! the flows and the ladder's agents, each on a session of its own, over the guests of
//! `florn-guest-market`. Every tick is one nanosecond, as the market's scenarios have it
//! (RFC 001 rule 2), so a millisecond is 1,000,000 ticks.
//!
//! The venue is actor 1; the agents are 2, 3 and so on in the order they sit, then the flows.
//! Prices are in the neutral currency `CR`, in steps of 0.01, from 0.01 to 1,000.00, around a
//! model price of 100.00.

use crate::scenario::Scenario;

/// A millisecond, in ticks.
const MS: u64 = 1_000_000;
/// A second, in ticks.
const S: u64 = 1_000 * MS;

/// One seat on the venue: an agent of the ladder, or a flow when `module` is `None`.
struct Seat {
    module: Option<&'static str>,
    name: &'static str,
    /// The session's latency, in ticks.
    latency: u64,
    /// The `[actors.config]` lines.
    config: String,
    /// More attributes of the session.
    attrs: String,
}

fn agent(module: &'static str, name: &'static str, latency: u64, config: &str) -> Seat {
    Seat {
        module: Some(module),
        name,
        latency,
        config: config.to_string(),
        attrs: String::new(),
    }
}

fn flow(name: &'static str, latency: u64, mean_gap: u64, walk: u64) -> Seat {
    Seat {
        module: None,
        name,
        latency,
        config: format!(
            "mean-gap = \"{mean_gap}ns\"\nmax-offset = 10\nmax-size = 10\n\
             market-orders-per-thousand = 100\nmax-walk = {walk}\n"
        ),
        attrs: String::new(),
    }
}

impl Seat {
    fn attrs(mut self, attrs: &str) -> Self {
        self.attrs = attrs.to_string();
        self
    }
}

/// A market scenario: its seats, its changes and its table.
struct Market {
    name: &'static str,
    end: u64,
    tie: &'static str,
    seed: u64,
    /// More lines of the `[market]` table.
    table: String,
    seats: Vec<Seat>,
    /// Scheduled changes of the world, as manifest text.
    changes: String,
}

/// A scheduled change of the market's world.
fn change(at: u64, kind: &str, key: &str, value: &str) -> String {
    format!(
        "\n[[changes]]\nat = \"{at}ns\"\ntarget = \"world:market\"\nkind = \"{kind}\"\n[changes.payload]\n{key} = \"{value}\"\n"
    )
}

impl Market {
    fn new(name: &'static str, end: u64, seats: Vec<Seat>) -> Self {
        Self {
            name,
            end,
            // RFC 015 rule 10: every shipped market scenario states `by-seed`.
            tie: "by-seed",
            seed: 1,
            table: String::new(),
            seats,
            changes: String::new(),
        }
    }

    /// The manifest text, with `@module@` for each module's hash.
    fn text(&self) -> String {
        let flows = self.seats.iter().any(|s| s.module.is_none());
        let model = if flows {
            "model-price = \"100.00CR\"\n"
        } else {
            ""
        };
        let mut modules: Vec<&'static str> = Vec::new();
        for m in self.seats.iter().filter_map(|s| s.module) {
            if !modules.contains(&m) {
                modules.push(m);
            }
        }
        let declared: String = modules
            .iter()
            .map(|m| {
                format!(
                    "[modules.{m}]\nsha256 = \"@{m}@\"\ncontract = \"florn:market/agent@0.1.0\"\n\n"
                )
            })
            .collect();
        let ports: Vec<String> = (0..self.seats.len())
            .map(|i| format!("{{ id = {i}, name = \"s{i}\", type = \"market/session\" }}"))
            .collect();
        let mut text = format!(
            "florn = 1\nname = \"{}\"\ndomains = [\"core\", \"market\"]\n\n\
             [time]\ntick = \"1ns\"\nend = \"{}ns\"\n\n[order]\ntie = \"{}\"\n\n\
             [seed]\nroot = {}\n\n[limits.default]\nmemory = \"2MiB\"\n\n\
             [market]\nbar-span = \"{}ns\"\n{}\n\
             [[market.instruments]]\nid = 1\nname = \"ACME\"\ncurrency = \"CR\"\n\
             price-step = \"0.01CR\"\nmin-price = \"0.01CR\"\nmax-price = \"1000.00CR\"\n{model}\n\
             {declared}[[actors]]\nid = 1\nname = \"venue\"\nkind = \"builtin\"\n\
             builtin = \"market/venue\"\nports = [{}]\n",
            self.name,
            self.end,
            self.tie,
            self.seed,
            S.min(self.end - 1),
            self.table,
            ports.join(", "),
        );
        for (i, seat) in self.seats.iter().enumerate() {
            let id = 2 + i;
            match seat.module {
                Some(module) => text.push_str(&format!(
                    "\n[[actors]]\nid = {id}\nname = \"{}\"\nkind = \"module\"\nmodule = \"{module}\"\n\
                     ports = [{{ id = 0, name = \"venue\", type = \"market/session\" }}]\n\
                     [actors.config]\n{}",
                    seat.name, seat.config
                )),
                None => text.push_str(&format!(
                    "\n[[actors]]\nid = {id}\nname = \"{}\"\nkind = \"builtin\"\n\
                     builtin = \"market/flow\"\n\
                     ports = [{{ id = 0, name = \"venue\", type = \"market/session\" }}]\n\
                     [actors.config]\n{}",
                    seat.name, seat.config
                )),
            }
        }
        for (i, seat) in self.seats.iter().enumerate() {
            text.push_str(&format!(
                "\n[[connections]]\nid = {}\nname = \"{}\"\ntype = \"market/session\"\n\
                 ports = [\"venue.s{i}\", \"{}.venue\"]\n[connections.attrs]\nlatency = \"{}ns\"\n{}\n",
                100 + i,
                seat.name,
                seat.name,
                seat.latency,
                seat.attrs,
            ));
        }
        text.push_str(&self.changes);
        text
    }

    fn scenario(&self) -> Scenario {
        let modules: Vec<&'static str> = {
            let mut list: Vec<&'static str> = Vec::new();
            for m in self.seats.iter().filter_map(|s| s.module) {
                if !list.contains(&m) {
                    list.push(m);
                }
            }
            list
        };
        Scenario::raw(self.name, self.end, self.text(), &modules)
            .tie(self.tie)
            .seed(self.seed)
    }
}

/// `market-quiet` (RFC 015 rule 15): a venue and one flow, no agent: the flow's model alone,
/// forming a book and trading with itself.
pub fn market_quiet() -> Scenario {
    Market::new("market-quiet", 2 * S, vec![flow("flow", MS, 5 * MS, 1)]).scenario()
}

/// `market-maker`: a venue, a flow and the market maker, quoting four steps apart.
pub fn market_maker() -> Scenario {
    Market::new(
        "market-maker",
        2 * S,
        vec![
            flow("flow", MS, 5 * MS, 1),
            agent("market_maker", "maker", MS, "spread = 4\nsize = 5\n"),
        ],
    )
    .scenario()
}

/// `market-latency`: the trend follower twice, at 1 ms and at 20 ms, against a flow whose model
/// price walks: the same strategy earns differently, because the slow one sees the past.
pub fn market_latency() -> Scenario {
    Market::new(
        "market-latency",
        5 * S,
        vec![
            flow("flow", MS, 5 * MS, 2),
            agent("trend_follower", "fast", MS, "n = 3\nsize = 1\n"),
            agent("trend_follower", "slow", 20 * MS, "n = 3\nsize = 1\n"),
        ],
    )
    .scenario()
}

/// `market-shock`: a flow, a market maker and three scheduled changes: the model price jumps to
/// 130.00 at one second, trading halts at two seconds and resumes at two and a half.
pub fn market_shock() -> Scenario {
    let mut m = Market::new(
        "market-shock",
        4 * S,
        vec![
            flow("flow", MS, 5 * MS, 1),
            agent("market_maker", "maker", MS, "spread = 4\nsize = 5\n"),
        ],
    );
    m.changes = change(S, "model-price", "price", "130.00CR")
        + &change(2 * S, "trading", "state", "halted")
        + &change(2 * S + S / 2, "trading", "state", "open");
    m.scenario()
}

/// `self-trade`: the crosser rests a bid and sends a sell at its price; the venue cancels the
/// sell for `self-trade` (RFC 016 rule 8).
pub fn self_trade() -> Scenario {
    Market::new(
        "self-trade",
        100 * MS,
        vec![agent(
            "crosser",
            "crosser",
            MS,
            "price = 10000\nsize = 1\ndelay = \"10000000ns\"\n",
        )],
    )
    .scenario()
}

/// `flood`: the flooder sends 108 orders at each activation against a limit of 8 in flight, beside
/// a market maker that keeps quoting; the flooder stays alive, its excess is not sent, and the run
/// reaches its end (RFC 016 rule 3).
pub fn flood() -> Scenario {
    Market::new(
        "flood",
        S,
        vec![
            flow("flow", MS, 5 * MS, 1),
            agent("market_maker", "maker", MS, "spread = 4\nsize = 5\n"),
            agent(
                "flooder",
                "flooder",
                MS,
                "period = \"10000000ns\"\nsize = 1\n",
            )
            .attrs("max-in-flight = 8"),
        ],
    )
    .scenario()
}

/// `bad-layout`: each malformed form of RFC 015 rule 12, every 10 ms; each is refused `malformed`.
pub fn bad_layout() -> Scenario {
    Market::new(
        "bad-layout",
        400 * MS,
        vec![agent("bad_layout", "bad", MS, "period = \"10000000ns\"\n")],
    )
    .scenario()
}

/// `agent-fault` and its `stop-run` twin: an agent rests a bid and an ask at 50 ms and traps at
/// 150 ms, beside a flow that goes on. Under `drop` the run reaches its end; under `stop-run` it
/// ends with `actor-fault` (RFC 001 rule 26).
pub fn agent_fault(stop: bool) -> Scenario {
    let mut m = Market::new(
        if stop {
            "agent-fault-stop"
        } else {
            "agent-fault"
        },
        S,
        vec![
            flow("flow", MS, 5 * MS, 1),
            agent(
                "agent_fault",
                "faulter",
                MS,
                "start = \"50000000ns\"\nafter = \"100000000ns\"\n",
            ),
        ],
    );
    m.table = format!(
        "faulted-policy = \"{}\"\n",
        if stop { "stop-run" } else { "drop" }
    );
    m.scenario()
}

/// `market-lab` (RFC 017 rule 8), the learning lab of 0.5: one venue and one flow, a market
/// maker and two trend followers at 1 ms and 20 ms, for three minutes at a tick of one
/// nanosecond, `tie = "by-seed"`; at one minute a shock moves the model price up, and at two
/// minutes trading halts for ten seconds. Its values were chosen by measuring (PR-69, PR-73), at
/// seeds 1 to 8. The flow's mean gap of 25 ms and walk of 2 keep the run record at most 20.6 MB
/// and 71,435 trace records, a fifth of the budget to spare (32 MiB and 200,000 records, RFC 016
/// rule 17); a gap of 15 ms made it 34.1 MB, over, and 20 ms 25.8 MB, which fits but leaves
/// nothing for what a learner changes. The followers' rule of two rising or falling prices in a
/// row, four lots at a time, makes the 19 ms their slow one is late show in what it earns: at
/// the first seed both end 228 lots short, the fast one with -629.53 CR and the slow one with
/// -667.73 CR, and at every seed of the eight they differ (by 5 to 280 CR). With the draft's gap
/// of 30 ms, a walk of 1 and one lot, the two ended within 0.2 CR of each other at seven of the
/// eight seeds, and with a rule of one price the run grew to 1.2 million records.
pub fn market_lab() -> Scenario {
    let mut m = Market::new(
        "market-lab",
        180 * S,
        vec![
            flow("flow", MS, 25 * MS, 2),
            agent("market_maker", "maker", MS, "spread = 4\nsize = 5\n"),
            agent("trend_follower", "fast", MS, "n = 2\nsize = 4\n"),
            agent("trend_follower", "slow", 20 * MS, "n = 2\nsize = 4\n"),
        ],
    );
    m.changes = change(60 * S, "model-price", "price", "110.00CR")
        + &change(120 * S, "trading", "state", "halted")
        + &change(130 * S, "trading", "state", "open");
    m.scenario()
}
