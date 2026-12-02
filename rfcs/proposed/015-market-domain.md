# RFC 015 — Market domain: instruments, sessions, the venue and the flow as built-ins, the message contract, money, the core's findings

**Status.** Proposed 2026-12-02 by the architect, for release 0.5.0 (Phase 5 of the roadmap), on the scope the owner authorised on 2026-12-01 (decisions D1 to D6 of the scoping note, all option (a)). Before acceptance it is read by a design reviewer other than its author (D6). The third domain RFC; it enters the Host by the interface of RFC 008 section 2 with the additions of RFC 012 section 11, and **every place where it cannot is a finding against the core, in section 9, named before any code is written**. Companions: RFC 016 (the venue: matching, latency, limits, the flow, shocks, profit and loss) and RFC 017 (the market workspace).

**Tracks.** Requirements FIN-001, FIN-002, FIN-003, FIN-005, FIN-006, FIN-011, FIN-012, OBS-003, ARCH-006, DATA-010, ACT-011. Requirement IDs refer to `docs/src/requirements.md`.

**Touches.** The market domain's types, attributes, classes, built-ins and intervention kind; money written as quantities and carried as integers; the message layouts of the market contract and their guest library `florn-guest-market`; the `[market]` tables of the scenario and of the module manifest; the scheduled change that carries an intervention (finding C-1); the plots and inspectors of a domain whose values are integers (finding C-2); the codes of a new RFC 007 table 4.8.

## 1. What the market domain is for

A network scenario runs real protocol code over a simulated wire; a circuit scenario runs a real controller against a simulated plant. A market scenario runs real **trading strategies**, guests called **agents**, against a simulated **venue**: an exchange with one central limit order book, run by the Host. Around the agents is a seeded **flow**, Host code that sends orders as a model of the rest of the market. A learner writes or chooses an agent, sets its latency, runs, and reads its fills and its profit and loss beside the price.

**The market is a model, and florn says so.** The source study calls finance essentially simulation: there is no ground truth to emulate. The flow is a seeded model and not real behaviour, prices are in a neutral currency in the lab, and the story, the guide and the venue's inspector say both (RFC 017 rule 9). This extends the external design's section 7, "Limits of emulation, as stated to the user".

The domain is **discrete** (RFC 001 section 1.1): every value the Host computes is an integer, no floating point reaches the trace (FIN-012), and two runs are compared exactly, across Hosts too (`Domain::tolerance` is `None`). Phase 4's findings against the core reached nineteen, fourteen of them named only after acceptance. This RFC names its findings first (section 9), and the design review reads them before acceptance.

## 2. The domain and its types

