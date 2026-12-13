# florn-guest-market

The guest library for a trading agent (`florn:market/agent@0.1.0`, RFC 015): the messages of a market session (`Order`, `Cancel`, `VenueMessage`), the `Session` that keeps an agent's own book from the venue's reports and checks a message before it is sent, the `Agent` trait the venue's messages arrive on, and the `agent!` macro, which declares the world and exports the agent. Prices are whole numbers of the instrument's price steps and quantities whole numbers of lots; there is no floating point. It is first published with release 0.5.0.

The messages are the contract of record, `contracts/florn-market/messages.md`.

## The session and its check

Every hook of `Agent` is given the agent's `Session`, already told of the message. The session knows the instrument's limits, the last market data, the position the fills brought, the orders that rest, how many messages are on their way and the `client-id` the next order takes, which it allocates. `Session::would_send` answers `Ok` or the reason the venue would give, by the names of the enumeration (`size-limit`, `price-range`, `resting-limit`, `position-limit`, and the rest), or `in-flight` when the throttle would not send it. `send_order` and `send_cancel` check, book and send; the `_unchecked` forms send without the check, for an agent that means to break a limit.

**The check can be overtaken.** A message takes the session's latency each way, so the venue may halt, fill or cancel something while an order is on its way. The check is exact about what the agent has sent and been told, and cautious about the rest: an order in flight counts as if it will rest and fill whole. `cash-range` is not checked; it is not a risk setting and in practice unreachable.

## The ladder

The examples are the ladder of RFC 015 rule 14, each a WebAssembly module the conformance kit builds and ships:

| Example | What it does |
|---|---|
| `market_maker` | Keeps one bid and one ask around the last trade price, `spread` price steps apart, and moves them when the last price changes, never placing a leg at a price that would meet its other quote (it waits until that quote is gone, so a `spread` of 0 keeps the bid alone); before the first trade it quotes nothing |
| `trend_follower` | Buys at market after `n` rising last prices in a row, sells after `n` falling |
| `taker` | Sends a market order every `period`, on the side its random stream says |
| `crosser` | Rests a bid, then sends a sell at its price: self-trade prevention cancels it |
| `flooder` | Sends `max-in-flight` + 100 orders at every activation, past the throttle |
| `bad_layout` | Sends each malformed form of the message layout |
| `agent_fault` | Rests two orders and traps: the venue drops them, or the run stops, by the scenario's policy |
| `market_listener` | The smallest agent: it sends nothing and reports what it is told |
