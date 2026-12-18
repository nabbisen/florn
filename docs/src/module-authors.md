# For module authors

A guest is one core WebAssembly module that implements the `florn:core/guest` world and carries its manifest in a custom section. florn runs it as an actor: the Host calls it when a message arrives or a timer fires, the guest answers by calling the Host's functions, and every effect is recorded. This chapter takes a Rust author from an empty directory to a running actor. The contract itself is RFC 002; the limits are RFC 003.

## What you need

The Rust toolchain with the guest target, and the `florn` runner:

```sh
rustup target add wasm32-unknown-unknown
cargo install florn                    # from crates.io, or
cargo install --git https://github.com/nabbisen/florn --tag 0.4.1 florn
cargo install --path crates/florn      # from a checkout of florn
```

`florn help` prints the commands and the exit codes.

## The template

The SDK's readme (`crates/florn-guest/README.md`) carries a complete template: a `Cargo.toml` of a `cdylib` crate depending on `florn-guest`, and a `src/lib.rs` with one declaration and one `impl Actor`. The dependency is written in one of two forms:

```toml
florn-guest = "0.4.1"                                                         # from crates.io
florn-guest = { git = "https://github.com/nabbisen/florn", tag = "0.4.1" }   # pinned to the tag
florn-guest = { path = "../florn/crates/florn-guest" }                        # from a checkout
```

Build, then admit:

```sh
cargo build --release --target wasm32-unknown-unknown
florn admit target/wasm32-unknown-unknown/release/my_guest.wasm
```

`admit` runs the admission step of RFC 003 and prints what the Host learnt from the manifest: the contract, the kind, the port kinds, every parameter with its type, unit and default, the telemetry channels, the needs, and the admitted hash. A refusal is a coded message, such as `module.import-refused` for an import outside the world.

## One declaration, two artefacts

`florn_guest::declare!` writes the manifest section and generates the `Config` type that decodes the `config` argument of `init`, so that the two cannot disagree. It declares:

| Part | What it says | Example |
|---|---|---|
| `world` | The contract | `"florn:core/guest@0.1.0"` |
| `kind` | The module's kind, as scenarios and people name it | `"echo"` |
| `ports` | The port kinds with a type and a count range | `("p", "core/port", 0, 8)` |
| `params` | The parameters in order, each `(ident, "name", type, required)` with an optional default and unit | `(period, "period", u64, false, default = 10)` |
| `telemetry` | One record type per channel, with its fields | `(1, "draw", Draw, [(value, "value", u64)])` |
| `resources` | What the guest needs of each limit | `("memory", "1MiB")`, `("pending-timers", 4)` |

The scenario gives a value for every required parameter and may give one for the others; the Host fills the defaults and hands `init` the values in declaration order. `Config::decode` reads them. A parameter of type `ticks` is written in the scenario as a duration (`"5ms"`) and arrives as a count of ticks; one that is not whole in ticks is refused.

## What the Host calls, what the guest may call

| The Host calls | When |
|---|---|
| `init(actor, ports, config)` | Once, before any other call; the ports as the scenario declared them |
| `on_message(port, payload)` | A payload arrived through one of the actor's ports |
| `on_timer(timer)` | A timer the guest set expired |

| The guest calls | What it does |
|---|---|
| `host::send(port, payload)` | Delivers the payload through the port to every other port of the connection |
| `host::set_timer(timer, delay)` | Asks for `on_timer(timer)` `delay` ticks later; the same identity replaces a pending timer |
| `host::cancel_timer(timer)` | Drops a pending timer |
| `host::random()` and `Random` | The actor's seeded stream and the distributions over it |
| `host::report(channel, payload)` and `Record::report()` | Telemetry on a declared channel |
| `host::log(text)` | Text for you, on channel 0; it appears in the diagnostic log |
| `now()` | The current tick |

