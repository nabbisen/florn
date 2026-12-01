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
| Everyone | [Compatibility and versions](./compatibility.md), the [release notes](./releases/0.4.1.md) |
| Maintainers and contributors | [Architecture](./architecture.md), [Contributing](./contributing.md), the [requirements specification](./requirements.md), the [external design](./external-design.md), then the RFCs in `rfcs/` |

## Status

Release 0.4.0 is circuits and control, the second domain: a controller guest and a plant the Host solves run together in closed loop, the results agree on every engine the project tests, and the browser application has the schematic, the plots, the inspectors of the solver and the learning lab `motor-lab`. It also fixes a defect of every earlier release (a crafted module could make admission overflow the stack) and an application visited only once not starting offline. The depth release, 0.3.0, brought checkpoints, moving back and branching, actor swapping, modules imported from files, an installable application and the BGP subset. The next release, 0.5.0, is the finance domain. See `ROADMAP.md` in the repository.
