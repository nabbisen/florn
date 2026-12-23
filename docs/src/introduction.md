# florn

florn is a local-first platform for executable testbeds. Isolated WebAssembly actors run the logic under test; a deterministic Host simulates the world around them — a network, a circuit and its controller, a market.

**Emulate the component; simulate the world.**

This book is organised by reader.

| Reader | Start with |
|---|---|
| Everyone new to florn | [Getting started](./getting-started.md): the learning labs in your browser, or a scenario from a terminal, with a download and nothing to build; 日本語は[はじめに](./ja/getting-started.md) |
| Module authors | [For module authors](./module-authors.md): write a guest in Rust, admit it, run it |
| Automation users | [For automation users](./automation.md): the runner, run records, digests, replay |
| People at the application | [The browser interface](./interface.md) and [the learning lab](./lab.md); 日本語では[ブラウザーインターフェース](./ja/interface.md)と[学習ラボ](./ja/lab.md) |
| Everyone | [Compatibility and versions](./compatibility.md), the [release notes](./releases/0.5.0.md) |
| Maintainers and contributors | [Architecture](./architecture.md), [Contributing](./contributing.md), the [requirements specification](./requirements.md), the [external design](./external-design.md), then the RFCs in `rfcs/` |

## Status

Release 0.5.0 is a market, the third domain: several agents, guests like any other, trade against one venue the Host runs, a run repeats exactly, the digest is the same under the native Host and in the three browser engines the project tests, and the browser application draws the price as candles with a table that says the same, the order book, each agent's position and the learning lab `market-lab`. The runner serves the application itself (`florn app`), and `examples/` is a path of four walkthroughs. The prices are in an invented currency and nothing here predicts a real market. Release 0.4.0 was circuits and control, the second domain: a controller guest and a plant the Host solves in closed loop. The depth release, 0.3.0, brought checkpoints, moving back and branching, actor swapping, modules imported from files, an installable application and the BGP subset. See `ROADMAP.md` in the repository.