Each call is one activation. The effects of an activation are committed together when it returns normally; an activation that ends in a fault commits nothing (RFC 001 rule 24), and the random stream stands where the activation began.

## Faults and limits

An actor that faults handles nothing further in that run; the run continues under the scenario's policy, and the diagnostic log says what happened. The kinds:

| Fault | What causes it |
|---|---|
| `fault.trap` | The guest trapped: a panic, `unreachable`, an access out of bounds, a division by zero, a `std` call the target cannot serve (the clock) |
| `fault.budget` | The activation exceeded its budget of cost-model units |
| `fault.stack` | The call stack exceeded its height |
| `fault.quota` | A quota was exceeded; the message names which: effects per activation, payload size, pending timers, telemetry bytes per activation |
| `fault.contract` | A contract violation: an undeclared port or channel, a pointer outside the memory, a call out of sequence; the message names the rule |

The defaults, which a scenario may lower and the Host's maxima bound (RFC 003 rule 19): budget 100,000,000 units per activation (a 64×64 matrix product costs about ten million; a protocol-style activation about a hundred thousand), stack 1,024, memory 4 MiB, 1,000 effects per activation, 64 KiB per payload, 64 pending timers, 16 KiB of telemetry per activation. A guest declares what it needs in `resources`; a scenario that gives less is refused before the run starts, so that a fault is never a surprise of configuration.

Memory growth past the limit is not a fault: `memory.grow` returns −1 and the guest decides. The SDK's own sharp edges are traps by design: `below(0)`, an empty range, a config shorter than declared, a report on an undeclared channel, a panic under either profile. Use `host::log` before a risky step while developing.

The budget is counted by florn's metering pass (RFC 003 section 4; RFC 010): one unit per instruction. Under cost-model version 2 the pass checks the budget before every call, before a loop's back-edge, at every return and at the end, so a function is refused at admission when its length exceeds the class's budget (`module.segment-too-long`): the budget must exceed the longest function, which `florn admit` reports.

## Running your guest

A scenario names your module by its hash and places actors over it. For one actor with a timer, this is enough:

```toml
florn = 1
name = "mine"
domains = ["core"]

[time]
tick = "1ns"
end = "1000ns"

[order]
tie = "by-identity"

[seed]
root = 1

[modules.mine]
sha256 = "<the source hash florn admit printed>"
contract = "florn:core/guest@0.1.0"

[[actors]]
id = 1
name = "a1"
kind = "module"
module = "mine"
ports = []
[actors.config]
label = "hello"
```

```sh
florn run mine.toml --module target/wasm32-unknown-unknown/release/my_guest.wasm --seed 1 --trace --payloads
```

The runner prints the chain (the digest of the trace), writes `mine.florn-run`, and reports every notification on standard error. Two actors talk through a connection:

```toml
[[actors]]
id = 2
name = "a2"
kind = "module"
module = "mine"
ports = [{ id = 0, name = "p0", type = "core/port" }]

[[connections]]
id = 100
name = "c0"
ports = ["a1.p0", "a2.p0"]
```

The scenario format is RFC 004; the shipped scenarios under `scenarios/` are worked examples over the SDK's guests.

## Profiles and size

The default profile uses `std`: the standard library's allocator, and a panic aborts, which traps. `--no-default-features --features no-std` selects the SDK's allocator and a panic handler that traps, for a smaller module. The `#![no_std]` attribute in your own crate is a separate choice: the template uses it so that nothing of `std` is pulled in by accident, and it works under both profiles.

## Network guests

A guest of the network domain (RFC 008) speaks the router world, `florn:network/router@0.1.0`: the core world plus one import, `link-info`, and one export, `on-link`. It depends on `florn-guest` and on `florn-guest-network`, declares its interfaces with the port type `network/interface`, implements `florn_guest::Actor` and `florn_guest_network::Router`, and exports with `florn_guest_network::router!` instead of `actor!`:

