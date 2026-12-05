**Rule 12.** The message layouts, little-endian, each message a fixed size for its kind. They are part of the **contract of record** of the market (`contracts/florn-market/messages.md`, with the WIT of rule 11 in `contracts/florn-market/wit/market.wit`, each kept equal to this text by a test of the kit, as RFC 002 rule 19 requires). The contract of record also carries the two enumerations of RFC 016 rules 5 and 6 (the reasons of a rejection and of a cancellation), as tables equal to that RFC's, so that it is complete for a guest author who reads no RFC. A header of eight bytes begins every message:

| Offset | Size | Field |
|---|---|---|
| 0 | 1 | `layout`: 1 |
| 1 | 1 | `kind` |
| 2 | 2 | zero |
| 4 | 4 | `instrument`: the instrument's id |

Agent to venue:

| Kind | Name | Size | Fields after the header |
|---|---|---|---|
| 1 | `order` | 40 | 8 `client-id: u64` (greater than the session's last, so never 0, RFC 016 rule 4); 16 `side: u8` (1 buy, 2 sell); 17 `type: u8` (1 limit, 2 market); 18 six zero bytes; 24 `price: i64` (price steps; zero for a market order); 32 `quantity: u64` (lots) |
| 2 | `cancel` | 16 | 8 `client-id: u64` |

Venue to agent:

| Kind | Name | Size | Fields after the header |
|---|---|---|---|
| 16 | `instrument` | 64 | 8 `min-price: i64`; 16 `max-price: i64`; 24 `max-order: u64`; 32 `max-position: u64`; 40 `max-resting: u64`; 48 `max-in-flight: u64` (the session's limits); 56 `status: u8` (1 open, 2 halted: 0.5's venue always starts open and sends 1; a replay venue may start halted, RFC 016 rule 15); 57 seven zero bytes |
| 17 | `rejected` | 24 | 8 `client-id: u64`; 16 `request: u8` (1 order, 2 cancel, 0 unreadable); 17 zero; 18 `reason: u16` (enumeration `market-rejection`); 20 four zero bytes |
| 18 | `rested` | 24 | 8 `client-id: u64`; 16 `quantity: u64`: what rests on the book |
| 19 | `filled` | 48 | 8 `client-id: u64`; 16 `price: i64`; 24 `quantity: u64`; 32 `remaining: u64`; 40 `liquidity: u8` (1 the order was resting, 2 it was incoming); 41 seven zero bytes |
| 20 | `cancelled` | 32 | 8 `client-id: u64`; 16 `quantity: u64`: what was cancelled; 24 `reason: u16` (enumeration `market-cancellation`); 26 six zero bytes |
| 21 | `market-data` | 64 | 8 `bid: i64`; 16 `bid-quantity: u64`; 24 `ask: i64`; 32 `ask-quantity: u64`; 40 `last: i64`; 48 `last-quantity: u64`; 56 `flags: u8` (bit 0 a bid, bit 1 an ask, bit 2 a last trade, bit 3 halted; an absent value's fields are zero); 57 seven zero bytes |
| 22 | `throttled` | 40 | 8 `dropped: u64`: how many of the messages of one instant were not sent; 16 `first: u64` and 24 `last: u64`: the first and last of them in the order they were sent, named by `client-id` (for a cancel, the order's); 32 `total: u64`: how many the session has not sent so far in the run |

The enumerations, each a `u16` starting at 1, are RFC 016's rules 5 and 6. A message is **malformed** when its `layout` is not 1, a zero byte is not zero, its kind is unknown, its size is not the kind's, a side or type is outside its values, or a market order's price is not zero. The venue rejects it with the reason `malformed`, the `request` its kind gives (0 for an unknown kind) and the `client-id` it could read, or zero (RFC 016 rule 4). The layouts are decoded by Host code with its own fuzz target (SEC-005), and the domain's `decode` shows them in the inspector (OBS-006).

`market-rejection`, the `reason` of `rejected` (RFC 016 rule 5):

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

`market-cancellation`, the `reason` of `cancelled` (RFC 016 rule 6):

| Value | Name | Meaning |
|---|---|---|
| 1 | `requested` | The owner's cancel |
| 2 | `no-liquidity` | What is left of a market order when the book has no more on the other side: **a market order never rests**, and on an empty book it is cancelled whole |
| 3 | `self-trade` | Rule 8 |
| 4 | `faulted` | The owner faulted (rule 9); no message reaches it |
