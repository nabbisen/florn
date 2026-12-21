# florn

[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](./LICENSE)

**Emulate the component; simulate the world.**

## Overview

florn is a local-first platform for executable testbeds. The logic under test — a router, a controller, a trading strategy — runs as an isolated WebAssembly actor. A deterministic Host simulates the world around it: a network, a circuit and its plant, a market. Every run is reproducible from its inputs, in the browser and on a native machine alike.

## Why

- **Real code, not a model of it.** The actor is the compiled logic. The Host approximates only what surrounds it.
- **Reproducible by construction.** Logical time, a total order of events, seeded randomness, and recorded interventions. Two runs with the same inputs have the same trace.
- **Safe to experiment.** Untrusted modules run with no ambient access and with limits counted the same way under every engine.
- **Local first.** Nothing leaves the machine unless you export it.

## Status

Release 0.4.0: circuits and control, the second domain. A controller written as a guest and a plant the Host solves (modified nodal analysis, Newton iteration, trapezoidal and Gear integration, an adaptive step) run together in closed loop, and the results agree on x86-64, AArch64, Apple Silicon, Chromium, Firefox and WebKit. The plant's built-ins, the two kinds of guest (a sampled controller and a device model the solver calls inside a step), a controller that is also a node of a network, a detector, and in the browser the schematic, the plots, the inspectors of the solver and the learning lab `motor-lab`, in English and Japanese. On the core of 0.3.1, which it changed in nineteen places, one of them in the kernel; the findings are in RFC 012. It also fixes a defect of every earlier release: a crafted module could make admission overflow the stack, and an application visited only once did not start offline. See the [release notes](./docs/src/releases/0.4.0.md) and the [roadmap](./ROADMAP.md); 0.3.0, the depth release, is in its [notes](./docs/src/releases/0.3.0.md).

## Quick start

From the release page (<https://github.com/nabbisen/florn/releases/latest>), with no Rust and no build. Download the runner for your system: `florn-0.5.0-x86_64-unknown-linux-gnu`, `florn-0.5.0-aarch64-unknown-linux-gnu` or `florn-0.5.0-aarch64-apple-darwin`. It holds the browser application.

**In your browser:**

```sh
chmod +x florn-0.5.0-x86_64-unknown-linux-gnu
./florn-0.5.0-x86_64-unknown-linux-gnu app
```

Then open <http://127.0.0.1:8765/> and choose a learning lab: "Motor control: a PID loop holds a speed" is the circuit's, "OSPF: a ring with a chord" the network's, "A market: a price forms from orders" the market's. Choose "as fast as possible" in the Speed menu before you press Run. There is no Windows runner in this release: on Windows download `florn-app-0.5.0.tar.gz` (the same application and every shipped scenario, with a small Python server), unpack it, and run `py serve.py` in its folder.

**From a terminal**, with the same runner and the scenarios of `florn-app-0.5.0.tar.gz`:

```sh
tar -xzf florn-app-0.5.0.tar.gz
./florn-0.5.0-x86_64-unknown-linux-gnu run florn-app-0.5.0/scenarios/motor-loop.toml \
    --modules florn-app-0.5.0/scenarios/modules --seed 1
```

The `chain` line it prints is the digest of the run: the same on every computer and in every browser, and `florn-app-0.5.0/scenarios/digests.toml` records what it must be. [Getting started](./docs/src/getting-started.md) (in English and [Japanese](./docs/src/ja/getting-started.md)) goes through both, step by step, and [`examples/`](./examples/README.md) is a path of four walkthroughs after it (English and Japanese): run a lab, change one value, write a market agent of your own, go back and branch.

**With Rust**, to install the runner (`cargo install florn`), to write a guest of your own (add `rustup target add wasm32-unknown-unknown`, then start with the [module author's chapter](./docs/src/module-authors.md) and the SDK's template in [`crates/florn-guest`](./crates/florn-guest)), or to build everything from a checkout: `cargo test -p florn-conformance` runs the whole kit, and `ci/build-shell.sh` builds the browser application (see the [interface chapter](./docs/src/interface.md)).

## Design notes

- Three layers: a domain-neutral **core** (actors, time, events, connections, resources, observation), **domain worlds** (network, circuit and control, market), and **front ends** that are equal clients of one control interface.
- One Host core compiled for the browser and for native targets; only an engine adapter and a platform adapter differ.
- Contracts are written in WIT. The WIT text is the contract of record.
- Decisions are recorded as RFCs and never deleted.

## More

- [The book](./docs/src/SUMMARY.md): getting started, module authors, automation, the browser interface and the learning lab (in English and Japanese), compatibility, the release notes, architecture, contributing
- [Requirements specification](./docs/src/requirements.md) and [external design](./docs/src/external-design.md)
- [RFCs](./rfcs/README.md) — start with [RFC 001, the determinism contract](./rfcs/done/001-determinism-contract.md)
- [The conformance kit](./crates/florn-conformance/README.md) and the [shipped scenarios](./scenarios/README.md)
- [Roadmap](./ROADMAP.md), [Changelog](./CHANGELOG.md), [Contributing](./CONTRIBUTING.md)

## License

Apache License 2.0. See [LICENSE](./LICENSE) and [NOTICE](./NOTICE).