```toml
[dependencies]
florn-guest = "0.4.1"
florn-guest-network = "0.4.1"
```

```rust
florn_guest::declare! {
    world: "florn:network/router@0.1.0",
    kind: "net-echo",
    description: "Echoes every frame through the interface it arrived on",
    ports: [("eth", "network/interface", 1, 8)],
    params: [],
    telemetry: [],
    resources: [("memory", "1MiB"), ("pending-timers", 1)],
    tables: [("network", [("protocol", "net-echo")])],
}

impl florn_guest_network::Router for NetEcho {
    fn on_link(&mut self, port: PortId, up: bool) { /* the link of `port` went up or down */ }
}

florn_guest_network::router!(NetEcho);
```

A frame is `on_message` through the interface's port, its payload the bytes the sender gave `send`. `link_info(port)` answers the state of one interface as it was when the activation began: whether the link is up, the per-port cost, the mtu, the bandwidth. The optional `tables` entry names the protocol the frames follow, so that the inspector decodes them with the domain's decoder for it; a protocol without a decoder is a warning at admission and the frames are shown as bytes. A guest that reports on channels named `neighbour` and `route` with the layouts of RFC 008 rule 17 gets its neighbours and routes shown by the network view. The examples in `crates/florn-guest-network/examples` are the ladder of RFC 008 rule 20: `net_echo`, which echoes every frame, and `distance_vector`, a router that advertises its routes with split horizon, counts to infinity, withdraws what it has not heard for three periods and reports `neighbour` and `route`; the kit's network scenarios are built on them.

The four network examples under `crates/florn-guest-network/examples/` are the ladder: `net_echo`, `distance_vector`, `ospf` and `bgp`. The last two show the pattern for a protocol that ships a declared subset: everything outside it is refused with a line on channel 0, which the application and the diagnostic log show, and the router keeps running.

## Controller guests

A guest of the circuit domain (RFC 012) is a **sampled controller**: it speaks the controller world, `florn:circuit/controller@0.1.0`, the core world plus two imports, `read-input` and `set-output`, and one export, `on-sample`. The plant it controls is a circuit the Host solves between the samples; the controller sees it only through the signals its ports are on. It depends on `florn-guest` and on `florn-guest-circuit`, declares ports of the types `circuit/signal-in` and `circuit/signal-out`, implements `florn_guest::Actor` and `florn_guest_circuit::Controller`, and exports with `florn_guest_circuit::controller!`:

```toml
[dependencies]
florn-guest = "0.4.1"
florn-guest-circuit = "0.4.1"
```

```rust
florn_guest::declare! {
    world: "florn:circuit/controller@0.1.0",
    kind: "pid",
    description: "A PID controller",
    ports: [("in", "circuit/signal-in", 1, 2), ("out", "circuit/signal-out", 1, 1)],
    params: [(period, "period", ticks, true), (phase, "phase", ticks, false, default = "0ns")],
    telemetry: [(1, "control", Control, [(input, "input", f64), (output, "output", f64), (error, "error", f64)])],
    resources: [("memory", "1MiB")],
    tables: [("circuit", [("kind", "controller"), ("period", "period"), ("phase", "phase"),
        ("control-units", { input = "rad/s", error = "rad/s" })])],
}

impl florn_guest_circuit::Controller for Pid {
    fn on_sample(&mut self, index: u64) {
        let measurement = florn_guest_circuit::read_input(self.measurement).unwrap_or(0.0);
        florn_guest_circuit::set_output(self.output, self.law(measurement));
    }
}

florn_guest_circuit::controller!(Pid);
```

The module's `circuit` table says what the domain reads: `kind = "controller"`, the names of the parameters that hold its `period` (required, whole ticks, at least one) and its `phase` (when the first sample is; default zero), and optionally `control-units`, the units of the `control` series the application draws. The controller is called at its sample instants: `on_sample(index)` with `index` counting its samples from 0 and `host::now()` the instant. `read_input(port)` is the value held on the signal that port is on, **as it was when the activation began**, in the unit of that signal; `None` when the port is on no signal. `set_output(port, value)` is a recorded effect: it is applied at the end of the activation, held until the next `set_output` on that port, and the plant sees it from that instant, never before. A value that is not finite is a contract violation, and the activation faults.

