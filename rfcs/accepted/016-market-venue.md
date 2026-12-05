# RFC 016 — The market venue: latency, arrivals, the order book and matching, self-trades, limits, the flow, shocks, money and its bounds, price bars

**Status.** Accepted 2026-12-02 by the owner, for release 0.5.0 (Phase 5), with RFC 015 (the domain and the contract) and RFC 017 (the workspace), proposed and amended the same day after an independent design review (decision D6) and a check against the project's design principles. The owner's decisions of 2026-12-01 are here as follows: D2 (latency) is rule 2, D3 (self-trades) rule 8, D4 (limits) rule 7; D1 (one instrument) is RFC 015 rule 4. After implementation the matching engine is checked by a verifier against the hand-worked cases of section 10. Amended 2026-12-05 in wording with PR-66: an order that arrives from a session already marked faulted is cancelled with `faulted` and never trades (rule 4); the property test of rule 11 is in the domain's crate. Amended 2026-12-05 in wording with PR-67: the `throttled` notice is a delivery from the owner back to itself (rule 3); the third lever of the instant's bound applies to the default too (rule 13); a checkpoint keeps every instant whose notice has not arrived (rule 16).

**Tracks.** Requirements FIN-003, FIN-004, FIN-005, FIN-006, FIN-008, FIN-011, FIN-012, OBS-003, SEC-005.

**Touches.** What `florn-domain-market` does with a send on a session, an arrival at the venue, a timer of the venue or a flow, a shock, a fault; the venue's book and accounts; the flow's model; the bounds that make overflow and an overfull instant impossible; the bars the views draw.

## 1. The venue's state

**Rule 1.** The venue holds, for its one instrument: the **trading state** (open or halted); the **book**, two sides of price levels, bids from the highest price and asks from the lowest, each level a queue of resting orders in arrival order; the **last trade** (price and quantity), absent until the first; the **last published** market data (rule 4); the **bar in progress** (rule 12); and for each session an **account**: position (lots, signed), cash (money, signed), its resting orders by `client-id`, the resting quantity on each side, the last `client-id` it ordered with, the messages in flight to the venue, and the count of messages not sent. All are integers. A resting order is its owner's session, `client-id`, side, price and remaining quantity. Beside the venue, and not part of it, the domain holds the **model price**: the flows' shared model of a fair price (rule 10), which the venue never reads and no agent receives.

## 2. Latency

**Rule 2.** A message on a session takes the session's `latency` (RFC 015 rule 3), whichever way it travels (decision D2). When an agent's or a flow's activation commits a `send` on its session port, the domain delivers it to the venue's port of that session `latency` ticks later, as a message (`EventKind::Message`) of class 9, `arrival`; when the venue sends on its port of a session, the domain delivers it to the owner's port `latency` ticks later, as a message of class 10, `report`. The payload is unchanged. A delivery to an actor that has faulted is dropped (RFC 008 rule 5's form). Every delivery with a delay is a `flight` record on the display stream, as a network frame is (RFC 005 rule 14), so that a message is seen travelling; a `throttled` notice, which goes back to its own sender, is not (RFC 015 finding C-5 (d)), and is delivered as rule 3 says.

## 3. The throttle

**Rule 3.** An agent's activation may record up to `effects-per-activation` sends (RFC 003), and every message the venue answers may trigger another activation, so an agent that sends many messages on every message it receives could fill an instant and end the whole run. The session prevents it. The domain counts the messages in flight from each owner to the venue, from the send's commit until the venue has handled its arrival. A send that would make more than the session's `max-in-flight` **is not delivered**, and the venue never sees it.

**A loss is sticky for the instant**: once a session has lost a message at an instant, every later send of its owner at that instant is lost too, even if arrivals have lowered the count meanwhile. The messages lost at an instant are therefore one unbroken run of the owner's sends, and the first loss of an instant schedules **one** notice for the session: a domain event of class 10 for the owner, at twice the latency, from the owner itself: a delivery back to its sender (RFC 015 finding C-5 (d)), since the core keys every delivery by the sender. When that event is handled, the domain writes the `throttled` message (RFC 015 rule 12) from its state (how many were lost at that instant, the first and last of them by `client-id`, the session's total so far in the run) and gives it to the owner's `on-message` on its session port. The notice cannot be written when it is scheduled, because the kernel takes each delivery as each send is delivered, and the instant's later losses are not known yet. The notices are therefore never more than one per session per instant. The first time a session loses a message, `market.throttled` is written (RFC 015 finding C-5 (b)), and the session's inspector keeps the total.

