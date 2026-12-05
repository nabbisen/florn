# florn-guest-market

The guest library for a trading agent (`florn:market/agent@0.1.0`, RFC 015): the messages of a market session (`Order`, `Cancel`, `VenueMessage`), the `Agent` trait the venue's messages arrive on, and the `agent!` macro, which declares the world and exports the agent. Prices are whole numbers of the instrument's price steps and quantities whole numbers of lots; there is no floating point. It is first published with release 0.5.0. The market's venue is being built toward 0.5.0: an agent compiles and is admitted, and nothing trades yet.

The messages are the contract of record, `contracts/florn-market/messages.md`. `examples/market_listener.rs` is the smallest agent.