At a tick where a controller and a sensor both sample, the controller reads the **sensor's previous sample**: the plant is made current first and the sensors sample one microstep after the controllers, whatever the identities. A controller that must see the sample of tick *S* samples one tick later (`phase = "1ns"`). A controller that traps keeps its last outputs held and is not sampled again; the scenario's `[circuit]` table may say `faulted-policy = "stop-run"` to end the run instead.

A report on a channel named `control` with `f64` fields is drawn as a series, one per field, numbered across the module's `control` channels in channel order. The ladder's first example is `pid` in `crates/florn-guest-circuit/examples`, a PID controller whose gains are those of the discrete form (the integral gains `ki × error` at every sample, the derivative is `kd` times the change of the error), with output limits and no integration while it is saturated; `bad_controller` is the kit's, for what a good one cannot show. The shipped scenario `motor-loop` is `pid` driving a DC motor, with the set point and the load torque as `constant`s and a load step at one second.

## Device-model guests

The second kind of guest of the circuit domain (RFC 012 rule 19) is a **device model**: a component the solver evaluates inside a step, as it evaluates a built-in diode. It speaks the device world, `florn:circuit/device@0.1.0`: the core world plus one export, the interface `device-model`, whose four calls are one **compound activation** (RFC 002 rules 44 and 45): `begin-step(start, h)` opens it, `evaluate(trial)` is called once per Newton iteration, and `accept-step(solution)` commits or `reject-step()` discards it. It depends on `florn-guest` and on `florn-guest-device`, implements `florn_guest::Actor` and `florn_guest_device::Device`, and exports with `florn_guest_device::device!`:

```toml
[dependencies]
florn-guest = "0.4.1"
florn-guest-device = "0.4.1"
```

```rust
florn_guest::declare! {
    world: "florn:circuit/device@0.1.0",
    kind: "guest-diode",
    description: "A diode as a guest device model",
    ports: [("pin", "circuit/pin", 2, 2)],
    params: [(is, "is", f64, false, default = 1e-14), (n, "n", f64, false, default = 1.0)],
    telemetry: [(1, "junction", Junction, [(v, "v", f64), (i, "i", f64)])],
    resources: [("memory", "1MiB")],
    tables: [("circuit", [("kind", "device")])],
}

impl florn_guest_device::Device for Diode {
    fn begin_step(&mut self, _start: u64, _h: f64) { self.junction.begin(); }
    fn evaluate(&mut self, trial: &[f64]) -> Vec<f64> { /* n + n² + 1 values */ }
    fn accept_step(&mut self, solution: &[f64]) { self.junction.accept(); /* report */ }
    fn reject_step(&mut self) { self.junction.reject(); }
}

florn_guest_device::device!(Diode);
```

The module declares one port kind of the type `circuit/pin`, with a `min` and a `max` (a two-terminal device is `2, 2`; at most sixteen pins, or the scenario is refused with `circuit.device-ports`), and a `circuit` table with `kind = "device"`. A scenario may have **at most one** device module (`circuit.device-limit`): the kernel has one open activation at a time and the browser engine one budget for every instance. `evaluate` is given the voltage of each pin in volts, in ascending port identity, and returns **`n + n² + 1` values**: the `n` currents into the pins in amperes, the `n × n` Jacobian row-major in siemens (`∂i_k/∂v_j`), and one more value, `1.0` when the device limited a junction in this evaluation and `0.0` when it did not. A device that limits is not converged in that iteration (RFC 013 rule 8). `h` is the step's length in seconds (`0.0` for the solves of the initial analysis); `host::now()` inside the activation is the step's start.