## 4. An arrival and what the venue says

**Rule 4.** The venue handles an arrival (class 9) from a session in this order:

1. It decodes the message (RFC 015 rule 12). A message that is malformed, in any of the ways rule 12 lists, is rejected with the reason `malformed`. The in-flight count of the session falls by one for every arrival, malformed or not.
2. For an **order**, it checks in this order, and the first that fails rejects the order with its reason (rule 5): **the `client-id` first** (greater than the last the session ordered with, so that every report names one order of the run; an order that passes this check advances the last, whatever its outcome, and so does the readable id of a malformed order); the instrument; the trading state; the quantity (not zero, at most `max-order`); a limit order's price (within `min-price` to `max-price`); for a limit order, the session's resting count below `max-resting`; the position limit (rule 7); the cash range (rule 11). Then it matches the order (rule 8).
3. For a **cancel**, it checks the instrument and then the `client-id`, which must be one of the session's resting orders (`order-unknown`), and removes the order: `cancelled` with the reason `requested` and the quantity that was resting. A cancel is handled while trading is halted.

Matching skips the resting orders of an owner the domain has marked faulted (rule 9), which are cancelled with `faulted` when met. A message that arrives from a session already marked faulted is decoded and goes no further: an order is cancelled with `faulted`, with no check and no execution, and anything else draws no answer. Nothing of a faulted session trades after its fault. The venue's sends for one arrival are made in this order: for each execution, `filled` to the resting order's owner and then `filled` to the incoming order's; then the final message to the sender (`rested`, `cancelled` or `rejected`; none when the order filled completely, the last `filled` saying `remaining` 0). Each execution is also a `trade` report (RFC 015 rule 8).

**Market data is published once per tick, not sent per arrival.** When anything in tick `t` changes the market data (any of its six values or its flags: the best bid or ask, the quantity at either, the last trade, the halted flag), by an arrival, a notice or a shock, and no publication is pending, the venue sets a timer of **one tick**. At that timer, at microstep 0 of tick `t + 1`, class 1, before the arrivals of that tick, it sends one `market-data` to every agent's session, in ascending identity of the session, if the data differs from the last published; flows receive none, since their model does not read the book. Every send of one tick of the venue reaches a receiver at one instant (a delay places it at microstep 0), so **each agent receives at most one `market-data` per instant**, whatever the number of arrivals and notices; a real feed conflates the same way. **Market data therefore takes the latency plus one tick**, which the inspector and the guide say.

**Every order therefore ends in exactly one of**: rejected; rested, and later filled, cancelled, or still resting at the end; filled to zero; cancelled with a reason. A message the session did not send never reaches the venue and is told by the `throttled` notice instead (rule 3).

