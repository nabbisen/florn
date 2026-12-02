# RFC 016 — The market venue: latency, arrivals, the order book and matching, self-trades, limits, the flow, shocks, money and its bounds, price bars

**Status.** Proposed 2026-12-02 by the architect, for release 0.5.0 (Phase 5), with RFC 015 (the domain and the contract) and RFC 017 (the workspace). Decisions D1 to D4 of the scoping note, authorised by the owner on 2026-12-01, are rules 7, 8 and 2 here. Before acceptance it is read by a design reviewer other than its author (D6); after implementation the matching engine is checked by a verifier against the hand-worked cases of section 9.

**Tracks.** Requirements FIN-003, FIN-004, FIN-005, FIN-006, FIN-008, FIN-011, FIN-012, OBS-003, SEC-005.

**Touches.** What `florn-domain-market` does with a send on a session, an arrival at the venue, a timer of the venue or a flow, a shock; the venue's book and accounts; the flow's model; the bounds that make overflow impossible; the bars the views draw; the run-time codes of RFC 007 table 4.8.

## 1. The venue's state

**Rule 1.** The venue holds, for its one instrument: the **trading state** (open or halted) and the **reference value** (the flows' model of a fair price, rule 10); the **book**, two sides of price levels, bids from the highest price and asks from the lowest, each level a queue of resting orders in arrival order; the **last trade** (price and quantity), absent until the first; the **bar in progress** (rule 12); and for each session an **account**: position (lots, signed), cash (money, signed), its resting orders by `client-id`, the open quantity on each side, the messages in flight to the venue, and the count of messages not sent. All are integers. A resting order is its owner's session, `client-id`, side, price and remaining quantity.

## 2. Latency

**Rule 2.** A message on a session takes the session's `latency` (RFC 015 rule 3), whichever way it travels (decision D2). When an agent's or a flow's activation commits a `send` on its session port, the domain delivers it to the venue's port of that session `latency` ticks later as an event of class 9, `arrival`; when the venue sends on one of its ports, the domain delivers it to the other end `latency` ticks later as an event of class 10, `report`. The payload is unchanged. A send on a port on no session cannot happen (validation refuses it, RFC 015 rule 2). A delivery to an actor that has faulted is dropped (RFC 008 rule 5's form), and nothing else is told. Every delivery with a delay is a `flight` record on the display stream, as a network frame is (RFC 005 rule 14), so that a message is seen travelling.

## 3. The throttle

**Rule 3.** An agent's activation may record up to `effects-per-activation` sends (RFC 003), and every message the venue answers may trigger another activation, so an agent that sends many messages on every message it receives would fill the kernel's queue and end the whole run. The session prevents it. The domain counts the messages in flight from each agent or flow to the venue; a send that would make more than the session's `max-in-flight` **is not delivered**, and the venue never sees it. The first such send of an instant schedules one `throttled` message back to the sender (RFC 015 rule 12), delivered at twice the latency, as class 10, its origin and sequence number those of the send; it carries the number of messages the session has not sent so far in the run and the first `client-id` of this instant's. Later sends of the same instant beyond the bound are counted and not told one by one: a notice per message would let an agent multiply its own events. The count is in the session's inspector, and the first time a session drops a message the warning `market.throttled` is written (RFC 015 rule 19). A message counts as in flight from its send until its arrival is handled. With this bound the queue holds, per session, at most `max-in-flight` arrivals and the venue's answers to them (rule 4), which are bounded by the book (rule 13), so no agent can end the run by sending; RFC 006 section 7 gains the Host's maxima of the bound.

## 4. An arrival

**Rule 4.** The venue handles an arrival (class 9) from a session in this order:

1. It cancels the resting orders of every agent that has faulted since its last arrival, with the reason `faulted`, and writes `market.agent-faulted` once per agent (RFC 015 rule 18). The domain learns of faults from the set of faulted actors that every delivery is given (`Domain::deliver`).
2. It decodes the message (RFC 015 rule 12). A message that is malformed is rejected with the reason `malformed`, carrying the `client-id` if the header and the field were readable and zero otherwise.
3. For an **order**, it checks in this order, and the first that fails rejects the order with its reason (rule 5): the instrument; the trading state; the quantity (not zero, at most `max-order`); the price (a limit order's within `min-price` to `max-price`; a market order's zero, or the message is malformed); the `client-id` (not that of one of the session's resting orders); for a limit order, the session's resting count below `max-open`; the position limit (rule 7); the money bound (rule 11). Then it matches the order (rule 8).
4. For a **cancel**, it checks the instrument and then the `client-id`, which must be one of the session's resting orders (`order-unknown`), and removes the order: `cancelled` with the reason `requested` and the quantity that was resting. A cancel is handled while trading is halted.

The venue's sends for one arrival, each a message on a session port, are made in this order: for each execution, `filled` to the resting order's owner and then `filled` to the incoming order's; then the final message to the sender (`rested`, `cancelled` or `rejected`; none when the order filled completely, the last `filled` saying `remaining` 0); then, when the best bid, the best ask or the last trade changed, `market-data` to every agent's session in ascending identity of the session (flows receive none: their model does not read the book). Each execution is also a `trade` report (RFC 015 rule 8). **Every order therefore ends in exactly one of**: rejected; rested and later filled or cancelled; filled to zero; cancelled with a reason. Nothing is left unsaid.

**Rule 5.** The enumeration `market-rejection` (RFC 015 rule 12's `reason` of `rejected`; RFC 007 section 4.5):

| Value | Name | Meaning |
|---|---|---|
| 1 | `malformed` | Not a message of the contract (RFC 015 rule 12) |
| 2 | `instrument-unknown` | Not the venue's instrument |
| 3 | `halted` | Trading is halted (rule 9); orders only |
| 4 | `quantity-zero` | A quantity of zero |
| 5 | `order-size` | Above the session's `max-order` |
| 6 | `price-range` | A limit price outside `min-price` to `max-price` |
| 7 | `duplicate-id` | The `client-id` of one of the session's resting orders |
| 8 | `open-limit` | The session already has `max-open` resting orders |
| 9 | `position-limit` | Rule 7 |
| 10 | `money-bound` | Rule 11 |
| 11 | `order-unknown` | A cancel of an order that is not resting |

**Rule 6.** The enumeration `market-cancellation` (`reason` of `cancelled`):

| Value | Name | Meaning |
|---|---|---|
| 1 | `requested` | The owner's cancel |
| 2 | `no-liquidity` | What is left of a market order when the book has no more on the other side: **a market order never rests**, and on an empty book it is cancelled whole |
| 3 | `self-trade` | Rule 8 |
| 4 | `faulted` | The owner faulted (rule 4, step 1); no message reaches it |

## 5. Limits, matching and self-trades

**Rule 7.** The position limit (decision D4), checked before matching, so that an agent can never be carried beyond it by fills: a buy of `q` lots is accepted only if `position + open buy quantity + q ≤ max-position`, a sell only if `position − open sell quantity − q ≥ −max-position`. Every fill keeps both inequalities (a buy fill raises the position by what it lowers the open buy quantity), so **no fill can break the limit**, and the venue never has to refuse an execution.

**Rule 8.** Matching is price–time priority (FIN-004). An incoming buy meets the asks from the lowest price, and within a price the earliest resting order first; it trades while the best ask is at or below its limit (any price, for a market order). An incoming sell meets the bids in the mirror order. Each execution is at the **resting order's price**, for the smaller of the two remaining quantities. "Earliest" is the order in which the venue handled the arrivals, which is the key order of RFC 001 rule 14: equal-time arrivals are ordered by the tie policy (RFC 015 rule 10), and two orders of one agent by its sequence numbers.

**Self-trades are prevented** (decision D3). When the resting order that the incoming order would trade with next is its own session's, matching stops: the incoming order's remainder is cancelled with the reason `self-trade`, and the resting order stays where it is. Executions with other sessions at better prices have already happened, in priority order. An agent therefore cannot trade with itself to move the price that marks its own profit (rule 11). A flow is a session of its own: two flows may trade with each other, and a flow cannot trade with itself.

What is left of a limit order after matching rests at its price behind the orders already there (`rested`, with the quantity). What is left of a market order is cancelled (`no-liquidity`).

## 6. Trading state, shocks and the flow

**Rule 9.** The trading state starts open. A shock or an intervention of kind `market` (RFC 015 rule 16) sets it, or sets the reference value, at its instant (class 0, before the arrivals of the instant). While trading is halted, an arriving order is rejected with `halted`; cancels are handled; resting orders stay on the book and nothing executes. **A change of the trading state is told**: the domain schedules a class-11 `status` event for the venue on the next microstep, and the venue then sends `market-data` (bit 3 says halted) to every agent session. At start the domain's start hook schedules the same event at tick 0, and the venue sends `instrument` (RFC 015 rule 12) to every session, agents and flows, before anything else they receive. A reference value set by a shock takes effect at the flows' next orders; it is the model's, not public, and is not sent.

**Rule 10.** The flow (FIN-006), a model of the rest of the market. Each flow draws from its own stream, whose owner is the flow's identity and whose purpose label is `flow` (RFC 001 rules 28 to 31), using only the SDK's `below(n)` (RFC 001 rule 30), so that every Host draws the same. At start a flow sets a timer at a gap (below). At each of its timers it draws, **always these five values in this order**, so that one flow's stream does not depend on what its orders did:

1. `w = below(2 · walk + 1)`: the reference moves by `w − walk` price steps, unless that would take it outside `min-price` to `max-price`, in which case it stays.
2. `m = below(1000)`: the order is a market order if `m < market-share`, a limit order otherwise.
3. `s = below(2)`: a buy if 0, a sell if 1.
4. `q = 1 + below(size)` lots.
5. `d = 1 + below(spread)` price steps: a limit buy is placed at `reference − d`, a limit sell at `reference + d`, so that the flow's resting orders sit around the reference and its market orders take from the book.

A limit price outside the bounds is not sent. If the flow already has `keep` orders resting, it first sends a cancel of its oldest. Its `client-id`s count from 1. It then sets its next timer `1 + below(2 · every − 1)` ticks later, a gap whose mean is `every` (in ticks, at least one; a gap at or after the scenario's end is not set). The flow follows its own orders through the venue's reports (`rested`, `filled`, `cancelled`). The reference value is the instrument's: every flow reads and walks the same one, in the key order of their timers.

The flow is not a model of any real market, and RFC 017 rule 9 says so wherever it is shown. Its parameters make a quiet market or a busy one; a learner who wants other behaviour writes an agent.

## 7. Money and its bounds

**Rule 11.** An execution of `q` lots at `p` price steps moves `p · q` units of money (RFC 015 rule 6) from the buyer's cash to the seller's and `q` lots the other way. **Profit and loss** of a session is `cash + position × mark`, where the **mark** is the last trade's price: before the first trade there is no mark, and the profit and loss is "no price yet", never zero (RFC 017 rule 5). There are no fees in 0.5.

Every value is a signed or unsigned 64-bit integer, and **no computation can overflow**, by bounds checked at validation and before matching:

1. At validation: `max-price ≤ 2²⁴ − 1` price steps (RFC 015 rule 6), and for every session `max-price × max-position ≤ 2⁶¹` and `max-price × max-order ≤ 2⁶¹` (`market.notional-bound`, naming the session and the key). Since `max-price < 2²⁴`, any `max-position` below 2³⁷ lots passes.
2. Before matching, an order of `q` lots on one side is accepted only if, with `B` and `S` the session's open buy and sell quantities after the order is counted, both `cash − max-price × B ≥ −2⁶²` and `cash + max-price × S ≤ 2⁶²` (`money-bound`). These two worst cases bracket every cash the session can reach by fills of its open orders: a buy fill of `q` at `p ≤ max-price` lowers the cash by `p · q` and the first bound's subtrahend by `max-price · q`, so neither bound can be crossed by a fill, and a cancel only narrows them. **So `|cash| ≤ 2⁶²` always.**
3. `|position| ≤ max-position` (rule 7), and the mark is at most `max-price`, so `|position × mark| ≤ 2⁶¹`, and **`|profit and loss| ≤ 2⁶² + 2⁶¹ < 2⁶³`**.

Products are computed in 128 bits and converted back with a check. A check that fails is a defect of the Host, not a limit a scenario can reach: the run ends with `host-fault` and `market.arithmetic` naming the operation (rule 15), and the kit's property test of the matching engine asserts that it never happens.

## 8. Bars and the book's bound

**Rule 12.** Price bars (FIN-008; OBS-003, the Host reduces before display). The span `S` is the `[market]` table's `bar`, in whole ticks. Span `k` covers the ticks from `k · S` to `(k + 1) · S`, exclusive. The venue sets a timer at `S` at start, and at each timer `(k + 1) · S`: if span `k` had at least one trade, it reports `bar` (RFC 015 rule 8) with `span = k`, the first, highest, lowest and last trade prices, the volume in lots and the number of trades, and starts a new bar; it then sets its next timer, unless that is at or after the end. A timer is class 1, before the arrivals of its instant, so a trade at `(k + 1) · S` is in span `k + 1`. A span with no trade has no bar: a gap, not a bar repeated (RFC 017 rule 3). The bar in progress is in the venue's inspection. The volume is an unsigned 64-bit count of lots, added with a check (rule 11); a volume of 2²⁴ lots or more is drawn with "≈" (RFC 015 finding C-2 (b)).

**Rule 13.** The book holds at most the sum over sessions of `max-open` resting orders, a bound known at validation, which the RFC 006 section 7 maxima bound in turn. The book's memory and its export are linear in it.

## 9. Inspection, replay readiness, codes and checkpoint

**Rule 14.** Inspection (RFC 012 finding F-12, with RFC 015 finding C-2 (d)'s exact amounts). The **venue**: the instrument, trading state, last trade, the best five levels of each side with their quantities and order counts, the bar in progress, and a row per session: its actor, position, cash, profit and loss (or "no price yet"), resting orders, messages in flight and messages not sent. A **session**: its latency and limits and the same row. A **flow**: its parameters, its resting orders and the current reference, labelled **"the model's reference value: a seeded model, not a real market"**. The world: the reference and the trading state. An inspection reads the state after the last handled event and changes nothing (RFC 001 rule 39).

**Rule 15.** Codes at run time, in RFC 007 table 4.8 beside RFC 015 rule 19's:

| Code | Parameters | Severity, scope, ends | When |
|---|---|---|---|
| `market.arithmetic` | `operation: text` | error, run, run | Rule 11: a checked computation failed; a defect of the Host |

**Rule 16.** Replay readiness (FIN-011): what a replay venue on the Native Host would have to do, and why an agent could not tell. It would be another built-in kind with the same ports, sending `instrument` at start and `market-data` from a recording through each session with its latency, as class 10 events of the venue's origin; it would answer an agent's orders with the same messages and the same enumerations, by matching them against the recorded book under a stated rule. An agent sees only messages of RFC 015 rule 12, each with an instrument id: nothing in its world, its imports or its classes names the simulated venue. Building it is after Phase 6; the review inspects this rule against the contract.

**Rule 17.** Checkpoint state (RFC 015 rule 20): the trading state and reference; both sides of the book, level by level, each queue in order; the last trade; the bar in progress; every account; every flow's resting orders, next `client-id` and its own fields (its stream's position is the kernel's); the warnings' once-only marks. Pending arrivals and reports are events of the kernel's queue and travel with it.

**Rule 18.** The run record's size (scoping note section 3.3). Every message is a trace record with its payload's digest, and every execution a report. The lab is sized so that a run of it to its end stays under **200,000 trace records and 32 MiB of run record with payloads**, measured in the second milestone before any view is built, on both Hosts. If the measurement fails, the lab's rates are lowered before the budget is.

## 10. Verification

The first verifier round of decision D6 checks rules 4 to 8 and 11 against these hand-worked cases, each written as a scenario or a test with its expected messages before the code is run:

| Case | Expected |
|---|---|
| A limit buy into an empty book | `rested` with its quantity; `market-data` with the bid |
| A limit buy crossing two ask levels and resting the rest | Two pairs of `filled` at the two ask prices in price order, then `rested` with the remainder; one `trade` report per execution; one `market-data` |
| Two equal-price asks from two agents, then a buy for both | Fills in the asks' arrival order; under `by-seed` with equal-time arrivals the order the seed gives, and under `by-identity` the lower identity first |
| A market order on an empty book | `cancelled` whole with `no-liquidity`; no `rested` |
| A market order larger than the book | Fills across every level, then `cancelled` with `no-liquidity` for the rest |
| An agent's buy that would meet its own ask behind another agent's better ask | Fills with the other agent first, then `cancelled` with `self-trade`; the own ask still rests |
| A buy that would make the position limit reachable | `rejected` with `position-limit`, before any fill |
| A cancel of a filled order | `rejected` with `order-unknown` |
| A halt between two orders at one instant | The second order `rejected` with `halted`; a cancel at the same instant handled; `market-data` with bit 3 at the next microstep |
| `flooder` | Its messages beyond `max-in-flight` never reach the venue; one `throttled` per instant; the market maker beside it keeps quoting; the run reaches its end |
| Money bounds | A property test over random orders within the declared bounds never fails a checked operation; an order that would make the worst case cross 2⁶² is `rejected` with `money-bound` |
| A faulted agent | Its resting orders are cancelled with `faulted` at the next arrival, and `market.agent-faulted` is written once |
| Bars | A scenario with trades at known ticks gives the bars a hand computation gives, with the trade at a span's boundary in the later span and no bar for a span without a trade |

The second verifier round checks the exit criterion: every shipped market scenario, run under both Hosts and on every engine, has one digest per scenario; a checkpoint taken at its half restores in the other Host and continues to the same digest.

## Alternatives considered

| Alternative | Reason for rejection |
|---|---|
| Executions at the incoming order's price, or at a midpoint | Price–time priority executes at the resting price on every central limit order book; anything else misleads a learner |
| Self-trades allowed (decision D3 (b)) | An agent could trade with itself to move the mark of its own profit; the owner chose prevention |
| Cancelling the resting order on a self-trade, or both | Cancelling the newer order is the rule that never changes what the book showed others; the alternatives are kept for a later release if asked |
| Limits checked at execution | A fill that breaks a limit cannot be refused without cancelling a trade the other side has already been told of; checking the worst case before matching makes every fill safe (rule 7) |
| A notice per throttled message | It lets an agent multiply its own events, which is what the throttle exists to stop (rule 3) |
| Market data to flows | Their model does not read the book; the messages would only grow the trace |
| Exponential gaps and normal sizes for the flow | They need logarithms or floating point; integer uniform draws keep FIN-012 and every Host's arithmetic the same |
| A bar repeated for a span with no trade | It shows a price at which nothing traded; a gap is the truth |
| Fees in 0.5 | Not asked by the requirements; a later rule can add them to the money of rule 11 |
