# RFC 015 — Market domain: instruments, sessions, the venue and the flow as built-ins, the message contract, money, the core's findings

**Status.** Proposed 2026-12-02 by the architect, for release 0.5.0 (Phase 5 of the roadmap), on the scope the owner authorised on 2026-12-01 (decisions D1 to D6 of the scoping note, all option (a)). **Amended 2026-12-02 after the design review of decision D6** (31 findings, R-1 to R-31): five more findings against the core (C-5 to C-9), C-4 struck, the agent's own world, the bounds of every limit, and the corrections of the text; then, after the reviewer's second pass (S-1 to S-12), publication once per tick, the faulted mark, the throttle's notice built at its instant, and the codes that no scenario can produce. The third domain RFC; it enters the Host by the interface of RFC 008 section 2 with the additions of RFC 012 section 11, and **every place where it cannot is a finding against the core, in section 9, named before any code is written**. Companions: RFC 016 (the venue: matching, latency, limits, the flow, shocks, profit and loss) and RFC 017 (the market workspace).

**Tracks.** Requirements FIN-001, FIN-002, FIN-003, FIN-005, FIN-006, FIN-011, FIN-012, OBS-003, SEC-005, ARCH-006, DATA-010, ACT-011. Requirement IDs refer to `docs/src/requirements.md`.

**Touches.** The market domain's types, attributes, classes, built-ins and intervention kind; money written as quantities and carried as integers; the agent's world and the message layouts of the market contract, with their guest library `florn-guest-market`; the `[market]` tables of the scenario and of the module manifest; the scheduled change that carries an intervention (C-1); plots and inspections of integers (C-2); what a domain hears of faults and may say from a delivery or a built-in (C-5); a built-in's quotas (C-6); a message to a built-in (C-7); exact conversion of money (C-8); the codes of a new RFC 007 table 4.8.

## 1. What the market domain is for

A network scenario runs real protocol code over a simulated wire; a circuit scenario runs a real controller against a simulated plant. A market scenario runs real **trading strategies**, guests called **agents**, against a simulated **venue**: an exchange with one central limit order book, run by the Host. Around the agents is a seeded **flow**, Host code that sends orders as a model of the rest of the market. A learner writes or chooses an agent, sets its latency, runs, and reads its fills and its profit and loss beside the price.

**The market is a model, and florn says so.** The source study calls finance essentially simulation: there is no ground truth to emulate. The flow is a seeded model and not real behaviour, prices are in a neutral currency in the lab, and the story, the guide and the venue's inspector say both (RFC 017 rule 9). This extends the external design's section 7, "Limits of emulation, as stated to the user".

The domain is **discrete** (RFC 001 section 1.1): every value the Host computes is an integer, no floating point reaches the trace (FIN-012), and two runs are compared exactly, across Hosts too (`Domain::tolerance` is `None`).

## 2. The domain and its types