**Rule 5.** The enumeration `market-rejection` (RFC 015 rule 12's `reason` of `rejected`; RFC 007 section 4.5):

| Value | Name | Meaning |
|---|---|---|
| 1 | `malformed` | Not a message of the contract (RFC 015 rule 12) |
| 2 | `instrument-unknown` | Not the venue's instrument |
| 3 | `halted` | Trading is halted (rule 9); orders only |
| 4 | `quantity-zero` | A quantity of zero |
| 5 | `size-limit` | A quantity above the session's `max-order` |
| 6 | `price-range` | A limit price outside `min-price` to `max-price` |
| 7 | `id-not-increasing` | A `client-id` not greater than the session's last; `florn-guest-market` allocates them, so an agent of the library never meets it |
| 8 | `resting-limit` | The session already has `max-resting` resting orders |
| 9 | `position-limit` | Rule 7 |
| 10 | `cash-range` | The order could take the session's cash outside the range the venue counts, ±2⁶² (rule 11). Not a risk setting: in practice unreachable, and said plainly if reached |
| 11 | `order-unknown` | A cancel of an order that is not resting |

**Rule 6.** The enumeration `market-cancellation` (`reason` of `cancelled`):

| Value | Name | Meaning |
|---|---|---|
| 1 | `requested` | The owner's cancel |
| 2 | `no-liquidity` | What is left of a market order when the book has no more on the other side: **a market order never rests**, and on an empty book it is cancelled whole |
| 3 | `self-trade` | Rule 8 |
| 4 | `faulted` | The owner faulted (rule 9); no message reaches it |

## 5. Limits, matching and self-trades

**Rule 7.** The position limit (decision D4), checked before matching, so that an owner can never be carried beyond it by fills: a buy of `q` lots is accepted only if `position + resting buy quantity + q ≤ max-position`, a sell only if `position − resting sell quantity − q ≥ −max-position`: the limit counts the orders still resting, as if they all filled. A fill moves lots from the resting quantity to the position, so `position + resting buy quantity` does not change and **no fill can break the limit**; the venue never has to refuse an execution.

**Rule 8.** Matching is price–time priority (FIN-004). An incoming buy meets the asks from the lowest price, and within a price the earliest resting order first; it trades while the best ask is at or below its limit (any price, for a market order). An incoming sell meets the bids in the mirror order. Each execution is at the **resting order's price**, for the smaller of the two remaining quantities. "Earliest" is the order in which the venue handled the arrivals, which is the key order of RFC 001 rule 14: equal-time arrivals are ordered by the tie policy (RFC 015 rule 10), and two orders of one owner by its sequence numbers.

**Self-trades are prevented** (decision D3). When the resting order that the incoming order would trade with next is its own session's, matching stops: the incoming order's remainder is cancelled with the reason `self-trade`, and the resting order stays where it is. Executions with other sessions at better prices have already happened, in priority order. An agent therefore cannot trade with itself to move the price that marks its own profit (rule 11). A flow is a session of its own: two flows may trade with each other, and a flow cannot trade with itself.

What is left of a limit order after matching rests at its price behind the orders already there (`rested`, with the quantity). What is left of a market order is cancelled (`no-liquidity`).

## 6. Trading state, shocks, faults and the flow

**Rule 9.** The venue sends `instrument` (RFC 015 rule 12) to every session, agents and flows, from its `init`, so that it is the first message each receives. The trading state starts open. A shock or an intervention of kind `trading` or `model-price` (RFC 015 rule 16) sets the trading state or the model price at its instant. A scheduled shock is class 0 at microstep 0 and comes before the arrivals of its tick; so does an intervention requested for a later tick, which is placed at that tick's microstep 0; an intervention applied at once lands at the next microstep of the instant it is applied at (RFC 001 rule 34), after that instant's arrivals. While trading is halted, an arriving order is rejected with `halted`; cancels are handled; resting orders stay on the book and nothing executes. **A change of the trading state is told**: the domain schedules a class-11 `notice` for the venue on the next microstep, which marks the market data changed, and the publication of rule 4 sends it (bit 3 says halted) at the start of the next tick. A model price set by a shock takes effect at the flows' next orders; it is the model's, not public, and is not sent.

**When an owner faults**, the Host tells the domain at the fault (RFC 015 finding C-5 (a)); the domain **marks the session faulted at once**, so that matching skips its resting orders from then on, even for arrivals later in the same instant, and schedules a class-11 `notice` for the venue on the next microstep, which cancels them with the reason `faulted`, marks the market data changed and writes `market.agent-faulted` once. The owner's position and cash stay as they were at the fault, and every view of its row says **"faulted"** in words, with the instant (RFC 017 rule 6).

**Rule 10.** The flow (FIN-006), a model of the rest of the market, is Host code. Each flow draws from a stream of the domain whose owner is the flow's identity and whose purpose label is `flow` (RFC 001 rules 28 to 31), by the algorithm of the SDK's `below(n)` (RFC 001 rule 30), as the network's streams are drawn, so that every Host draws the same. At start a flow sets a timer at a gap (below). At each of its timers it draws, **always these five values in this order**, so that a flow's stream does not depend on what its orders did:

1. `w = below(2 · max-walk + 1)`: the model price moves by `w − max-walk` price steps, unless that would take it outside `min-price` to `max-price`, in which case it stays.
2. `m = below(1000)`: the order is a market order if `m < market-orders-per-thousand`, a limit order otherwise.
3. `s = below(2)`: a buy if 0, a sell if 1.
4. `q = 1 + below(max-size)` lots.
5. `d = 1 + below(max-offset)` price steps: a limit buy is placed at `model price − d`, a limit sell at `model price + d`, so that the flow's resting orders sit around the model price and its market orders take from the book.

**The flow does not send what the venue would refuse**, since every refusal would come from the model and tell a learner nothing: it reads its own account and the trading state and sends no order while trading is halted, none whose price is outside the bounds, none that its position limit or the cash range would refuse, and none beyond its session's `max-in-flight`. If it already has its session's `max-resting` orders resting or in flight, it first sends a cancel of its oldest, and sends the new order only if the cancel can be sent too. An order it decides not to send is not sent, and the draws are made either way; **the flow's inspector counts the orders it did not send, with the reason of the last** (halted, a bound, its limits), so that a flow that falls quiet says why. Its `client-id`s count from 1. It then sets its next timer `1 + below(2 · mean-gap − 1)` ticks later, a gap whose mean is `mean-gap` (in ticks, at least one); a gap at or after the scenario's end is not set. Two refusals remain that no sender can foresee, because of latency, and the flow takes both calmly: a cancel of its oldest order that crosses that order's last fill is `rejected` with `order-unknown`, and an order in flight when trading halts is `rejected` with `halted`. The flow follows its own orders through the venue's reports: an order is gone when it is `filled` to zero, `cancelled`, or `rejected`. There is one model price: every flow reads and walks the same one, in the key order of their timers.

The flow is not a model of any real market, and RFC 017 rule 9 says so wherever it is shown. Its parameters make a quiet market or a busy one; a learner who wants other behaviour writes an agent.

## 7. Money and its bounds

**Rule 11.** An execution of `q` lots at `p` price steps moves `p · q` units of money (RFC 015 rule 6) from the buyer's cash to the seller's and `q` lots the other way. **Profit and loss** of a session is `cash + position × mark`, where the **mark** is the last trade's price: before the first trade there is no mark, and the profit and loss is "no price yet", never zero (RFC 017 rule 5). There are no fees in 0.5.

Every value is a signed or unsigned 64-bit integer, and **no computation can overflow**, by bounds checked at validation and before matching:

1. At validation: `max-price ≤ 2²⁴ − 1` price steps (RFC 015 rule 6), `max-order` and `max-position` at most 2³² − 1 lots (RFC 015 rule 3), so that for every session `max-price × max-position` and `max-price × max-order` are below `(2²⁴ − 1)·(2³² − 1) < 2⁵⁶`, well within 2⁶¹. No scenario can break this, so it has no code of its own; the matching engine asserts it in its debug builds, and the argument rests on the two maxima.
2. Before matching, an order of `q` lots on one side is accepted only if, with `B` and `S` the session's resting buy and sell quantities after the order is counted, both `cash − max-price × B ≥ −2⁶²` and `cash + max-price × S ≤ 2⁶²` (`cash-range`). These two worst cases bracket every cash the session can reach by fills of its resting orders: a buy fill of `q` at `p ≤ max-price` lowers the cash by `p · q` and the first bound's subtrahend by `max-price · q`, so the first worst case rises by `q · (max-price − p) ≥ 0` and the second falls by `p · q`; a sell fill mirrors it, and a cancel only narrows them. **So `|cash| ≤ 2⁶²` always.**
3. `|position| ≤ max-position` (rule 7) and the mark is at most `max-price`, so `|position × mark| ≤ 2⁶¹`, and **`|profit and loss| ≤ 2⁶² + 2⁶¹ < 2⁶³`**.

Products are computed in 128 bits and converted back with a check. A check that fails is a defect of the Host, not a limit a scenario can reach: the run ends with `host-fault` and `market.arithmetic` naming the operation (RFC 015 finding C-5 (c)), and the property test of the matching engine, in the domain's crate, where a session's cash can be set near the bounds that no scenario reaches, asserts that it never happens. A bar's volume is the one sum that a valid scenario could carry past 2⁶⁴ − 1 in theory; it **saturates** at that value instead, and is shown with "≈" (RFC 017 rule 3).

## 8. Bars and the bounds of an instant

**Rule 12.** Price bars (FIN-008; OBS-003, the Host reduces before display). The span `S` is the `[market]` table's `bar-span`, in whole ticks. Span `k` covers the ticks from `k · S` to `(k + 1) · S`, exclusive. The venue sets a timer at `S` at start, and at each timer `(k + 1) · S`: if span `k` had at least one trade, it reports `bar` (RFC 015 rule 8) with `start = k · S`, the first, highest, lowest and last trade prices, the volume in lots and the number of trades, and starts a new bar; it then sets its next timer, unless that is at or after the end. A timer is class 1, before the arrivals of its instant, so a trade at `(k + 1) · S` is in span `k + 1`. A span with no trade has no bar: a gap, not a bar repeated (RFC 017 rule 3). **The span that holds the end is never reported**, since no event is handled at or after the end: it stays the bar in progress, which the venue's inspection gives and the chart shows as such. A run's final positions, cash and profit and loss are likewise read from the inspection, and are derivable from the trace's `trade` reports.

**Rule 13.** The bounds that keep the venue inside the core's limits, each checked at validation from RFC 015 rule 3's attributes. Write `O` for the sum of `max-resting`, `F` for the sum of `max-in-flight`, `N` for the number of sessions and `D` for the number of distinct latencies among them.

1. **The book** holds at most `O` resting orders (at most 20,000).
2. **One activation of the venue.** An arrival executes at most once against each resting order, so it makes at most `O` executions, each three effects (two `filled` and one `trade`), one final message and the publication timer: at most `3·O + 2` effects (at most 60,002), within the Host's maximum of 100,000 that a built-in has (RFC 015 finding C-6), and at most `O` `trade` reports of a fixed size, within the telemetry maximum. A publication sends at most `N` messages (at most 500).
3. **One instant.** Arrivals at one instant are at most `F`, because no more are in flight. One **tick** of the venue executes at most `O + 2·F` times (every execution removes a resting order or ends an incoming one, and the tick's arrivals add at most `F` resting orders), so it sends at most `2·(O + 2·F) + F` reports and one publication of `N` (rule 4), and at most `N` `throttled` notices go back from one tick. Every send of one venue tick reaches a receiver at one instant, and the sends of venue ticks with different latencies can land on one instant together, at most `D` of them. **The market's events at one instant are therefore at most `F + D·(2·O + 5·F + 2·N)`**, and the domain refuses a scenario where that exceeds **half** the scenario's `events-per-instant` with `market.instant-bound` (`needed`, `limit`), keeping the other half for the events every scenario has: the agents' timers (at most the sessions times the pending-timers quota, 500 × 64 = 32,000), the flows' and the venue's timers, and interventions; the kernel ends a run that passes the limit anyway (RFC 001 rule 13). With the defaults, the lab of RFC 017 rule 8 (four sessions, two latencies: 1 ms for the flow, the market maker and the fast follower, 20 ms for the slow one) needs about 2,300 of its 50,000, and fifty agents with a flow at one latency about 15,200.

**This bound is a worst case chosen for safety, and it has a cost**, stated here and in the code's sentences: the formula assumes every session full at once at every latency, so it refuses some scenarios that would run. Twenty agents at twenty distinct latencies and one flow at one of them need, with the defaults, about 119,000 and are refused; with every session at `max-resting = 10` they need about 43,000 and run. `market.instant-bound`'s `next` names the levers in this order: fewer distinct latencies; lower `max-resting` or `max-in-flight` (on a flow's session, a lower `max-resting` also thins the model's book, and the sentence says so); and, where the scenario's `events-per-instant` (written, or the default) is below the Host's maximum, a larger one, up to that maximum (RFC 004 allows no more). The alternative, a run that ends half way when an instant overflows, is the failure the bound exists to prevent.

So **no agent can end the run by sending**: its messages beyond its session's bound are not sent (rule 3), and everything the venue does in answer is bounded above. A guest that faults on its own quota is the core's business and ends nothing but itself (RFC 015 rule 18).

## 9. Inspection, replay readiness and checkpoint

**Rule 14.** Inspection (RFC 012 finding F-12, with RFC 015 finding C-2 (d) and (e): exact amounts and tables). The **venue**: the instrument, trading state, last trade, the bar in progress, a table of the best five levels of each side (price, quantity, number of orders), a table of **every** level on request (the full depth, at most `O` rows), and a table of sessions: owner, state ("faulted" and when, or nothing), position, cash, profit and loss (or "no price yet"), resting orders, messages in flight and messages not sent. A **session**: its latency, **its market data's delay (the latency plus one tick, rule 4)**, its limits and its row. A **flow**: its parameters, its resting orders, the orders it did not send with the last reason, and the current model price, labelled **"the model price: a seeded model, not a real market"**. The world: the model price and the trading state. An inspection reads the state after the last handled event and changes nothing (RFC 001 rule 39).

**Rule 15.** Replay readiness (FIN-011): what a replay venue on the Native Host would have to do, and why an agent could not tell. It would be another built-in kind with the same ports, sending `instrument` from its `init` and `market-data` from a recording through each session with its latency, as class 10 messages of the venue's origin; it would answer an agent's orders with the same messages and the same enumerations, by matching them against the recorded book under a stated rule. An agent sees only messages of RFC 015 rule 12, each with an instrument id, over a world that names no venue: nothing in its world, its imports or its classes names the simulated venue. Building it is after Phase 6; the review inspects this rule against the contract.

**Rule 16.** Checkpoint state, the one list RFC 015 rule 20 refers to: the trading state and the model price; both sides of the book, level by level, each queue in order; the last trade and the last published market data; whether a publication is pending and whether the data has changed since the last; the bar in progress; every account (position, cash, resting orders, resting quantities, the last `client-id`, messages in flight, messages not sent, the faulted mark, the instant of the session's last loss, for the stickiness of rule 3, and every instant whose `throttled` notice has not yet arrived, with that instant's first, last and count); every flow's resting and in-flight orders, its next `client-id` and **its stream's count of draws**, since a flow's stream is the domain's and not the kernel's; the once-only marks of the warnings. Pending arrivals, reports, notices and timers are events of the kernel's queue and travel with it.

**Rule 17.** The run record's size (scoping note section 3.3). Every message is a trace record with its payload's digest, and every execution a report. The lab is sized so that a run of it to its end stays under **200,000 trace records and 32 MiB of run record with payloads**, measured in the second milestone before any view is built, on both Hosts. If the measurement fails, the lab's rates are lowered before the budget is.

## 10. Verification

The first verifier round of decision D6 checks rules 3 to 13 against these hand-worked cases, each written as a scenario or a test with its expected messages before the code is run:

| Case | Expected |
|---|---|
| A limit buy into an empty book | `rested` with its quantity; one publication with the bid at the start of the next tick |
| A limit buy crossing two ask levels and resting the rest | Two pairs of `filled` at the two ask prices in price order, then `rested` with the remainder; one `trade` report per execution; one publication |
| Ten arrivals at one tick that each change the top of the book, and a halt notice in the same tick | Ten sets of reports, and **one** `market-data` per agent from the start of the next tick, with the state after the tenth and the halt |
| Two equal-price asks from two agents, then a buy for both | Fills in the asks' arrival order; under `by-seed` with equal-time arrivals the order the seed gives, and under `by-identity` the lower identity first |
| A market order on an empty book | `cancelled` whole with `no-liquidity`; no `rested` |
| A market order larger than the book | Fills across every level, then `cancelled` with `no-liquidity` for the rest |
| An agent's buy that would meet its own ask behind another agent's better ask | Fills with the other agent first, then `cancelled` with `self-trade`; the own ask still rests |
| A buy that would make the position limit reachable | `rejected` with `position-limit`, before any fill |
| A cancel of a filled order | `rejected` with `order-unknown` |
| An order with a `client-id` already used, or 0 | `rejected` with `id-not-increasing`; an order with id 7 rejected with `halted`, then another with id 7, is `id-not-increasing` |
| A scheduled halt and an order at one tick | The order is rejected with `halted`; a cancel at that tick is handled; a publication with bit 3 at the start of the next tick |
| A halt applied at once at tick `t` | The orders arriving at `t` are handled as usual; those arriving at `t + 1` are rejected with `halted`. A halt requested for a later tick `u` acts as a scheduled one: the orders arriving at `u` are rejected |
| `flooder` beside a market maker | The flooder stays alive; its messages beyond `max-in-flight` never reach the venue; once one is lost at an instant every later one of that instant is lost; at most one `throttled` per instant, with the right `dropped`, `first`, `last` and `total`; the market maker keeps quoting; the run reaches its end |
| A flow at its position limit, and during a halt | It sends nothing the venue would refuse: the only `rejected` ever addressed to a flow are `order-unknown` for a cancel that crossed a fill and `halted` for an order in flight at the halt |
| Money bounds | A property test over random orders within the declared bounds never fails a checked operation; an order that would make a worst case cross 2⁶² is `rejected` with `cash-range` |
| A faulted agent | An agent faulting in its timer activation: the arrivals of the same instant do not fill its resting orders; at the next microstep they are cancelled with `faulted`, `market.agent-faulted` is written once, and the book's change is published at the start of the next tick |
| Bars | A scenario with trades at known ticks gives the bars a hand computation gives, with the trade at a span's boundary in the later span, no bar for a span without a trade, and the span at the end left in progress |
| The instant's bound | A scenario whose `F + D·(2·O + 5·F + 2·N)` exceeds half its `events-per-instant` is refused with `market.instant-bound`; one just below it runs the flood case to its end; twenty agents at twenty latencies and one flow at one of them are refused with the defaults and run with every session at `max-resting = 10` (rule 13) |

The second verifier round checks the exit criterion: every shipped market scenario, run under both Hosts and on every engine, has one digest per scenario; a checkpoint taken at its half restores in the other Host and continues to the same digest.

## Alternatives considered

| Alternative | Reason for rejection |
|---|---|
| Executions at the incoming order's price, or at a midpoint | Price–time priority executes at the resting price on every central limit order book; anything else misleads a learner |
| Self-trades allowed (decision D3 (b)) | An agent could trade with itself to move the mark of its own profit; the owner chose prevention |
| Cancelling the resting order on a self-trade, or both | Cancelling the newer order is the rule that never changes what the book showed others; the alternatives are kept for a later release if asked |
| Limits checked at execution | A fill that breaks a limit cannot be refused without cancelling a trade the other side has already been told of; checking the worst case before matching makes every fill safe (rule 7) |
| Market data sent after every arrival (the first text) | One instant of many arrivals multiplied by many agents passes the core's events-per-instant and ends the run (review R-7); publishing once per instant bounds it and is what real feeds do |
| A notice per throttled message, or per activation without bound | Either lets an agent multiply its own events, which the throttle exists to stop (rule 3) |
| A flow that sends and is refused | Every refusal would come from the model and teach nothing; the flow is Host code and can know |
| Market data to flows | Their model does not read the book; the messages would only grow the trace |
| Exponential gaps and normal sizes for the flow | They need logarithms or floating point; integer uniform draws keep FIN-012 and every Host's arithmetic the same |
| A bar repeated for a span with no trade | It shows a price at which nothing traded; a gap is the truth |
| A domain end hook to report the last bar and the final accounts | A core change for what the inspection and the trades already give; recorded here in case the results comparison of AUTO-004 later needs it in the trace |
| Fees in 0.5 | Not asked by the requirements; a later rule can add them to the money of rule 11 |