The Host checks the result **before** it reads it: a length other than `n + n² + 1` (a longer one is never lifted), a value that is not finite, or a last value that is neither 0 nor 1 is a contract violation (the Fault's parameter 12020, and `circuit.stamp-invalid` says how). A `send`, a timer or a cancel inside a device is a contract violation too (12019). A device that faults, by a contract violation, a trap or the budget, is dead: the solver discards the step, makes it again without the device, and the plant continues without it (`circuit.device-faulted`, once), or, under `faulted-policy = "stop-run"`, the run ends with `actor-fault`. The one budget of the class covers the whole activation, so a device that loops in `evaluate` is stopped like any guest.

A step the solver rejects is discarded whole: nothing the device reported in it is recorded and its random stream is restored. What the device carries from step to step must therefore change in `accept_step` only. `florn_guest_device::Trial` keeps the **committed** state apart from the state a step **tries**, so that `reject_step` is a drop; `pnjlim` is SPICE3's junction limiter with the solver's literals (RFC 013 rule 8), and `florn_guest_device::math::{exp, ln}` are the solver's own functions, so that a guest and a built-in diode compute the same bits. Each accepted step leaves one record of the device, keyed as the plant's `advance` event with the device as its target; the initial solve leaves one, keyed as the device's `init`.

The ladder's example is `guest_diode` in `crates/florn-guest-device/examples`: the shipped scenario `guest-diode` is `diode-clip` with the guest in the built-in's place, and the two voltmeters' samples agree. `bad_device` is the kit's, for what a good one cannot show: a NaN, a wrong length, a flag that is not 0 or 1, a timer, a trap, and stamps that never converge, each at the evaluation its `at` parameter names (`hostile-stamp` and `hostile-diverge` are two of them).

## Controllers on a network

A guest may be of **two domains at once** (RFC 002 rule 48; RFC 012 rule 22): a controller that is on a network and acts on a plant is one actor with one world, `florn:cps/networked-controller@0.1.0`, which includes the network's `link-info` import and `on-link` export and the circuit's `read-input` and `set-output` imports and `on-sample` export. It depends on `florn-guest` and on `florn-guest-cps`, declares ports of both domains' types (a `network/interface` and the `circuit/signal-in` and `circuit/signal-out` it senses and drives), implements `florn_guest::Actor` (its `on_message` takes the frames of the interface) and `florn_guest_cps::NetworkedController` (`on_link` and `on_sample`), and exports with `florn_guest_cps::networked_controller!`:

```toml
[dependencies]
florn-guest = "0.4.1"
florn-guest-cps = "0.4.1"
```

```rust
florn_guest::declare! {
    world: "florn:cps/networked-controller@0.1.0",
    kind: "networked-pid",
    description: "A PID controller whose set point arrives as a frame",
    ports: [("eth", "network/interface", 1, 1), ("in", "circuit/signal-in", 1, 1), ("out", "circuit/signal-out", 1, 1)],
    params: [(period, "period", ticks, true), (setpoint, "setpoint", f64, false, default = 0.0)],
    telemetry: [(1, "control", Control, [(input, "input", f64), (output, "output", f64), (error, "error", f64)])],
    resources: [("memory", "1MiB")],
    tables: [("circuit", [("kind", "controller"), ("period", "period")])],
}

florn_guest_cps::networked_controller!(NetworkedPid);
```

The scenario declares **both** domains (`domains = ["core", "network", "circuit"]`) and names the module's contract `florn:cps/networked-controller@0.1.0`; a scenario that declares one of them is refused (`domain.undeclared`), and a Host that holds only one of them does not offer the world (`module.contract-unsupported`). Each domain validates the ports of its own types, and neither owns the world: the Host registers it when it holds both. The network domain delivers the frames of the interface to `on_message`, the circuit domain delivers the samples to `on_sample`.

A `set_output` committed from `on_message` or `on_timer` is an input change **at a tick that is not a sample**: the plant sees the new value from the tick the frame was handled, never before, and the history is cut there (RFC 012 rule 9). The ladder's example is `networked_pid` in `crates/florn-guest-cps/examples`: `pid` whose set point is a frame of eight bytes (the little-endian `f64` of the new set point in the unit of the measurement) on its interface. It replaces the set point at once and answers in the same activation with the terms it has, so that the plant is told from that tick without waiting for the next sample; a frame of another length or a value that is not finite is ignored and reported on the channel `frame`. The shipped scenario `cps-loop` is `motor-loop` with that controller, its set point the parameter of 100 rad/s; the frame is an intervention (`message`, to the controller's interface port), which a run record keeps and a replay applies again.