**Rule 1.** The market domain is a crate of the Host core, `florn-domain-market`, implementing the `Domain` trait of RFC 008 rule 1 with the name `market`, declared by a scenario as `domains = ["core", "market"]`. Its class is **discrete**. (RFC 008 rule 1's example prefix `finance` reads `market`: the domain is the market; finance is the area of the requirements.)

**Rule 2.** One port type and one connection type:

| Type | Kind | Meaning |
|---|---|---|
| `market/session` | port | An actor's attachment to the venue: an agent's, a flow's, or one of the venue's own |
| `market/session` | connection | Exactly two `market/session` ports: one of the venue, and one of an agent or a flow. Messages travel both ways, each delayed by the session's `latency` |

The venue's port on a session is that session's port at the venue; the agent or flow on the other end is the session's **owner**. A session with other than one venue port and one agent or flow port is `market.session-ports`; a port of another type is `market.port-type`; a `market/session` port on no session is `market.session-unconnected`, an error.

**Rule 3.** Attributes of a session (`attrs`), its limits per agent (decision D4) and its latency (decision D2). Every limit has a maximum, so that the book, the queue and every activation are bounded at validation (SEC-005):

| Attribute | Type | Default | Range | Meaning |
|---|---|---|---|---|
| `latency` | time | **required** | at least one tick; twice it before the scenario's end | The delay of every message on the session, either way (RFC 016 rule 2). No default: a market without latency teaches the wrong lesson, and a silent zero would hide it |
| `max-order` | count of lots | `100` | 1 to 2³² − 1 | The largest quantity of one order |
| `max-position` | count of lots | `1000` | 1 to 2³² − 1 | The largest absolute position the owner may reach if all its open orders on one side fill (RFC 016 rule 7) |
| `max-open` | count | `100` | 1 to 1,000 | The most orders the owner may have resting at once |
| `max-in-flight` | count | `16` | 1 to 1,000 | The most messages from the owner travelling to the venue at once; more are not sent (RFC 016 rule 3) |

A count is a plain integer (RFC 004 rule 28). Over a scenario: at most **500 sessions**, the sum of `max-open` at most **20,000**, the sum of `max-in-flight` at most **5,000**, and the market's events at one instant within the scenario's `events-per-instant` by the formula of RFC 016 rule 13. A value outside its range is `market.limit-maximum` (`key`, `found`, `maximum`); the instant's bound is `market.instant-bound`. Unknown keys are `market.attr-unknown`, values of the wrong type `market.attr-type`, a missing `latency` `market.attr-missing`, a zero `market.latency-zero`, one whose double reaches the end `market.attr-type` naming `latency`.

**Rule 4.** The scenario's `[market]` table (RFC 004 rule 22):

```toml
[market]
faulted-policy = "drop"            # or "stop-run" (RFC 001 rule 26); default "drop"
bar = "1s"                         # the span of a price bar (RFC 016 rule 12); whole ticks, at least one, before the end; default 1s

[[market.instruments]]             # exactly one in 0.5 (decision D1)
id = 1                             # required; 1 to 2^32 − 1; carried in every message
name = "ACME"                      # required; shown; 1 to 16 characters of [A-Z0-9-]
currency = "CR"                    # required; the unit of money; 1 to 8 characters of [A-Z]
price-step = "0.01CR"              # required; every price is a whole number of steps
min-price = "0.01CR"               # required; at least one price step
max-price = "1000.00CR"            # required; at most 16,777,215 price steps (rule 6)
reference = "100.00CR"             # the flow's reference value at start; required when the scenario has a flow
```

A scenario that declares the domain needs the table and exactly one instrument: none or two is `market.instrument-count` (with `found` and `maximum`; the list form is kept so that a second instrument is no breaking change). A key the domain does not know is `market.key-unknown`, a value of the wrong form or a required key missing `market.key-value`, both naming the key.

**Rule 5.** Money. A price in a scenario is written as a quantity in the instrument's currency (`100.50CR`), never as a bare number (RFC 004 rule 24), and converted **exactly** to a whole number of **price steps** by the decimal arithmetic the core uses for an `Integer` parameter with a declared unit, made public for domains (finding C-8): a quantity in another currency is `quantity.unknown-unit`, and a price that is not a whole number of steps is `quantity.not-whole-unit`, naming the field, the value and the step. The instrument's key is `price-step`, not `tick`, and every text of the application says "price step" (呼値単位): florn's *tick* is the unit of logical time (RFC 001 rule 11), and one word must not mean two things to a learner.

A currency is a unit the market **reads and does not register** (an amendment of RFC 004 rule 27): it is never converted into anything else. A symbol that is a unit of the core (`B`, `KiB`, a time unit) or of a declared domain (`A`, `V`) is `market.currency`, so that `5A` is never read two ways.

An agent's money parameters are declared in its module manifest as `type = "integer"` with a currency unit such as `unit = "0.01CR"`, and the agent receives whole multiples of that unit. **That unit must be the instrument's price step exactly**, or the agent would be off by a factor without knowing it: the market checks every guest's manifest at start (the start hook, RFC 012 finding F-18) and refuses a **currency-unit parameter**, an `integer` parameter of a module of the market's world whose unit's symbol is neither a unit of the core nor one a declared domain registers, whose unit is not the instrument's `price-step`, with `market.param-unit`, naming the module, the parameter and the step. The start hook runs after the guests' `init`, so the agents have run `init` when the refusal comes; the run is refused whole and never starts, which is enough.

**Rule 6.** Prices and quantities inside the Host and across the contract are integers: a price is a signed 64-bit count of price steps, a quantity an unsigned 64-bit count of lots, and money (cash, profit and loss) a signed 64-bit count of price steps times lots, shown as that count times the price step in the currency. Their bounds are validated so that no computation can overflow (RFC 016 rule 11 shows the arithmetic): `min-price` is at least one price step and at most `max-price` (`market.price-bounds`), and **`max-price` is at most 16,777,215 price steps (2²⁴ − 1)**, so that every price is drawn exactly by a 32-bit float on the display path (finding C-2; RFC 017 rule 3). At a price step of 0.01, that is 167,772.15 units of currency.

## 3. Built-ins

**Rule 7.** Two built-in kinds (RFC 008 rule 19), each run by the domain with no instance and no budget. Their effects per activation are bounded by the Host's maxima (finding C-6), and the market's bounds keep every activation inside them (RFC 016 rule 13). Their behaviour is RFC 016's.

| Built-in | Ports | Parameters (`config`), each with its type | Count in a scenario |
|---|---|---|---|
| `market/venue` | One `market/session` port per session, named by the scenario | none in 0.5 | Exactly one (`market.venue-count`) |
| `market/flow` | One `market/session` port | `every` (time, required, at least one tick): the mean gap between orders; `spread` (integer, 1 to 1,000, default 10): the farthest a resting order is placed from the reference, in price steps; `size` (integer, 1 to the session's `max-order`, default 10): the largest order in lots; `market-share` (integer, 0 to 1,000, default 100): of every thousand orders, how many are market orders; `walk` (integer, 0 to 1,000, default 0): the largest move of the reference per order, in price steps; `keep` (integer, 1 to the session's `max-open`, default 20): the most of its own orders resting or in flight at once | Any number |

A parameter outside its type or range is `market.param-type`, unknown `market.param-unknown`, missing `market.param-missing`, naming the actor and the key. A scenario with a flow and no `reference` on the instrument is `market.reference-missing`.

**Rule 8.** A built-in reports on fixed channels (RFC 012 rule 24's form; channel 0 is the log), frozen by a format test of the kit. Every field is an integer (FIN-012):

| Channel | Number | Reported by | Fields | Meaning |
|---|---|---|---|---|
| `trade` | 1 | `market/venue` | `price: s64`, `quantity: u64`, `buyer: u64`, `seller: u64`, `aggressor-side: u64` | One execution: its price in steps, its lots, the two owners' identities, and the incoming order's side (1 buy, 2 sell) |
| `bar` | 2 | `market/venue` | `span: u64`, `open: s64`, `high: s64`, `low: s64`, `close: s64`, `volume: u64`, `trades: u64` | The aggregate of a span with at least one trade (RFC 016 rule 12) |

These two are the domain's **results** (AUTO-004): what a learner compares and what the views read. The flow reports nothing; what it does is in its sends.

## 4. Time and classes

**Rule 9.** Classes of the market domain (RFC 001 rule 15), beside the core's 0 to 2, the network's 3 to 5 and the circuit's 6 to 8:

| Class | Name | Event kind and target | Origin | Meaning |
|---|---|---|---|---|
| 9 | `arrival` | A message (`EventKind::Message`) on the venue's port of the session | The sending agent or flow | A message reaches the venue: an order or a cancel (RFC 016 rule 4) |
| 10 | `report` | A message on the owner's session port; for a `throttled` notice, a domain event for the owner, which the domain turns into the message at its instant (RFC 016 rule 3) | The venue; the session, for a `throttled` notice | A message reaches an agent or a flow: a report, market data, the instrument |
| 11 | `notice` | A domain event (`EventKind::Domain`) for the venue | The world | The venue acts on news from outside the book: a change of the trading state, an owner's fault (RFC 016 rule 9) |

**Every arrival at the venue, an agent's or a flow's, is of the one class 9**, so that equal-time arrivals are ordered by the scenario's tie policy, which orders only within a class (RFC 001 rules 14 and 18). A scheduled change is class 0 at microstep 0 and so comes **before** the arrivals of its tick, which are at microstep 0 too, since a latency is at least one tick. A built-in's timer is the core's class 1 and comes before the arrivals of its instant too, which is how a price bar closes before the next span's first trade (RFC 016 rule 12).

**Rule 10.** The tie policy. RFC 001 section 4.2 names `by-seed` the market's default, because a fixed order makes the lower identity win every race. Every scenario states its policy (`[order] tie` is required by RFC 004 section 3.3), so a "default" is what the shipped scenarios state, and every shipped market scenario states `tie = "by-seed"`. A market scenario that states `by-identity` gets the warning `market.tie-by-identity` at validation, saying who wins every race and how to choose `by-seed`. A warning and not a refusal: the author chose it, and a learner may study the bias on purpose.

## 5. The contract: messages over the agent's world

**Rule 11.** An agent is a guest of the world **`florn:market/agent@0.1.0`**, which includes the core world and **adds no import and no export**:

```wit
package florn:market@0.1.0;

/// A trading agent: the core world; everything it exchanges with the venue is a message of the
/// layouts of RFC 015 rule 12 on its `market/session` port.
world agent {
    include florn:core/guest@0.1.0;
}
```

The world exists for what it names, not for what it adds: the Host applies the `[market]` table's `faulted-policy` by world (RFC 012 finding F-14), and a guest of the core world would never receive it; admission records which version of the market contract a module was built for; and the market's checks on modules (`market.telemetry-float`, `market.param-unit`) apply to the modules of this world and no other; the one exception is `market.not-agent`, which looks at every module for a `market/session` port kind. Its version is the version of the message layouts: a layout that changes is a new version of the world, and a module that names another is refused at admission as any unknown world is. Admission takes the world from the module's manifest, which `agent!` writes: the binary's contract identity is the core's, so the version is the manifest's word, as for every world that adds nothing. The module manifest's `[market]` table declares `kind = "agent"`, the only kind of 0.5 (`market.kind-unknown` for another); a module of this world without the table, or a module with a `market/session` port kind of another world, is `market.not-agent`. The agent has one port kind of type `market/session` with `min = 1` and `max = 1`.

Every exchange with the venue is a message (RFC 002 rule 47: a domain contract may define messages): the agent `send`s an order or a cancel on its session port, and receives reports, market data and the instrument through `on-message` on that port. The reasons:

1. **Latency applies both ways.** A message takes the session's latency there and back; an import is answered at once, from the activation's starting state, which contradicts a venue at a distance.
2. **Replay readiness (FIN-011).** An agent sees only messages of the venue's layouts, each with an instrument id. A replay venue on the Native Host, fed from recorded market data, could send the same messages through the same sessions, and the agent could not tell (RFC 016 rule 16).
3. **No core change.** RFC 002 rule 47's recording import carries only an `f64`'s eight bytes (finding C-3), and none is needed.

**Every field of every telemetry channel an agent declares is an integer, a bool or text**: an `f64` field is `market.telemetry-float`, naming the module, the channel and the field, at module admission (`validate_module`, which the market applies to modules of its world only). A report is in the trace, and FIN-012 allows no floating point there. A pricing or risk component (FIN-001) is an agent like any other in 0.5: it computes inside, in integers, and reports.

**Rule 12.** The message layouts, little-endian, each message a fixed size for its kind. They are part of the **contract of record** of the market (`contracts/florn-market/messages.md`, with the WIT of rule 11 in `contracts/florn-market/wit/market.wit`, each kept equal to this text by a test of the kit, as RFC 002 rule 19 requires). A header of eight bytes begins every message:

| Offset | Size | Field |
|---|---|---|
| 0 | 1 | `layout`: 1 |
| 1 | 1 | `kind` |
| 2 | 2 | zero |
| 4 | 4 | `instrument`: the instrument's id |

Agent to venue:

| Kind | Name | Size | Fields after the header |
|---|---|---|---|
| 1 | `order` | 40 | 8 `client-id: u64`; 16 `side: u8` (1 buy, 2 sell); 17 `type: u8` (1 limit, 2 market); 18 six zero bytes; 24 `price: i64` (price steps; zero for a market order); 32 `quantity: u64` (lots) |
| 2 | `cancel` | 16 | 8 `client-id: u64` |

Venue to agent:

| Kind | Name | Size | Fields after the header |
|---|---|---|---|
| 16 | `instrument` | 64 | 8 `min-price: i64`; 16 `max-price: i64`; 24 `max-order: u64`; 32 `max-position: u64`; 40 `max-open: u64`; 48 `max-in-flight: u64` (the session's limits); 56 `status: u8` (1 open, 2 halted); 57 seven zero bytes |
| 17 | `rejected` | 24 | 8 `client-id: u64`; 16 `request: u8` (1 order, 2 cancel, 0 unreadable); 17 zero; 18 `reason: u16` (enumeration `market-rejection`); 20 four zero bytes |
| 18 | `rested` | 24 | 8 `client-id: u64`; 16 `quantity: u64`: what rests on the book |
| 19 | `filled` | 48 | 8 `client-id: u64`; 16 `price: i64`; 24 `quantity: u64`; 32 `remaining: u64`; 40 `liquidity: u8` (1 the order was resting, 2 it was incoming); 41 seven zero bytes |
| 20 | `cancelled` | 32 | 8 `client-id: u64`; 16 `quantity: u64`: what was cancelled; 24 `reason: u16` (enumeration `market-cancellation`); 26 six zero bytes |
| 21 | `market-data` | 64 | 8 `bid: i64`; 16 `bid-quantity: u64`; 24 `ask: i64`; 32 `ask-quantity: u64`; 40 `last: i64`; 48 `last-quantity: u64`; 56 `flags: u8` (bit 0 a bid, bit 1 an ask, bit 2 a last trade, bit 3 halted; an absent value's fields are zero); 57 seven zero bytes |
| 22 | `throttled` | 40 | 8 `dropped: u64`: how many of this activation's messages were not sent; 16 `first: u64` and 24 `last: u64`: the first and last of them by `client-id` (for a cancel, the order's); 32 `total: u64`: how many the session has not sent so far in the run |

The enumerations, each a `u16` starting at 1, are RFC 016's rules 5 and 6. A message is **malformed** when its `layout` is not 1, a zero byte is not zero, its kind is unknown, its size is not the kind's, a side or type is outside its values, or a market order's price is not zero. The venue rejects it with the reason `malformed`, the `request` its kind gives (0 for an unknown kind) and the `client-id` it could read, or zero (RFC 016 rule 4). The layouts are decoded by Host code with its own fuzz target (SEC-005), and the domain's `decode` shows them in the inspector (OBS-006).

**Rule 13.** The guest library `florn-guest-market`: typed `Order`, `Cancel` and `VenueMessage` with exact encoding and decoding of rule 12, a view of the last market data and the session's limits, and an `Agent` trait over the core SDK (`on_instrument`, `on_market_data`, `on_filled`, `on_rested`, `on_cancelled`, `on_rejected`, `on_throttled`, `on_timer`) with a macro `agent!` that declares the world of rule 11. No floating point in its interface. It is a public crate, published with the release.

**Rule 14.** The ladder of the market, shipped as SDK examples and conformance fixtures with recorded digests:

| Guest | What it does | What it proves |
|---|---|---|
| `market-maker` | Keeps one bid and one ask around the last mid price, `spread` price steps apart, and moves them when market data changes; reports `quote` (`bid: s64`, `ask: s64`, `position: s64`) | Resting orders, cancels, a position kept inside its limit |
| `trend-follower` | Buys after `n` rising bars of last prices it has seen, sells after `n` falling, with market orders of `size` lots | Market orders; latency's effect on a taker |
| `taker` | Sends a market order every `every` ticks, side by its random stream | The seeded randomness of a guest (RFC 001 rule 31) in a market |
| `crosser` | Rests an order, then sends one that would trade with it | Self-trade prevention (RFC 016 rule 8) |
| `flooder` | Sends `max-in-flight` + 100 orders in each activation, on its timer and on every message, which is under the core's 1,000 effects per activation | The throttle: it stays alive, its excess is not sent, and the run reaches its end (RFC 016 rule 3) |
| `bad-layout` | Sends each malformed form of rule 12 | `malformed` rejections; the decoder's refusals |

**Rule 15.** The scenarios of the kit, each with its recorded digests under both Hosts and on every engine: `market-quiet` (a venue and one flow, no agent: the flow's model alone), `market-maker` (a venue, a flow and the market maker), `market-latency` (the trend follower twice, at 1 ms and at 20 ms latency, against a flow: the same strategy earns differently), `market-shock` (a flow, a market maker and two scheduled changes: the reference jumps, then trading halts and resumes), `self-trade` (`crosser`), `flood` (`flooder` beside a market maker that keeps quoting), `bad-layout`, `agent-fault` (an agent that traps after resting orders, under `drop`; and its `stop-run` twin, which ends with `actor-fault`). The learning lab is `market-lab` (RFC 017 rule 8).

## 6. Changes and interventions

**Rule 16.** The market's intervention kind is `market`, addressed to the world `world:market`, with any of the content `reference` (a price, the instrument's reference value for the flows, RFC 016 rule 10) and `trading` (`"halted"` or `"open"`). A scheduled change addressed to `world:market` carries the same content: this is a **shock** (FIN-006). At its instant the domain sets the reference and the trading state (RFC 016 rule 9). Each key is checked at validation and at request: an unknown key is `change.unsupported` (`control.invalid` for a request), as RFC 004 rule 20 requires; `reference` in a scenario without a flow changes nothing anyone reads and is refused the same way; a price outside the bounds is `market.price-bounds`; `trading` of another value is `market.key-value`. A change or an intervention addressed to a session is `change.unsupported` in 0.5: a session's latency and limits are fixed for the run (decision D2).

**Rule 17.** The core's `message` intervention addressed to an agent is delivered through its session port at the next microstep, as if the venue had sent it, and is shown in the timeline as an intervention: a learner can feed an agent a report or market data to test it. Addressed to the venue or a flow it is refused as `control.invalid` naming the target, because the venue's arrivals come only through sessions, with their latency and limits. Today the core accepts a `message` to any built-in; the refusal is finding C-7.

**Rule 18.** A fault's policy (RFC 001 rule 26; ACT-011) is the `[market]` table's `faulted-policy`, default `drop`, applied to the agents through their world (rule 11). When an agent faults, the domain is told at the fault (finding C-5) and **marks its session faulted at once**, so that no later arrival can fill its resting orders; a class-11 `notice` for the venue on the next microstep then cancels them with the reason `faulted`, and `market.agent-faulted` is written once (RFC 016 rule 9). Its position stays as it was at the fault. Under `stop-run` the run ends with `actor-fault`. A fault of a market **built-in** is a defect of the Host: the core ends the run with `host-fault` and `run.builtin-faulted` naming it, never a market that has silently stopped (finding C-6).

## 7. Validation and codes

**Rule 19.** The domain validates at scenario load, at module admission and in its start hook (RFC 008 rule 1), each with a code in a new RFC 007 table 4.8; `market` is a new area of RFC 007 rule 4. **The table's rows land in the same commit as the codes**, because the kit's catalogue test reads RFC 007 (`the_catalogue_is_the_rfc`). Parameters are fixed per code; every code has a test that produces it (RFC 007 section 8).

| Code | Parameters | Severity, scope, ends | When |
|---|---|---|---|
| `market.instrument-count` | `found: count`, `maximum: count` | error, file, command | Rule 4 |
| `market.key-unknown`, `market.key-value` | `key: name`, `expected: text` | error, field, command | A `[market]` or instrument key |
| `market.currency` | `symbol: name` | error, field, command | Rule 5 |
| `market.price-bounds` | `field: text`, `value: quantity`, `minimum: quantity`, `maximum: quantity` | error, field, command | Rule 6; a price in a change outside the bounds (rule 16) |
| `market.limit-maximum` | `key: name`, `found: count`, `maximum: count` | error, field, command | Rule 3 |
| `market.instant-bound` | `needed: count`, `limit: count` | error, file, command | Rule 3; RFC 016 rule 13 |
| `market.venue-count` | `found: count` | error, file, command | Rule 7 |
| `market.session-ports`, `market.port-type` | `connection: name`, `port: name`, `type: text` | error, connection, command | Rule 2 |
| `market.session-unconnected` | `actor: name`, `port: name` | error, port, command | Rule 2 |
| `market.attr-unknown`, `market.attr-type`, `market.attr-missing` | `connection: name`, `key: name`, `expected: text` | error, field, command | Rule 3 |
| `market.latency-zero` | `connection: name` | error, field, command | Rule 3 |
| `market.param-unknown`, `market.param-type`, `market.param-missing` | `actor: name`, `key: name`, `expected: text` | error, field, command | Rule 7 |
| `market.param-unit` | `module: name`, `key: name`, `expected: text` | error, file, command | Rule 5, from the start hook |
| `market.reference-missing` | — | error, file, command | Rule 7 |
| `market.not-agent`, `market.kind-unknown` | `module: name`, `kind: text` | error, file, command | Rule 11 |
| `market.telemetry-float` | `module: name`, `channel: name`, `field: name` | error, file, command | Rule 11 |
| `market.tie-by-identity` | — | warning, file, nothing | Rule 10 |
| `market.agent-faulted` | `actor: name`, `cancelled: count` | warning, actor, nothing | Rule 18, once per agent |
| `market.throttled` | `actor: name`, `total: count` | warning, actor, nothing | RFC 016 rule 3, the first time per session; the inspector keeps the count |
| `market.arithmetic` | `operation: text` | error, run, run | RFC 016 rule 11; a defect of the Host. **No valid scenario produces it**: it is the one exception of the table to RFC 007 section 8, produced by a fault-injection switch of the domain crate's tests, as the table says |

New enumerations (RFC 007 section 4.5): `market-rejection` and `market-cancellation` (RFC 016 rules 5 and 6).

## 8. Checkpoint state

**Rule 20.** The domain's `export` is its whole state in the canonical encoding, a version byte first, with the contents RFC 016 rule 17 lists (one list, kept there). A checkpoint restores in the other Host and the run continues with the same digest (RFC 009). `Domain::restore` gets a fuzz target (a Phase 4 carry-over, decision D5): bytes that are not a state of this domain return `false` and change nothing.

## 9. Findings against the core

The roadmap's purpose for a new domain: each row is a change the core needs, named here before the code, made by the handoff's first milestone (M1) and recorded here when done. A row found unnecessary is struck, not deleted. If the implementation finds another, it is added here first (RFC 000). C-5 to C-9 were found by the design review (R-1 to R-6), each verified in the code named.

| # | Finding | Where | Change |
|---|---|---|---|
| C-1 | **A scheduled change cannot express most interventions.** A change is a payload for a connection or a world (RFC 004 rule 20); an intervention has a kind, a target and a content and may address an actor (`message`, `node`) or freeze a signal (`signal`). Release 0.4.1 refuses every change that would do nothing and keeps only what a change expresses (`KEPT_KINDS = ["link", "source"]`, `florn-ui-model/src/lib.rs`), so a learner cannot keep a `message`, `node`, `signal` or `market` intervention | `florn-model` (`parse.rs`, the change), `florn-host` (`run/actions.rs`, `handle_intervention`), `florn-ui-model` (`keep_as_changes`) | A change may carry `kind`: with it, the change is **an intervention scheduled in the scenario**: `kind`, `target` (an actor, a connection or `world:<domain>`) and the content in `payload`, checked at load by the kind's domain as a request is (`check_intervention`, RFC 005 rule 26) and applied at its instant by the same path as an intervention. A `message` writes its port by name and its payload as hexadecimal text. Without `kind`, RFC 004 rule 20 holds unchanged. "Keep" keeps every intervention, writing `kind`, and `KEPT_KINDS` goes. **What is the same and what is not**: a kept intervention has the same effect on the actors, but it is a change, not an intervention, in the trace (its origin and record differ, so the digest differs), and **it acts at the start of its tick**, microstep 0, before that tick's other events. An intervention requested for a later tick is placed there too (RFC 001 rule 34), so keeping it changes nothing; one applied at once landed at the next microstep, after the arrivals of its instant, and kept it moves before them. The keep dialog says so for the second kind, and only for it, and the guide says so for both, in both languages. RFC 004 rule 20 and section 3.8 are amended with the code |
| C-2 | **Plots and inspections are circuit-shaped and real-valued.** A series comes only from a circuit sensor's `probe` or a controller's `control` (RFC 014 rule 1); only `f64` fields are indexed (rule 3, `Domain::display_series`); units come from RFC 012 (rule 5); an inspected field is text or a real with its unit, in a flat list (`florn-control/src/message.rs`) | `florn-host` (`domain.rs`: `display_series`, `inspect`), `florn-control` (`display`, the `inspect` answer), `florn-ui-model` (series) | (a) **A domain declares the series it draws**: the built-in kind or the guest channel, the field, a label key and a unit; RFC 014 rules 1 and 5 become the circuit's declarations. (b) An integer field (`s64`, `u64`) may be a series; its `sample` record carries the value as a 32-bit float, **which is the integer itself below 2²⁴**: the market bounds prices so that every price is (rule 6). The record and the stream's version are unchanged. The index of byte 1 counts the fields a series may be drawn from; the circuit's indexes stay as they are (a test). (c) **Every number shown as text is exact or marked**: an integer below 2²⁴ in magnitude drawn from a sample is shown as it is, one at or above it with "≈"; a real series keeps RFC 014's `f32` rounding. (d) An inspected field may be an **exact amount**: a signed 64-bit integer, a decimal scale (the price step, `0.01`) and a unit symbol, formatted by the front end with decimal arithmetic, never through a float. (e) An inspected field may be a **table**: named columns and rows of fields (text, real or amount), so that the book's levels and a row per session are data, not names to parse |
| C-3 | A recording import carries only an `f64`'s eight bytes (RFC 002 rule 47) | — | **Not needed**: the contract is messages (rule 11) |
| C-4 | ~~The tie policy's default is the core's.~~ **Struck** (review R-8): `[order] tie` is required by the parser (`florn-model/src/parse.rs`), so no scenario has a default to change; rule 10 warns on an explicit `by-identity` | — | — |
| C-5 | **A domain hears of a fault only through `deliver`, and cannot speak from a delivery or a built-in.** The set of faulted actors reaches a domain only as an argument of `deliver`; `builtin` returns nothing and `deliver` returns only deliveries, so neither can write a notification; a domain can end a run only for `non-convergence`, `actor-fault` or a `run-limit` | `florn-host` (`domain.rs`: `deliver`, `builtin`, `EndRequest`; `run/activation.rs`: `faulted`; `run/actions.rs`) | (a) `Domain::faulted(now, actor) -> Vec<Action>`, called by the Host when an actor of the domain's types faults, so that the domain acts at the fault (the market marks the session at once, rule 18) and keeps no copy of the faulted set. (b) A domain's notifications from `deliver` and `builtin` are collected as `end_requested` is: a `Domain::take_notices()` read after every commit and every event. (c) `EndRequest::HostFault` with its notification, ending the run with `host-fault`, for a defect a domain detects (`market.arithmetic`). (d) A delivery addressed back to its own sender draws no `flight` record: it does not travel toward anyone |
| C-6 | **A built-in has a guest's default quotas.** Its sink is made with `Quotas::default()` (`run/start.rs`): 1,000 effects and 16 KiB of telemetry per activation, though RFC 008 rule 19 says a built-in has none. A refused commit faults the built-in, the Host then skips it, and the run goes on | `florn-host` (`run/start.rs`, `run/activation.rs`) | A built-in's quotas are the **Host's maxima** of RFC 003 (100,000 effects, 16 MiB of telemetry per activation), and RFC 008 rule 19 is amended to say so; a domain whose built-ins could exceed them bounds their work at validation (RFC 016 rule 13). A built-in that faults, in any domain, ends the run with `host-fault` and a new core code `run.builtin-faulted` (`actor: name`, `reason: text`; error, run, run), never silently; a domain may add its own notification. Like `market.arithmetic`, no valid scenario produces it, and it is produced by a fault-injection switch of the kit |
| C-7 | **A `message` intervention to a built-in is accepted** (`run/actions.rs`: only the target's liveness is checked) and reaches it as `BuiltinEvent::Message`, which carries no class: the venue cannot tell it from an arrival, and it would bypass latency and the throttle | `florn-host` (`run/actions.rs`), `domain.rs` | `Domain::accepts_message(actor) -> bool`, default `false`: a `message` to a built-in whose domain does not accept it is refused with `control.invalid` naming the target, at request and, for C-1's scheduled form, at load. **No built-in of 0.5 accepts one**: the network's `blackhole` and the circuit's built-ins ignore a `message` today (they act on their domain's events only), so accepting one is an input that does nothing, which RFC 004 rule 20 refuses for changes. A test asserts the refusal in all three domains, and RFC 008 rule 14 is noted |
| C-8 | **The exact conversion of an integer quantity is private** (`whole_quotient`, `florn-admission/src/config.rs`); the public helper for domains, `quantity_si`, returns an `f64` | `florn-admission`, `florn-host` (`domain.rs`) | A public `quantity_whole(field, text, step)` beside `quantity_si`, with the same refusals (`quantity.unknown-unit`, `quantity.not-whole-unit`) |
| C-9 | **The scenario's fault policy is applied by world**, so a guest of the core world never receives a domain's policy (`run/start.rs`, `world_policy`; `domains_of_world` is empty for the core world) | — | **No core change**: the agent has its own world (rule 11). Recorded so that a later domain whose guests are of the core world is not caught by it; the test is rule 15's `agent-fault` under `stop-run` |

## 10. Verification

| Property | Test |
|---|---|
| Discreteness | No `f32` or `f64` in `florn-domain-market` outside the display conversion of finding C-2 (b): a check of the kit over the crate's source; every shipped market scenario's digest equal under both Hosts and every engine |
| Money | `100.50CR` at a price step of `0.01CR` is 10050 steps; `100.505CR` is `quantity.not-whole-unit`; `100.50USD` is `quantity.unknown-unit`; a currency named `V` beside the circuit, or `B`, is `market.currency`; `max-price` of 16,777,216 price steps is `market.price-bounds`; an agent parameter in `0.05CR` against a step of `0.01CR` is `market.param-unit` |
| Contract | `messages.md` and `market.wit` equal rule 12 and rule 11 (the tests); every layout round-trips through `florn-guest-market` and the Host's decoder; the decoder's fuzz target runs in CI as the others do; `bad-layout` is rejected with `malformed` for each form |
| Agent's world | A market agent module is admitted under `florn:market/agent@0.1.0`; a module of the core world with a session port is `market.not-agent`; an agent with an `f64` field is `market.telemetry-float`, and a non-market module with one beside it is admitted |
| Faults | `agent-fault`: after the fault no arrival fills the agent's resting orders, even one at the same instant; they are cancelled with `faulted` at the next microstep, and `market.agent-faulted` is written once; its `stop-run` twin ends with `actor-fault` (C-9) |
| Classes | At one instant, a shock (class 0), a bar's timer (class 1), arrivals (class 9) and reports (class 10) are handled in that order; equal-time arrivals of two agents follow the seed under `by-seed` and the identity under `by-identity` |
| Changes (C-1) | Every intervention kind of every domain (`message`, `link`, `node`, `source`, `signal`, `market`) kept from a run, saved, reloaded: the reloaded run applies it at the start of its tick with the intervention's effect on the actors' records; one requested for a later tick and kept leaves the actors' records as they were; a `message` round-trips its port and bytes through the TOML |
| Built-ins (C-6, C-7) | A venue activation of the largest work rule 3's bounds allow commits; a built-in faulted by the kit's fault-injection switch ends the run with `run.builtin-faulted`; a `message` intervention to any built-in of the three domains is refused with `control.invalid` |
| Validation | Each code of rule 19 produced by a scenario or a module built to provoke it, in one pass; each maximum of rule 3 one above and one below |
| Checkpoint | Every market scenario of rule 15 restored at its half, and at a flow's mid-run, under the other Host continues with the same digest; the restore fuzz target never panics and refuses every mutated state it cannot read |
| Interface | `florn-domain-market` implements RFC 008 section 2 with the changes of section 9 and no other (the dependency check of RFC 005 rule 1) |

## Alternatives considered

| Alternative | Reason for rejection |
|---|---|
| A WIT package with typed imports (`submit-order`, `book`) | An import is answered at once, which contradicts latency; it needs a core change (C-3); and a replay venue would have to answer imports instead of sending messages |
| Agents of the core world, with no market world (the first text) | The fault policy is applied by world and would never reach them (C-9); admission could not say which version of the layouts a module was built for; the market's module checks would reach every module of a scenario. A world that adds nothing names all three |
| Floating-point prices | FIN-012 and RFC 001 rule 57; a price that is not a whole price step has no meaning on a real venue |
| Money as a registered unit with a dimension | Currencies do not convert into one another by a fixed factor; a currency is the instrument's, matched by its symbol (rule 5) |
| A reserved unit (`step`) for agents' money parameters | It would be a unit only the market understands, in a manifest every domain reads; requiring the instrument's own step says the same and is checked |
| Several instruments in 0.5 | Decision D1. The instrument id in every message and the list form of the table keep the door open without a breaking change |
| Limits without maxima | SEC-005: every allocation sized by input is bounded; the book, the queue and an activation's work are bounded at validation only if every limit is |
| `0s` latency allowed | A zero-delay session lets an agent answer a report within the same tick forever, which the kernel's microstep limit ends as a fault; at least one tick costs nothing and is closer to any real venue |

## Consequences for other RFCs and the requirements

Amendments to RFCs of `rfcs/done/` are made by the units that implement them.

| RFC | Must provide |
|---|---|
| 001 | Classes 9 to 11 (rule 9); section 4.2's market default read as the policy the shipped scenarios state (rule 10) |
| 002 | The contract of record `florn:market@0.1.0` (rule 11) and the message layouts beside it (rule 12), with their equality tests |
| 003 | A built-in's quotas are the Host's maxima (C-6) |
| 004 | Rule 20 and section 3.8: a change may carry `kind` (C-1); rule 22: the `[market]` table; rule 24: a price is written with its currency; rule 27: a currency is read by the market and registered by no one (rule 5) |
| 005 | C-2: series declared by a domain, integer series, exact amounts and tables in an inspection; C-5's hooks; C-7's check; the kit's market rows; `florn-domain-market` and `florn-guest-market` in the layout |
| 006 | Section 7's maxima gain the market's (rule 3), each tested one above and one below; the threat model gains **guest bytes parsed by Host matching code** (rule 12's decoder) |
| 007 | The area `market` (rule 4); table 4.8 (rule 19), with `market.arithmetic` recorded as the exception to section 8 that a fault-injection switch produces; the core code `run.builtin-faulted` (C-6), the same exception; the enumerations `market-rejection` and `market-cancellation` |
| 008 | Rule 1's example prefix reads `market`; rule 19: a built-in's quotas (C-6); the new operations of C-5 and C-7 in rule 1's table |
| 009 | The domain's state in a checkpoint (rule 20) |
| Requirements | FIN-001, 002, 003, 005, 006, 011, 012 are this RFC with RFC 016; the glossary's *agent* is a market actor that trades (a venue and a flow are not agents), and *session* joins it (RFC 017 rule 11) |

## Open questions

| # | Question | To be decided by |
|---|---|---|
| 1 | Whether the session's default limits (rule 3) are right for the lab | The lab's pull request, from the run record's size and the story |
| 2 | ~~Whether `market.tie-by-identity` should refuse rather than warn~~ | **Decided** by the design review (R-8): a warning, since the policy is always the author's explicit choice |