**Rule 1.** The market domain is a crate of the Host core, `florn-domain-market`, implementing the `Domain` trait of RFC 008 rule 1 with the name `market`, declared by a scenario as `domains = ["core", "market"]`. Its class is **discrete**. (RFC 008 rule 1's example prefix `finance` reads `market`: the domain is the market; finance is the area of the requirements.)

**Rule 2.** One port type and one connection type:

| Type | Kind | Meaning |
|---|---|---|
| `market/session` | port | An actor's attachment to the venue: an agent's, a flow's, or one of the venue's own |
| `market/session` | connection | Exactly two `market/session` ports: one of the venue, and one of an agent or a flow. Messages travel both ways, each delayed by the session's `latency` |

A connection type and a port type may share a name (RFC 008 rule 8 routes by the field that holds it). A session with other than one venue port and one agent or flow port is `market.session-ports`; a port of another type is `market.port-type`; a `market/session` port on no session is `market.session-unconnected`, an error.

**Rule 3.** Attributes of a session (`attrs`), its limits per agent (decision D4) and its latency (decision D2):

| Attribute | Type | Default | Meaning |
|---|---|---|---|
| `latency` | time | **required** | The delay of every message on the session, either way (RFC 016 rule 2). At least one tick: `0s` is `market.latency-zero`. No default: a market without latency teaches the wrong lesson, and a silent zero would hide it |
| `max-order` | count (lots) | `100` | The largest quantity of one order |
| `max-position` | count (lots) | `1000` | The largest absolute position the agent may reach if all its open orders on one side fill (RFC 016 rule 7) |
| `max-open` | count | `100` | The most orders the agent may have resting at once |
| `max-in-flight` | count | `64` | The most messages from the agent travelling to the venue at once; more are not sent (RFC 016 rule 3) |

A count is a plain non-negative integer (RFC 004 rule 28); `max-order`, `max-open` and `max-in-flight` are at least 1. Unknown keys are `market.attr-unknown`, values of the wrong type `market.attr-type`, a missing `latency` `market.attr-missing`.

**Rule 4.** The scenario's `[market]` table (RFC 004 rule 22):

```toml
[market]
faulted-policy = "drop"            # or "stop-run" (RFC 001 rule 26); default "drop"
bar = "1s"                         # the span of a price bar (RFC 016 rule 12); whole ticks; default 1s

[[market.instruments]]             # exactly one in 0.5 (decision D1)
id = 1                             # 1 to 2^32 − 1; carried in every message
name = "ACME"                      # shown; 1 to 16 characters of [A-Z0-9-]
currency = "CR"                    # the unit of money; 1 to 8 characters of [A-Z]
price-step = "0.01CR"              # the price increment: every price is a whole number of steps
min-price = "0.01CR"               # at least one price step
max-price = "1000.00CR"            # at most 16,777,215 price steps (rule 6)
reference = "100.00CR"             # the flow's reference value at start; required when the scenario has a flow
```

A scenario that declares the domain needs the table and exactly one instrument: none or two is `market.instrument-count` (with `found` and `maximum`; the list form is kept so that a second instrument is no breaking change). A key the domain does not know is `market.key-unknown`, a value of the wrong form `market.key-value`, both naming the key.

**Rule 5.** Money. A price in a scenario is written as a quantity in the instrument's currency (`100.50CR`), never as a bare number (RFC 004 rule 24), and converted **exactly** to a whole number of **price steps** by the decimal arithmetic the core already uses for an `Integer` parameter with a declared unit (`crates/florn-admission/src/config.rs`): the currency must be the instrument's (`quantity.unknown-unit` naming the field), and a price that is not a whole number of price steps is `quantity.not-whole-unit`, naming the field, the value and the step. The instrument's key is `price-step`, not `tick`, and every text of the application says "price step" (呼値単位): florn's *tick* is the unit of logical time (RFC 001 rule 11), and one word must not mean two things to a learner. A currency symbol is not a registered unit: the domain registers none, so a currency cannot be confused with a physical quantity. A symbol that is a unit some declared domain registers (`A`, `V`) is `market.currency`, so that `5A` is never read two ways. An agent's money parameters use the same mechanism, declared in its module manifest as `type = "integer"` with `unit = "0.01CR"`: the agent receives price steps.

**Rule 6.** Prices and quantities inside the Host and across the contract are integers: a price is a signed 64-bit count of price steps, a quantity an unsigned 64-bit count of lots, and money (cash, profit and loss) a signed 64-bit count of price steps times lots, shown as that count times the price step in the currency. Their bounds are validated so that no computation can overflow (RFC 016 rule 11 shows the arithmetic): `min-price` is at least one price step and at most `max-price` (`market.price-bounds`), and **`max-price` is at most 16,777,215 price steps (2²⁴ − 1)**, so that every price is drawn exactly by a 32-bit float on the display path (finding C-2; RFC 017 rule 3). At a price step of 0.01, that is 167,772.15 units of currency.

## 3. Built-ins

**Rule 7.** Two built-in kinds (RFC 008 rule 19), each run by the domain with no instance, no budget and no quotas; their behaviour is RFC 016's:

| Built-in | Ports | Parameters (`config`) | Count in a scenario |
|---|---|---|---|
| `market/venue` | One `market/session` port per session, named by the scenario | none in 0.5 | Exactly one (`market.venue-count`) |
| `market/flow` | One `market/session` port | `every` (time, required): the mean gap between orders; `spread` (count of price steps, default 10): how far from the reference a resting order is placed at most; `size` (count of lots, default 10): the largest order; `market-share` (count per thousand, default 100): how many of its orders are market orders; `walk` (count of price steps, default 0): the largest move of the reference per order; `keep` (count, default 20): the most of its own orders resting at once | Any number |

A parameter outside its type or range is `market.param-type`, unknown `market.param-unknown`, missing `market.param-missing`, naming the actor and the key. A scenario with a flow and no `reference` on the instrument is `market.reference-missing`.

**Rule 8.** A built-in reports on fixed channels (RFC 012 rule 24's form; channel 0 is the log), frozen by a format test of the kit. Every field is an integer (FIN-012):

| Channel | Number | Reported by | Fields | Meaning |
|---|---|---|---|---|
| `trade` | 1 | `market/venue` | `price: s64`, `quantity: u64`, `buyer: u64`, `seller: u64`, `aggressor: u64` | One execution: the price in steps and the lots, the two actors' identities, and the incoming order's side (1 buy, 2 sell) |
| `bar` | 2 | `market/venue` | `span: u64`, `open: s64`, `high: s64`, `low: s64`, `close: s64`, `volume: u64`, `trades: u64` | The aggregate of a span with at least one trade (RFC 016 rule 12) |

These two are the domain's **results** (AUTO-004): what a learner compares and what the views read. The flow reports nothing; what it does is in its sends.

## 4. Time and classes

**Rule 9.** Classes of the market domain (RFC 001 rule 15), beside the core's 0 to 2, the network's 3 to 5 and the circuit's 6 to 8:

| Class | Name | Target | Origin | Meaning |
|---|---|---|---|---|
| 9 | `arrival` | The venue | The sending agent or flow | A message reaches the venue: an order or a cancel (RFC 016 rule 4) |
| 10 | `report` | An agent or a flow | The venue; the sender, for a `throttled` notice (RFC 016 rule 3) | A message reaches an agent: a report, market data, the instrument |
| 11 | `status` | The venue | The world | The venue tells every session the instrument and its trading state: once at start, and after a change of the trading state (RFC 016 rule 9) |

**Every arrival at the venue, an agent's or a flow's, is of the one class 9**, so that equal-time arrivals are ordered by the scenario's tie policy, which orders only within a class (RFC 001 rules 14 and 18). A scheduled change and an intervention are class 0 and so come **before** the arrivals of their instant (rule 12). A built-in's timer is the core's class 1 and comes before the arrivals of its instant too, which is how a price bar closes before the next span's first trade (RFC 016 rule 12).

**Rule 10.** The tie policy. RFC 001 section 4.2 names `by-seed` the market's default, because a fixed order makes the lower identity win every race. A scenario has one policy for all its domains, chosen by its `[order]` table, and the core's default is `by-identity` (finding C-4). The domain therefore does not change the core's default: a market scenario whose policy is `by-identity` gets the warning `market.tie-by-identity` at validation, saying who wins every race and how to choose `by-seed`. A warning and not a refusal: a learner may study the bias on purpose. The shipped market scenarios state `tie = "by-seed"`.

## 5. The contract: messages, not imports

**Rule 11.** An agent is a guest of the **core world** `florn:core/guest@0.1.0` with one port kind of type `market/session` (`min = 1`, `max = 1` in 0.5). **The market adds no WIT package and no import.** Every exchange with the venue is a message: the agent `send`s an order or a cancel on its session port, and receives reports, market data and the instrument through `on-message` on that port (RFC 002 rule 47: a domain contract may define messages). The reasons:

1. **Latency applies both ways.** A message takes the session's latency there and back; an import is answered at once, from the activation's starting state, which contradicts a venue at a distance.
2. **Replay readiness (FIN-011).** An agent sees only messages of the venue's layouts, each with an instrument id. A replay venue on the Native Host, fed from recorded market data, can send the same messages through the same sessions, and the agent cannot tell, by construction. Section 6 of RFC 016 states what a replay venue would have to send.
3. **No core change.** RFC 002 rule 47's recording import carries only an `f64`'s eight bytes (finding C-3), and none is needed.

The module manifest's `[market]` table (RFC 008 rule 16) declares `kind = "agent"`, the only kind of 0.5 (`market.kind-unknown` for another). A module with a `market/session` port kind and no `[market]` table is `market.not-agent`. **Every field of every telemetry channel the agent declares is an integer, a bool or text**: an `f64` field is `market.telemetry-float`, naming the module, the channel and the field, at module admission (`validate_module`). A report is in the trace, and FIN-012 allows no floating point there. A pricing or risk component (FIN-001) is an agent like any other in 0.5: it computes inside, in integers, and reports.

**Rule 12.** The message layouts, little-endian, each message a fixed size for its kind. They are the **contract of record** of the market (`contracts/florn-market/messages.md`, kept equal to this rule by a test of the kit, as a WIT contract is by RFC 002 rule 19). A header of eight bytes begins every message:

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
| 16 | `instrument` | 48 | 8 `min-price: i64`; 16 `max-price: i64`; 24 `max-order: u64`; 32 `max-position: u64` (the session's); 40 `status: u8` (1 open, 2 halted); 41 seven zero bytes |
| 17 | `rejected` | 24 | 8 `client-id: u64`; 16 `request: u8` (1 order, 2 cancel); 17 zero; 18 `reason: u16` (enumeration `market-rejection`); 20 four zero bytes |
| 18 | `rested` | 24 | 8 `client-id: u64`; 16 `quantity: u64`: what rests on the book |
| 19 | `filled` | 48 | 8 `client-id: u64`; 16 `price: i64`; 24 `quantity: u64`; 32 `remaining: u64`; 40 `liquidity: u8` (1 the order was resting, 2 it was incoming); 41 seven zero bytes |
| 20 | `cancelled` | 32 | 8 `client-id: u64`; 16 `quantity: u64`: what was cancelled; 24 `reason: u16` (enumeration `market-cancellation`); 26 six zero bytes |
| 21 | `market-data` | 64 | 8 `bid: i64`; 16 `bid-quantity: u64`; 24 `ask: i64`; 32 `ask-quantity: u64`; 40 `last: i64`; 48 `last-quantity: u64`; 56 `flags: u8` (bit 0 a bid, bit 1 an ask, bit 2 a last trade, bit 3 halted; an absent value's fields are zero); 57 seven zero bytes |
| 22 | `throttled` | 24 | 8 `dropped: u64`: how many of the agent's messages were not sent; 16 `first: u64`: the first one's `client-id` |

The enumerations, each a `u16` starting at 1, are RFC 016's rules 5 and 6. A zero byte that is not zero, an unknown kind, a size other than the kind's, or a side or type outside its values make a message **malformed**: the venue rejects it with the reason `malformed` and the `client-id` it could read, or zero (RFC 016 rule 4). The layouts are decoded by Host code with its own fuzz target (SEC-005), and the domain's `decode` shows them in the inspector (OBS-006).

**Rule 13.** The guest library `florn-guest-market`: typed `Order`, `Cancel` and `VenueMessage` with exact encoding and decoding of rule 12, a `Book` view of the last market data, and an `Agent` trait over the core SDK (`on_instrument`, `on_market_data`, `on_filled`, `on_rested`, `on_cancelled`, `on_rejected`, `on_throttled`, `on_timer`) with a macro `agent!`. No floating point in its interface. It is a public crate, published with the release.

**Rule 14.** The ladder of the market, shipped as SDK examples and conformance fixtures with recorded digests:

| Guest | What it does | What it proves |
|---|---|---|
| `market-maker` | Keeps one bid and one ask around the last mid price, `spread` price steps apart, and moves them when market data changes; reports `quote` (`bid: s64`, `ask: s64`, `position: s64`) | Resting orders, cancels, a position kept inside its limit |
| `trend-follower` | Buys after `n` rising bars of last prices it has seen, sells after `n` falling, with market orders of `size` lots | Market orders, latency's effect on a taker |
| `taker` | Sends a market order every `every` ticks, side by its random stream | The seeded randomness of a guest (RFC 001 rule 31) in a market |
| `crosser` | Rests an order, then sends one that would trade with it | Self-trade prevention (RFC 016 rule 8) |
| `flooder` | Sends `max-in-flight` + 1000 orders in one activation and again on every message | The throttle: its own messages are refused and the run goes on (RFC 016 rule 3) |
| `bad-layout` | Sends each malformed form of rule 12 | `malformed` rejections; the decoder's refusals |

**Rule 15.** The scenarios of the kit, each with its recorded digests under both Hosts and on every engine: `market-quiet` (a venue and one flow, no agent: the flow's model alone), `market-maker` (a venue, a flow and the market maker), `market-latency` (the trend follower twice, at 1 ms and at 20 ms latency, against a flow: the same strategy earns differently), `market-shock` (a flow, a market maker and two scheduled changes: the reference jumps, then trading halts and resumes), `self-trade` (`crosser`), `flood` (`flooder` beside a market maker that keeps quoting), `bad-layout`. The learning lab is `market-lab` (RFC 017 rule 8).

## 6. Changes and interventions

**Rule 16.** The market's intervention kind is `market`, addressed to the world `world:market`, with any of the content `reference` (a price, the instrument's reference value for the flows, RFC 016 rule 10) and `trading` (`"halted"` or `"open"`). A scheduled change addressed to `world:market` carries the same content: this is a **shock** (FIN-006). At its instant the domain sets the reference and the trading state (RFC 016 rule 9). Each key is checked at validation: an unknown key is `change.unsupported` as RFC 004 rule 20 requires; a price outside the bounds is `market.price-bounds`; `trading` of another value is `market.key-value`. A change or an intervention addressed to a session is `change.unsupported` in 0.5: a session's latency and limits are fixed for the run (decision D2).

**Rule 17.** The core's `message` intervention addressed to an agent is delivered through its session port at the next microstep, as if the venue had sent it, and is shown in the timeline as an intervention: a learner can feed an agent a report or market data to test it. Addressed to the venue or a flow, it is refused as `control.invalid` naming the target: the venue's arrivals come only through sessions, with their latency and limits.

**Rule 18.** A fault's policy (RFC 001 rule 26; ACT-011) is the `[market]` table's `faulted-policy`, default `drop`. A faulted agent handles nothing more; the venue cancels its resting orders when it next handles an arrival, with the reason `faulted`, and its position stays as it was (RFC 016 rule 9). Under `stop-run` the run ends with `actor-fault`.

## 7. Validation and codes

**Rule 19.** The domain validates at scenario load and at module admission (RFC 008 rule 1), each with a code in a new RFC 007 table 4.8. **The table's rows land in the same commit as the codes**, because the kit's catalogue test reads RFC 007 (`the_catalogue_is_the_rfc`). Parameters are fixed per code; every code has a test that produces it (RFC 007 section 8).

| Code | Parameters | Severity, scope, ends | When |
|---|---|---|---|
| `market.instrument-count` | `found: count`, `maximum: count` | error, file, command | Rule 4 |
| `market.key-unknown`, `market.key-value` | `key: name`, `expected: text` | error, field, command | A `[market]` or instrument key |
| `market.currency` | `symbol: text` | error, field, command | Rule 5 |
| `market.price-bounds` | `field: text`, `value: quantity`, `minimum: quantity`, `maximum: quantity` | error, field, command | Rule 6; a price in a change outside the bounds (rule 16) |
| `market.notional-bound` | `connection: name`, `key: name`, `maximum: count` | error, field, command | A limit that would let money leave its bound (RFC 016 rule 11) |
| `market.venue-count` | `found: count` | error, file, command | Rule 7 |
| `market.session-ports`, `market.port-type` | `connection: name`, `port: name`, `type: text` | error, connection, command | Rule 2 |
| `market.session-unconnected` | `actor: name`, `port: name` | error, port, command | Rule 2 |
| `market.attr-unknown`, `market.attr-type`, `market.attr-missing` | `connection: name`, `key: name`, `expected: text` | error, field, command | Rule 3 |
| `market.latency-zero` | `connection: name` | error, field, command | Rule 3 |
| `market.param-unknown`, `market.param-type`, `market.param-missing` | `actor: name`, `key: name`, `expected: text` | error, field, command | Rule 7 |
| `market.reference-missing` | — | error, file, command | Rule 7 |
| `market.not-agent`, `market.kind-unknown` | `module: name`, `kind: text` | error, file, command | Rule 11 |
| `market.telemetry-float` | `module: name`, `channel: name`, `field: name` | error, file, command | Rule 11 |
| `market.tie-by-identity` | — | warning, file, nothing | Rule 10 |
| `market.agent-faulted` | `actor: name`, `cancelled: count` | warning, actor, nothing | Rule 18, once per agent |
| `market.throttled` | `actor: name`, `dropped: count` | warning, actor, nothing | RFC 016 rule 3, the first time per agent; the inspector keeps the count |

New enumerations (RFC 007 section 4.5): `market-rejection` and `market-cancellation` (RFC 016 rules 5 and 6).

## 8. Checkpoint state

**Rule 20.** The domain's `export` is its whole state in the canonical encoding, a version byte first: the instrument's reference and trading state; the book (RFC 016 rule 13); every session's account and counters; the bar in progress; every flow's state and its open orders; the once-only marks of the warnings. A checkpoint restores in the other Host and the run continues with the same digest (RFC 009). `Domain::restore` gets a fuzz target (a Phase 4 carry-over, decision D5): bytes that are not a state of this domain return `false` and change nothing.

## 9. Findings against the core

The roadmap's purpose for a new domain: each row is a change the core needs, named here before the code, made by the handoff's first milestone (M1) and recorded here when done. A row found unnecessary is struck, not deleted. If the implementation finds another, it is added here first (RFC 000).

| # | Finding | Where | Change |
|---|---|---|---|
| C-1 | **A scheduled change cannot express most interventions.** A change is a payload for a connection or a world (RFC 004 rule 20); an intervention has a kind, a target and a content and may address an actor (`message`, `node`) or freeze a signal (`signal`). Release 0.4.1 refuses every change that would do nothing and keeps only what a change expresses (`KEPT_KINDS = ["link", "source"]`), but a learner still cannot keep a `message`, a `node` or a `signal` intervention, nor a market shock written as an intervention by kind | `florn-model` (`parse.rs`, the change), `florn-host` (`run/actions.rs`, `handle_intervention`), `florn-ui-model` (`keep_as_changes`) | A change may carry `kind`: with it, the change is **an intervention scheduled in the scenario**: `kind`, `target` (an actor, a connection or `world:<domain>`) and the content in `payload`, checked at load by the kind's domain as a request is (`check_intervention`, RFC 005 rule 26) and applied at its instant by the same path as an intervention, so that it has the same effect (RFC 008 rule 4). Without `kind`, RFC 004 rule 20 holds as amended in 0.4.1, unchanged. "Keep" then keeps every intervention, writing `kind`, and `KEPT_KINDS` goes. A kept intervention's draft is applied by loading it into a new run, and the guide says so. RFC 004 rule 20 and section 3.8 are amended with the code |
| C-2 | **Plots and inspectors are circuit-shaped and real-valued.** A series comes only from a circuit sensor's `probe` or a controller's `control` (RFC 014 rule 1); only `f64` fields are indexed (rule 3, `Domain::display_series`); units come from RFC 012 (rule 5); an inspected field is text or a real with its unit (RFC 012 finding F-12) | `florn-host` (`domain.rs`: `display_series`, `inspect`), `florn-control` (`display`, the `inspect` answer), `florn-ui-model` (series) | (a) **A domain declares the series it draws**: the built-in kind or the guest channel, the field, a label key and a unit; the circuit's rule 1 and 5 become the circuit's declarations. (b) An integer field (`s64`, `u64`) may be a series; its `sample` record carries the value as a 32-bit float, **which is exact below 2²⁴**: the market bounds prices so that every price is (rule 6), and a front end shows a value of magnitude 2²⁴ or more with "≈" (RFC 017 rule 3). The record and the stream's version are unchanged. The index of byte 1 counts the fields a series may be drawn from; the circuit's indexes stay as they are (a test). (c) **Every number shown as text is exact or marked**: a sample of an integer series below 2²⁴ in magnitude *is* the integer and may be shown; one at or above it is shown with "≈"; an inspector's numbers come from the state itself. (A real series keeps RFC 014's `f32` rounding, unchanged.) (d) An inspected field may be an **exact amount**: a signed 64-bit integer, a decimal scale (the price step, `0.01`) and a unit symbol, which the front end formats by decimal arithmetic, never through a float |
| C-3 | A recording import carries only an `f64`'s eight bytes (RFC 002 rule 47) | — | **Not needed**: the contract is messages (rule 11) |
| C-4 | **The tie policy's default is the core's**, `by-identity`, set by the scenario parser; RFC 001 section 4.2 names `by-seed` as the market's default, which nothing implements | `florn-model` (`parse.rs`) | **No core change**: the market warns (rule 10), and RFC 001 section 4.2 is noted that a domain's default is a recommendation the scenario states. Recorded so that the design review can choose otherwise |

## 10. Verification

| Property | Test |
|---|---|
| Discreteness | No `f32` or `f64` in `florn-domain-market` outside the display conversion of finding C-2 (b): a check of the kit over the crate's source; every shipped market scenario's digest equal under both Hosts and every engine |
| Money | `100.50CR` at a price step of `0.01CR` is 10050 steps; `100.505CR` is `quantity.not-whole-unit`; `100.50USD` is `quantity.unknown-unit`; a currency named `V` beside the circuit is `market.currency`; `max-price` of 16,777,216 price steps is `market.price-bounds` |
| Contract | `contracts/florn-market/messages.md` equals rule 12 (the test); every layout round-trips through `florn-guest-market` and the Host's decoder; the decoder's fuzz target runs in CI as the others do; `bad-layout` is rejected with `malformed` for each form |
| Telemetry | A module with an `f64` field in any channel is refused with `market.telemetry-float` at admission |
| Classes | At one instant, a shock (class 0), a bar's timer (class 1), arrivals (class 9), reports (class 10) and the venue's status (class 11) are handled in that order; equal-time arrivals of two agents follow the seed under `by-seed` and the identity under `by-identity` |
| Changes (C-1) | Every intervention kind of every domain (`message`, `link`, `node`, `source`, `signal`, `market`) kept from a run, saved, reloaded: the reloaded run applies it at its instant with the intervention's effect; a change with `kind` and the same change made as an intervention leave the same digest |
| Validation | Each code of rule 19 produced by a scenario or a module built to provoke it, in one pass |
| Checkpoint | Every market scenario of rule 15 restored at its half under the other Host continues with the same digest; the restore fuzz target never panics and refuses every mutated state it cannot read |
| Interface | `florn-domain-market` implements RFC 008 section 2 with the changes of section 9 and no other (the dependency check of RFC 005 rule 1) |

## Alternatives considered

| Alternative | Reason for rejection |
|---|---|
| A WIT package `florn:market` with typed imports (`submit-order`, `book`) | An import is answered at once, which contradicts latency; it needs a core change (C-3); and a replay venue would have to answer imports instead of sending messages |
| Floating-point prices | FIN-012 and RFC 001 rule 57; a price that is not a whole price step has no meaning on a real venue |
| Money as a registered unit with a dimension | Currencies do not convert into one another by a fixed factor; a currency is the instrument's, matched by its symbol (rule 5) |
| Several instruments in 0.5 | Decision D1. The instrument id in every message and the list form of the table keep the door open without a breaking change |
| The market's default tie policy applied by the core | One scenario has one policy for all its domains; a default that changes with the declared domains would surprise a person combining them. The warning says it where it matters (rule 10; finding C-4) |
| No latency default but `0s` allowed | A zero-delay session lets an agent answer a report within the same tick forever, which the kernel's microstep limit ends as a fault; at least one tick costs nothing and is closer to any real venue |

## Consequences for other RFCs and the requirements

Amendments to RFCs of `rfcs/done/` are made by the units that implement them.

| RFC | Must provide |
|---|---|
| 001 | Classes 9 to 11 (rule 9); section 4.2's market default read as a recommendation (C-4) |
| 002 | The market contract of record is messages (rule 12), the first contract of record that is not WIT; its equality test |
| 004 | Rule 20 and section 3.8: a change may carry `kind` (C-1); rule 22: the `[market]` table; rule 24: a price is written with its currency |
| 005 | C-2: series declared by a domain, integer series, the exact-amount inspection field; the kit's market rows; `florn-domain-market` and `florn-guest-market` in the layout |
| 006 | Section 7's maxima gain the market's bounds (`max-in-flight`, `max-open`, the book's size), each tested one above and one below; the threat model gains **guest bytes parsed by Host matching code** (rule 12's decoder) |
| 007 | Table 4.8 (rule 19); the enumerations `market-rejection` and `market-cancellation` |
| 008 | Rule 1's example prefix reads `market` |
| 009 | The domain's state in a checkpoint (rule 20) |
| Requirements | FIN-001, 002, 003, 005, 006, 011, 012 are this RFC with RFC 016; the glossary's *agent* is a market actor that trades (a venue and a flow are not agents), and *session* joins it (RFC 017 rule 11) |

## Open questions

| # | Question | To be decided by |
|---|---|---|
| 1 | Whether the session's default limits (rule 3) are right for the lab | The lab's pull request, from the run record's size and the story |
| 2 | Whether `market.tie-by-identity` should refuse rather than warn (C-4) | The design review |