## Writing an agent

A market agent is a guest of the world `florn:market/agent@0.1.0`. It does not run a loop and does not touch the venue: everything it sends and hears is a message on its one `market/session` port, and every message takes the session's latency each way. `florn-guest-market` (first published with release 0.5.0) gives it the messages, a `Session` that keeps its own book from what the venue reports and checks a message before it is sent, the `Agent` trait the venue's messages arrive on, and the `agent!` macro that declares the world and writes the exports. Read the model's statement first: the venue and its flow are a seeded model and not a real market, so an agent that does well here has shown nothing about any real one ([the market chapter](./market.md)).

The template is the one above with `florn-guest-market` in place of `florn-guest` as the dependency (and `florn-guest` beside it, because the macro's exports name it). Build and admit the same way. The shipped `taker` is the smallest agent that trades, and it is the example this chapter reads; its source is `crates/florn-guest-market/examples/taker.rs`, and a test of the kit holds this page's copy equal to it:

```rust
//! The taker (RFC 015 rule 14): every `period` ticks it sends a market order of `size` lots, on
//! the side its random stream says. The stream is the guest's own, drawn from the run's seed
//! (RFC 001 rule 31), so a run repeats and another seed trades differently.
// The example guests are WebAssembly modules; on another target the file is empty.
#![cfg(target_arch = "wasm32")]
#![cfg_attr(target_arch = "wasm32", no_std)]

use florn_guest_market::{ActorId, Agent, OrderKind, Session, Side, TimerId};

florn_guest_market::agent! {
    agent: Taker,
    kind: "taker",
    description: "Sends a market order every period, on the side its random stream says",
    params: [
        (period, "period", ticks, false, default = "10ms"),
        (size, "size", u64, false, default = 1),
    ],
    telemetry: [
        (1, "order", Taken, [(client_id, "client-id", u64), (buy, "buy", bool)]),
    ],
    resources: [("memory", "1MiB"), ("pending-timers", 1)]
}

struct Taker {
    period: u64,
    size: u64,
    random: florn_guest::Random,
}

impl Agent for Taker {
    fn init(_: ActorId, config: &[u8]) -> Self {
        let c = Config::decode(config);
        florn_guest::host::set_timer(0, c.period);
        Self {
            period: c.period,
            size: c.size,
            random: florn_guest::Random::host(),
        }
    }

    fn on_timer(&mut self, session: &mut Session, _: TimerId) {
        // The side is drawn at every timer, whether the order can be sent or not.
        let side = if self.random.below(2) == 0 {
            Side::Buy
        } else {
            Side::Sell
        };
        if let Ok(client_id) = session.send_order(side, OrderKind::Market, self.size) {
            Taken {
                client_id,
                buy: side == Side::Buy,
            }
            .report();
        }
        florn_guest::host::set_timer(0, self.period);
    }
}
```

**What the declaration says.** `kind` and `description` are the agent's kind and its one-line description in the manifest; `params` are its configuration with types and units (`period` is a time, `size` a number of lots), read into `Config` by `Config::decode`; `telemetry` is what it reports, and **only integers and booleans and text**: a field of a floating type is refused at admission with `market.telemetry-float`, because a market's numbers are exact (prices are counts of price steps, never floats); `resources` are its needs. A module of the core world placed on a market session is refused with `market.not-agent`: the module must be built for the agent's world.

**Prices and quantities are whole numbers.** A price is a count of the instrument's price steps (`10050` is 100.50 CR at a step of 0.01 CR) and a quantity a count of lots; no floating point is used anywhere in the library. The first message each session gets is the instrument, with its limits (`min-price`, `max-price`, `max-order`, `max-position`, `max-resting`, `max-in-flight`), and the library keeps them in `Session::info`. To show a price to a person, multiply by the step and write the digits by integer arithmetic, as the application does.

**Check before you send.** `Session::send_order` and `send_cancel` check the message against the limits the agent knows, book it and send it; `would_send` is the check alone and answers `Ok` or the reason the venue would give (`size-limit`, `price-range`, `resting-limit`, `position-limit`, `in-flight`); the `_unchecked` forms send without it, for an agent that means to break a limit. The check is exact about what the agent has sent and been told and cautious about the rest, and it **can be overtaken**: a message takes the latency each way, so the venue may halt, fill or cancel something while your message is on its way. A cancel of an order that a fill used up in the meantime is refused `order-unknown`, and no check can prevent it (the market maker of the lab meets it, and the story says so).

**The order of the venue's answers.** The venue tells an agent what happened to an order in a fixed order, and an agent that books its own orders depends on it. An order that trades and then rests is answered by its `filled` messages first, one for each execution in the order of the prices, and then `rested` with what is left; an order that fills completely is answered by `filled` alone, the last one saying `remaining` 0. One case of the venue's tests shows both sides of it, `a_buy_across_two_levels_is_told_to_each_side_in_order_and_published_once` in `crates/florn-conformance/tests/market_venue.rs`: two agents rest an ask of 3 lots at 100.10 and one of 4 lots at 100.20, and a third sends a buy of 10 lots at 100.20. The buyer is told `filled` 3 lots at 100.10 with 7 remaining, then `filled` 4 lots at 100.20 with 3 remaining, then `rested` 3 lots; each seller is told one `filled` with 0 remaining, and every agent, after the tick, one `market-data`. Never expect `rested` before the fills of the same order.

**Market data is a sample of the state once per tick.** When anything in a tick changes the best bid or ask, a quantity, the last trade or the halted flag, the venue sends one `market-data` at the start of the next tick with the state at the end of the tick, to every agent. Ten changes in one tick are one message, and **a halt that begins and ends within one tick is never in the data**: it is told only by the `halted` rejections of the orders it refused. An agent that needs to know the venue refused something reads its `rejected` messages, not the market data.

**The `throttled` notice has no fixed place.** When an agent sends more than the venue's `max-in-flight` messages in one instant, the rest are not sent and the venue tells it so with one `throttled` message. Where that message falls among the venue's other messages at its instant is not to be relied on; an agent that must know what it sent reads its own `Session` (`in_flight`, `not_sent`), which the library keeps.

**Running and testing it.** Place the module over a venue in a scenario as `scenarios/market-lab.toml` does: one `market/venue` built-in with a port for each session, and for each agent an actor of the module with its port, a connection with its `latency` and limits, and its parameters. `florn admit` shows the manifest; the recorded digests of the shipped scenarios show that a run repeats. The ladder of examples, from `market_listener` (it only listens) to `agent_fault` (it traps, and the scenario's policy drops its orders or stops the run), is in `crates/florn-guest-market/README.md`.

## Where to look next

The fifteen example guests under `crates/florn-guest/examples/` show every feature in use: `echo` is the reference, `chatter` exercises parameters, telemetry and faults, `timers` the timer rules, `heap` state that grows, and the `hostile_*` guests each one fault kind. The conformance kit's readme maps every rule of RFC 002 and RFC 003 to the test that proves it.
