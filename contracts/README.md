# Contracts

The WIT packages of florn, and the market's message layouts. This text is the contract of record
(ARCH-004); each file here is byte-identical to the block or the rule of the RFC that defines it,
and a test in `florn-abi` keeps it so.

| Package | File | Defined in |
|---|---|---|
| `florn:core@0.1.0` | `florn-core/wit/core.wit` | RFC 002 §4 |
| `florn:network@0.1.0` | `florn-network/wit/network.wit` | RFC 008 §6 |
| `florn:circuit@0.1.0` | `florn-circuit/wit/circuit.wit` | RFC 012 rules 18 and 19 |
| `florn:cps@0.1.0` | `florn-cps/wit/cps.wit` | RFC 012 rule 22 |
| `florn:market@0.1.0` | `florn-market/wit/market.wit` | RFC 015 rule 11 |
| The market's messages, version of `florn:market@0.1.0` | `florn-market/messages.md` | RFC 015 rule 12 |

A contract whose RFC gives it in several blocks (the circuit's in RFC 012) is the blocks that belong to it, in the order they appear, one blank line between two of them; the same test reads them.
