# RFC 004 — Core model: graph, scenario manifest, package

**Status.** Implemented (0.1.0, 2026-10-20); accepted 2026-10-13. Amended 2026-10-27 by PR-15 (RFC 008 rules 2 and 8): a connection may carry a `type` (`<domain>/<name>`), read by the core and routed to the domain, beside the fields rule 19 lists; a connection joins ports of one domain, else `connection.mixed-types`; a connection's domain is its type's or its ports'; whether a domain requires the type is the domain's rule. The canonical encoding (§5) gains a trailing list of the typed connections, absent when none is typed, so that the hashes of the scenarios written before the amendment are unchanged. Amended 2026-11-19 by the architect's review of PR-41 (RFC 012 finding F-17): rule 23, a `real` quantity may carry a minus sign. Amended 2026-11-29 by PR-55 (RFC 012 section 11): rule 19 notes that a net with one pin cannot exist, rule 22 that the circuit's table is the solver profile, and rule 27 that a unit carries its dimension and a mismatch is `quantity.dimension` (the sign of a `real` quantity, rule 23, was amended 2026-11-19). Amended 2026-12-01 for release 0.4.1 (rule 20): a scheduled change that would do nothing (addressed to an actor or to a connection no domain owns, or with a payload its domain does not apply) was accepted and ignored; it is now refused at validation with `change.unsupported`, so a scenario never runs without a change it declares. Amended 2026-12-03 by PR-61 (RFC 015 finding C-1): a scheduled change may carry `kind`, and is then an intervention scheduled in the scenario (rule 20, §3.8, and the canonical encoding of §5, which writes a change without `kind`, and one that names the kind it would be read as, as before, so that the hash of a scenario of 0.4 is unchanged). Amended 2026-12-05 by PR-64 (RFC 015 rules 4 and 5): rules 22, 24 and 27 note the `[market]` table, that a price is written with its currency, and that a currency is registered by no one. Amended 2026-12-26 (release 0.5.1) on the owner's decision of that day: a run starts at the scenario's `root` in both Hosts, the runner's included, unless the person gives another seed (§3.3).
**Tracks.** Requirements ARCH-006, ARCH-010, BUS-001, BUS-004, BUS-005, BUS-009, DES-010, DES-013, DES-014, DATA-001, DATA-002, DATA-003, DATA-007, DATA-009, DATA-010, DATA-011, DATA-012, SEC-005, SEC-007, PKG-007. Requirement IDs refer to `docs/src/requirements.md`.
**Touches.** The core graph types, the scenario manifest, the package format, the canonical encoding used for hashing, and the validation errors the Host reports for a scenario.
**Depends on.** [RFC 001 — Determinism contract](./001-determinism-contract.md), for identities, time, ordering, and run inputs.

## Summary

This RFC defines the three things every domain shares and no domain owns: the **graph** in which actors are connected, the **manifest** in which a scenario is written, and the **package** in which a scenario travels with its modules. It also defines the **canonical encoding** from which a scenario's hash is computed.

The core reads a small, closed set of fields. Everything else in a manifest belongs to a domain and is opaque to the core. The boundary is drawn so that a circuit net with three pins, a market venue connected to many agents, and a network link all fit without the core knowing which is which.

## Background

The earlier draft of the external design gave every connection a source, a target, a latency, a jitter, a loss model, and a bandwidth. A circuit net has none of these. A market connection has latency and nothing else. The common model had taken the shape of the first domain, which is exactly what the architecture forbids.

Before this RFC was written, one network, one circuit, and one finance scenario were expressed in the model below on paper, and a controller was walked through a solver step. Three results from that exercise are built in here:

1. Identities must be explicit in the manifest. Deriving them from names or from position would change the order of events whenever a scenario is edited.
2. A port may belong to several connections, and a connection may carry attributes per port.
3. Unit checking is split: the core checks that every quantity carries a unit and that every duration is a whole number of ticks; the domain checks dimensions.

## Terms

The terms of RFC 001 and of the specification's glossary apply. In addition:

| Term | Meaning |
|---|---|
| **Core field** | A field of the manifest that the core reads and validates. Listed in §3. |
| **Domain field** | A field the core carries but does not read. Validated by the domain it belongs to. |
| **Quantity** | A number with a unit, written as one token: `5ms`, `1.2ohm`, `0.01USD`. |
| **Reference** | A field that names another element of the manifest: a module, an actor, a port, a connection. |

## 1. The graph

**Rule 1.** The core graph consists of **actors**, **ports**, and **connections**.

| Element | Has | Belongs to |
|---|---|---|
| Actor | An identity, a name, a kind, a class, zero or more ports | The scenario |
| Port | An identity, a name, a type | One actor |
| Connection | An identity, a name, two or more port references | The scenario |

**Rule 2.** A connection joins two or more ports. The core attaches no meaning to the number of ports, to their order, or to any attribute of the connection.

**Rule 3.** A port may belong to any number of connections, including none.

**Rule 4.** A connection may carry attributes for the connection as a whole and attributes for each of its ports. Both are domain fields.

**Rule 5.** A port has a type, written `<domain>/<name>`. The domain prefix must be one of the domains the scenario declares. The core reads the prefix only.

**Rule 6.** An actor is backed by a **module** or is a **built-in** of a domain. Both are referenced from the same place in the manifest (§3.6).

### 1.1 Why a hyperedge

A circuit net joins every pin that shares a voltage: two, three, or twenty. A mechanical shaft joins a motor, a load, and a sensor. A market venue serves many agents. A link in a network happens to join two interfaces. The general case is a set of ports; the pair is a special case the network domain checks for itself.

## 2. Identities

**Rule 7.** Every actor and every connection carries a 32-bit unsigned identity, written in the manifest by its author or by the user interface. Actors and connections share one identity space: no actor and no connection have the same identity.

**Rule 8.** Identities 0 and 4,026,531,840 (`0xF000_0000`) and above are reserved. The Host uses the reserved range for origins that are not in the manifest: the source of interventions, the scenario's schedule, and each domain world.

| Reserved identity | Origin |
|---|---|
| 0 | None. Never a valid origin. |
| `0xF000_0000` | Interventions |
| `0xF000_0001` | Scheduled changes |
| `0xF000_0010` + *n* | The world of the *n*-th declared domain |

**Rule 9.** A port carries a 32-bit unsigned identity unique within its actor. Ports are not origins.

**Rule 10.** An identity is never reused within a scenario's history. An editor that deletes an actor does not give its identity to another. The manifest may record the next free identity for this purpose.

**Rule 11.** Names are for people. An actor's name is unique in the scenario; a port's name is unique in its actor; a connection's name is unique in the scenario. References in the text form of the manifest use names (§3.7), because a person reads them. The canonical encoding (§5) uses identities only.

### 2.1 Why explicit identities

RFC 001 orders equal-time events by origin (rule 16). If identities were assigned from the order of appearance in the file, inserting one actor above another would reorder every race between them. If they were derived from names, a rename would do the same. A stable identity written in the file is the only form that survives editing.

## 3. The manifest

**Rule 12.** A scenario is written in one TOML document. The document has the sections below. Unknown keys inside a core section are a validation error. Keys inside a domain section are passed to the domain.

### 3.1 Why TOML

| Candidate | Reason for or against |
|---|---|
| **TOML** | Unambiguous grammar, comments, readable diffs, a maintained parser in the Rust ecosystem under a permissive licence. Chosen. |
| YAML | Implicit typing turns `no` into `false` and `1e3` into a string or a number depending on the parser. A format that can mislead a reader is excluded by the project's principles. |
| JSON | No comments. Numbers lose units unless quoted. Diffs are noisy. |
| KDL, RON | Clear grammars, small ecosystems. Not excluded for later; not chosen now. |

### 3.2 Header

```toml
florn = 1                          # manifest schema version, integer
name = "ospf-triangle"             # scenario name, for people
domains = ["network"]              # one or more; order defines the world identities of rule 8
description = "Three routers in a triangle; link r3-r1 fails at 30 s."   # optional
next-identity = 200                # optional; see rule 10
```

**Rule 13.** `florn` is the schema version. A Host that reads a manifest with a newer major version refuses it with a coded error. A Host that reads an older version migrates it, and says so, or refuses with a coded error. It never guesses.

### 3.3 Time, order, seed

```toml
[time]
tick = "1ns"                       # "1ns", "1ps", or "1fs"
end = "60s"                        # a duration; the first event at or after it is not handled

[order]
tie = "by-identity"                # or "by-seed"
microsteps-per-tick = 1000         # optional; may only lower the Host maximum
events-per-instant = 100000        # optional; may only lower the Host maximum

[seed]
root = 42                          # unsigned 64-bit
```

`root` is mandatory. A run starts at it in both Hosts, in the application and in the runner, unless the person gives another seed (the runner's `--seed`); one file is then one run everywhere. Neither Host draws a seed for a scenario on its own.

**Rule 14.** `tick` and `end` are core fields, and both are mandatory. `end` must be a whole number of ticks. Every scenario is therefore a bounded experiment: the user interface shows where a run ends before it starts, memory and trace are bounded by construction, and "the run" has one meaning. A user who wants to go on past `end` does so by an intervention that sets a later end; it is recorded like any other intervention, so the longer run is reproducible too. A missing `end` is the validation error `manifest.missing-field`.

### 3.4 Limits

```toml
[limits.default]                   # applies to every class without its own table
budget = 10000000                  # executed work per activation
stack = 1024
memory = "4MiB"
effects-per-activation = 1000
payload = "64KiB"
pending-timers = 64
telemetry-per-activation = "16KiB"

[limits.router]                    # a class named by actors
budget = 50000000
```

**Rule 15.** A limit in a manifest may only lower the Host's maximum. A value above it is a validation error, not a silent clamp.

### 3.5 Modules

```toml
[modules.ospf]
sha256 = "9f2c…"                   # 64 hex digits; the identity of the module
contract = "florn:network/router@0.1.0"   # package and version the module must implement
```

**Rule 16.** A module is identified by the SHA-256 of its bytes. The Host refuses a module whose bytes do not hash to the declared value, and a module whose manifest declares a contract other than the one named here.

### 3.6 Actors

```toml
[[actors]]
id = 1
name = "r1"
kind = "module"                    # "module" or "builtin"
module = "ospf"                    # when kind = "module": a key of [modules]
class = "router"                   # optional; a key of [limits]; default "default"
ports = [
  { id = 0, name = "eth0", type = "network/ethernet" },
  { id = 1, name = "eth1", type = "network/ethernet" },
]

[actors.config]                    # domain field, opaque to the core
router-id = "10.0.0.1"
hello = "10s"
```

```toml
[[actors]]
id = 3
name = "motor"
kind = "builtin"
builtin = "circuit/dc-motor"       # when kind = "builtin": "<domain>/<name>"
ports = [
  { id = 0, name = "a+", type = "circuit/pin" },
  { id = 1, name = "a-", type = "circuit/pin" },        # ASCII, as RFC 012 rule 23 names it
  { id = 2, name = "speed", type = "circuit/signal-out" },
]

[actors.config]
r = "1.2ohm"
l = "0.5mH"
kt = "0.05Nm/A"
ke = "0.05Vs/rad"
j = "0.0001kgm2"
b = "0.00001Nms"
period = "1ms"
```

**Rule 17.** The core reads `id`, `name`, `kind`, `module` or `builtin`, `class`, and the `id`, `name`, and `type` of each port. `config` is a domain field. The domain validates it against the module's manifest or the built-in's definition.

**Rule 18.** A built-in is named `<domain>/<name>`. The domain prefix must be a declared domain. The domain defines which built-ins exist and what ports they have; the manifest states the ports it uses, and the domain checks them.

### 3.7 Connections

```toml
[[connections]]
id = 100
name = "l31"
ports = ["r3.eth1", "r1.eth1"]    # "<actor name>.<port name>"

[connections.attrs]                # domain field, for the connection
delay = "20ms"
loss = 0.001
cost = 40
```

```toml
[[connections]]
id = 104
name = "shaft"
ports = ["motor.shaft", "load.shaft", "encoder.shaft"]

[[connections]]
id = 100
name = "c-all"
ports = ["venue.gw", "mm1.gw", "mm2.gw"]

[connections.attrs.per-port]       # domain field, keyed by port reference
"mm1.gw" = { delay = "10us" }
"mm2.gw" = { delay = "50us" }
```

**Rule 19.** The core reads `id`, `name`, and `ports`. Every port reference must resolve. A connection with fewer than two ports is a validation error. `attrs` and `attrs.per-port` are domain fields. (Noted 2026-11-29, PR-55: so a circuit net, which is a connection of type `circuit/net`, has at least two pins; a pin joined to nothing is a port on no connection, which the circuit domain reports as `circuit.floating-node` or leaves to its element's own rule, and never a net of one pin.)

### 3.8 Scheduled changes

```toml
[[changes]]
at = "30s"
target = "l31"                     # a connection name, or "world:<domain>"

[changes.payload]                  # domain field
enabled = false
```

A change may also carry the intervention it is (release 0.5, RFC 015 finding C-1):

```toml
[[changes]]
at = "30s"
target = "r3"                      # an actor, a connection, or "world:<domain>"
kind = "node"                      # an intervention kind of a domain, or "message"

[changes.payload]                  # the intervention's content
up = false
```

A `message` change targets an actor and writes its port **by name** and its bytes as **hexadecimal text**:

```toml
[[changes]]
at = "600ms"
target = "ctl"
kind = "message"
[changes.payload]
port = "setpoint"
payload = "0000000000004440"       # pairs of digits 0-9, a-f, A-F; at most the `payload` quota's Host maximum, in bytes
```

**Rule 20.** The core reads `at` and `target`. `at` must be a whole number of ticks. The target must resolve to a connection of a domain or to a declared domain's world (`world:<domain>`). The payload is a domain field: the domain that owns the target checks it at validation. A change that would do nothing is refused with `change.unsupported`, naming the field: one addressed to an actor, to a connection no domain owns, or to a target its domain gives no change, one with an empty payload, or one with a payload key its domain does not apply as written. Where the domain's RFC names a more specific code for a key or a value (RFC 012 rule 15's `circuit.param-unknown`), that code is used, at the same field. A change that passes is applied at its instant; none is ignored. (Amended 2026-12-01, release 0.4.1: such changes were accepted and did nothing.) The change becomes an event of class 0 at the named tick, microstep zero, with the origin of rule 8. (Amended 2026-12-03, release 0.5, PR-61, RFC 015 finding C-1: **`kind`.** A change may carry `kind`; the change is then an intervention scheduled in the scenario: `kind` names an intervention kind (RFC 005 rule 26) of a domain, or `message`; `target` is an actor, a connection or `world:<domain>`; the payload is the intervention's content. The Host checks it at load, composed with the scenario; a refusal is this rule's, in whichever form the change is written (amended 2026-12-03, PR-61a): the domain's own code where it has one, otherwise `change.unsupported`, naming the field of the scenario (`changes[i].kind`, `changes[i].target`, `changes[i].payload.<key>`). `control.invalid` is for a request only. A change whose `kind` is the one it would be read as without one is checked as the change without it is; any other kind is read by the kind's domain as a request is (`check_intervention`). No kind that the target cannot take is ignored. A `message` takes `port`, the name of one of the target actor's ports (else `reference.unresolved`), and `payload`, hexadecimal text of an even number of digits `0-9a-fA-F` and nothing else, of at most the Host's `payload` maximum in bytes (else `manifest.too-large`, `text-bytes`); the target is an actor, and a built-in of a domain that accepts no `message` is refused at load (RFC 015 finding C-7). A change that carries `kind` may not use the keys `kind` or `target` in its payload for the framing the Host gives it. A change **without** `kind`, the form of 0.4, is read as the `link` intervention of the network for a connection and the `source` intervention of the circuit for its world; it and the same change written with that `kind` are the same run and the same digest. A change acts by the path an intervention does, at microstep zero of its tick, before the other events of that tick, and is a change, not an intervention, in the trace: its origin is rule 8's scheduled changes, and no `intervention.applied` is told for it. A change that carries `kind` and an empty payload would do nothing and is `change.unsupported`, naming `changes[i].payload`, as without it; a request with an empty content is refused with `control.invalid` naming `content`, whatever its kind (PR-61a). The text form names actors and ports (rule 11): "Keep as scheduled changes" writes a `source`'s actor by name and no identity beside a target. The canonical encoding (§5) writes a change as it did, except that one that carries a `kind` other than the one a change without `kind` would be read as (`link` for a connection, `source` for a domain's world) adds 16 to its target's tag and writes the kind as text after the identity. So a scenario of 0.4 keeps its hash, and the two forms of one change have one scenario hash as well as one run and digest.)

### 3.9 Views

```toml
[views]                            # opaque to the core; used by the user interface
layout = "triangle"
[views.positions]
r1 = [100, 100]
```

**Rule 21.** `views` is not read by the core and is excluded from the scenario hash (§5).

### 3.10 Domain sections

```toml
[network]                          # one table per declared domain; opaque to the core
solver = { }                       # the domain's solver profile, if it has one
```

**Rule 22.** Each declared domain may have one top-level table named after it. The core passes it to the domain unread. (Noted 2026-11-29, PR-55: the circuit's `[circuit]` table is its solver profile, the integration method, the steps, the tolerances, Newton's limits and the bounds of RFC 013 rule 2, and carries the domain's `faulted-policy` (RFC 012 rule 17); a scenario that declares the circuit without the table runs with every default, and an empty table is kept by every Host that reads the scenario, so that it is part of what is written back. The table `[views]`, a learner's positions of the schematic's boxes, is read by the shell only and is not part of the scenario's hash.) (Noted 2026-12-05, PR-64: the market's `[market]` table is its faulted-policy, the span of a price bar and its one instrument (RFC 015 rule 4); a scenario that declares the market needs it.)

## 4. Quantities and units

**Rule 23.** A quantity is one token: a number followed immediately by a unit. No space. A number is a decimal integer or a decimal fraction, with an optional exponent. The exponent, once the number is normalised, is at most 1000 in magnitude, and the number has at most 39 significant digits (a 128-bit mantissa); a larger exponent or more digits is `quantity.out-of-range` naming the field, with the number and the unit cut to 64 characters in the message (added 2026-11-03 by PR-32, SEC-005: nothing is built from a number the input chose). A quantity of a `real` field may begin with a minus sign (`-`, never `+`): `-5V`, `-0.2Nm`; a written `-0` is zero, with no sign. A time, a count and every other field whose value cannot be negative refuse a sign with `quantity.out-of-range` naming the field (added 2026-11-19 by the review of PR-41, RFC 012 finding F-17). Examples: `5ms`, `0.5mH`, `1e-3`, `24V`, `-12V`, `0.01USD`.

**Rule 24.** Every field the manifest schema declares as a quantity must carry a unit. A bare number in such a field is a validation error with a coded message that names the field and the expected dimension. (Noted 2026-12-05, PR-64: a price of the market is such a field and is written with its currency, `100.50CR`; RFC 015 rule 5.)

**Rule 25.** The core knows the dimension **time**. Its units are `s`, `ms`, `us` (alias `µs`), `ns`, `ps`, `fs`. A time quantity is converted to ticks with exact decimal arithmetic. A value that is not a whole number of ticks is a validation error that names the field, the value, and the smallest tick length that would make it whole. Zero is whole in every tick. A value that is whole but does not fit in 128 bits once converted to ticks (or to bytes, rule 26) is `quantity.out-of-range`, not a value that is not whole (added 2026-11-03 by PR-33).

**Rule 26.** The core knows the dimension **bytes**, used in `[limits]`: units `B`, `KiB`, `MiB`. Decimal multiples are not accepted.

**Rule 27.** Every other unit belongs to a domain. A domain registers its units with their dimension. The core parses the number and the unit text and hands both to the domain, which checks the dimension. (Noted 2026-11-29, PR-55: the circuit registers 95 units, each with its dimension (voltage, current, resistance, conductance, capacitance, inductance, power, frequency, torque, angular speed, inertia, friction, torque per current and voltage per speed; each with the prefixes RFC 012 rule 5 lists); a quantity written for a parameter or an attribute whose dimension is another is refused with `quantity.dimension`, and a field that is dimensionless takes no unit, or an empty unit text where the domain declares one (RFC 007 section 4).) (Noted 2026-12-05, PR-64: a currency of the market is a unit the market reads and nobody registers: it is never converted into anything else, and its symbol may be no unit of the core or of a domain the scenario declares (`market.currency`; RFC 015 rule 5).)

**Rule 28.** Dimensionless numbers are written without a unit, in fields the schema declares as numbers (for example `loss = 0.001`). Whether such a field is a probability, a count, or a ratio is the domain's definition.

### 4.1 Why one token

`delay = 5` tells the reader nothing. `delay = "5ms"` tells the reader and the Host the same thing. A field that holds a number and a separate field that holds its unit invites the two to disagree.

## 5. Canonical encoding and the scenario hash

**Rule 29.** The scenario hash is computed over the canonical encoding of the parsed manifest, never over its text. Formatting, comments, key order, and `views` do not change the hash.

**Rule 30.** The canonical encoding is defined by these rules, applied to the parsed model.

| Construct | Encoding |
|---|---|
| Unsigned integer | Little-endian, fixed width as declared (8, 32, or 64 bits) |
| Byte string, text | Length as unsigned 32-bit, then the bytes; text as UTF-8 |
| Quantity | The number in its shortest decimal form as text, then the unit as text |
| List | Length as unsigned 32-bit, then the elements |
| Map (domain field) | Length as unsigned 32-bit, then the entries sorted by key as UTF-8 bytes, each as key then value |
| Record (core structure) | Fields in the order this RFC lists them, no tags |
| Reference | The identity of the referenced element, never its name |
| Absent optional field | A single zero byte; a present one is a single one byte followed by the value |

**Rule 31.** The hash is SHA-256 over the encoding. It is the `scenario_hash` of RFC 001 rule 40.

**Rule 32.** Domain fields are encoded as maps of text keys to values, where a value is an integer, a decimal written as shortest text, a text, a quantity, a boolean, a list, or a map. A domain that needs another type encodes it as text.

### 5.1 Why the parsed model and not the text

Two files that differ only in a comment describe the same world. Two people who format TOML differently must get the same hash, or they cannot compare runs. Hashing the text would make the hash a property of the editor.

## 6. The package

**Rule 33.** A package is a ZIP archive with the extension `.florn`. It contains:

| Path in the archive | Content | Required |
|---|---|---|
| `manifest.toml` | The scenario | Yes |
| `modules/<sha256>.wasm` | One file per module the manifest references, named by its hash | Yes for every referenced module, unless the package is declared partial |
| `package.toml` | Package metadata: `florn-package = 1`, `partial = false`, `created-by`, free-text `notes` | Yes |
| `README.md` | For people | No |

**Rule 34.** On import, the Host hashes every module file and refuses the package if any hash differs from its name or from the manifest's declaration.

**Rule 35.** A partial package omits some modules. On import the Host lists the missing hashes and lets the user supply them. A partial package is never run as is.

**Rule 36.** A package contains no run record, no trace, no checkpoint, and no secret. Results travel in a separate file defined with the control interface.

**Rule 37.** Export is explicit. The user interface shows what a package will contain before it is written, including every module by name and hash.

### 6.1 Why ZIP

It is readable by every operating system and by the browser without a native helper. It allows a person to inspect a package with ordinary tools. Nothing in the package needs compression to be useful, and nothing in it needs a format the user cannot open.

## 7. Validation

**Rule 38.** Validation reports every error it can find in one pass, each as a stable code with typed parameters, as required by the control interface. The core reports the errors in the table below; a domain reports its own.

| Code | Meaning |
|---|---|
| `manifest.schema-version` | Unsupported `florn` value |
| `manifest.unknown-key` | Unknown key in a core section |
| `manifest.missing-field` | Required core field absent |
| `identity.duplicate` | Two actors or connections share an identity |
| `identity.reserved` | An identity in the reserved range |
| `identity.port-duplicate` | Two ports of one actor share an identity |
| `name.duplicate` | Two elements share a name where names must be unique |
| `reference.unresolved` | A module, actor, port, connection, or domain reference does not resolve |
| `domain.undeclared` | A port type, built-in, or world refers to a domain not in `domains` |
| `module.hash-mismatch` | Module bytes do not hash to the declared value |
| `module.contract-mismatch` | Module's own manifest names another contract |
| `connection.too-few-ports` | Fewer than two ports |
| `quantity.missing-unit` | A quantity field without a unit |
| `quantity.not-whole-ticks` | A duration that is not a whole number of ticks |
| `quantity.unknown-unit` | A unit neither the core nor the domain knows |
| `limit.above-maximum` | A limit above the Host's maximum |
| `time.end-before-change` | A scheduled change at or after `end` |

**Rule 39.** Validation allocates nothing proportional to a declared count before the declaration itself has been validated. A manifest that declares a million actors is refused by the limits before a million of anything exists.

## 8. Worked example: the network scenario

```toml
florn = 1
name = "ospf-triangle"
domains = ["network"]

[time]
tick = "1ns"
end = "60s"

[order]
tie = "by-identity"

[seed]
root = 42

[modules.ospf]
sha256 = "9f2c4e…"
contract = "florn:network/router@0.1.0"

[[actors]]
id = 1
name = "r1"
kind = "module"
module = "ospf"
class = "router"
ports = [{ id = 0, name = "eth0", type = "network/ethernet" },
         { id = 1, name = "eth1", type = "network/ethernet" }]
[actors.config]
router-id = "10.0.0.1"

[[actors]]
id = 2
name = "r2"
kind = "module"
module = "ospf"
class = "router"
ports = [{ id = 0, name = "eth0", type = "network/ethernet" },
         { id = 1, name = "eth1", type = "network/ethernet" }]
[actors.config]
router-id = "10.0.0.2"

[[actors]]
id = 3
name = "r3"
kind = "module"
module = "ospf"
class = "router"
ports = [{ id = 0, name = "eth0", type = "network/ethernet" },
         { id = 1, name = "eth1", type = "network/ethernet" }]
[actors.config]
router-id = "10.0.0.3"

[[connections]]
id = 100
name = "l12"
ports = ["r1.eth0", "r2.eth0"]
[connections.attrs]
delay = "5ms"
loss = 0
cost = 10

[[connections]]
id = 101
name = "l23"
ports = ["r2.eth1", "r3.eth0"]
[connections.attrs]
delay = "5ms"
loss = 0
cost = 10

[[connections]]
id = 102
name = "l31"
ports = ["r3.eth1", "r1.eth1"]
[connections.attrs]
delay = "20ms"
loss = 0.001
cost = 40

[[changes]]
at = "30s"
target = "l31"
[changes.payload]
enabled = false

[limits.router]
budget = 50000000

[views.positions]
r1 = [100, 100]
r2 = [300, 100]
r3 = [200, 260]
```

The circuit and finance scenarios of the paper test are expressed in the same grammar with no additional core field.

## 9. Verification

| Property | Test |
|---|---|
| Hash is independent of formatting | Two manifests differing in comments, key order, whitespace, and `views` have the same hash. |
| Hash depends on content | Changing one identity, one quantity, or one domain field changes the hash. |
| Identities are stable | Inserting an actor above another leaves the other's identity and all event keys unchanged. |
| Hyperedge | A three-port connection validates and the domain receives all three ports. |
| Multi-membership | One port in two connections validates. |
| Units | `delay = 5` fails with `quantity.missing-unit`; `delay = "1.5ns"` with `tick = "1ns"` fails with `quantity.not-whole-ticks` naming `1ps`. |
| Limits | A manifest limit above the Host maximum fails with `limit.above-maximum`. |
| Package | A package with a renamed module file fails with `module.hash-mismatch`. A partial package lists its missing hashes. |
| No pre-allocation | A manifest declaring 10⁷ actors is refused in bounded memory. |
| Schema | A manifest with `florn = 2` is refused with `manifest.schema-version`. |

## Alternatives considered

| Alternative | Reason for rejection |
|---|---|
| Two-ended links with latency and loss in the core | A circuit net and a market connection do not fit. |
| Identities derived from names or from position | Editing would reorder events. |
| Hashing the manifest text | The hash would depend on formatting. |
| YAML | Implicit typing misleads readers. |
| JSON | No comments; noisy diffs; units need quoting anyway. |
| Separate number and unit fields | They can disagree. |
| A tar archive | Not readable in the browser without a helper; less familiar to users. |
| Run records inside the package | A package describes a world, not an execution. Mixing them confuses what a hash identifies. |

## Consequences for other RFCs

| RFC | Must provide |
|---|---|
| 001 | Rule 45's canonical encoding is the one defined in §5 here, applied to trace records. |
| 002 — Guest contract | The module manifest format: contract, actor kind, ports, parameters with types and units, resource needs. The relation between a manifest's `config` and the module's declared parameters. |
| 003 — Module admission | Reading `[modules]` and `[limits]`; the admission version in the run identity. |
| 005 — Host architecture | The run record and result file (rule 36); the coded-message catalogue for §7; what the UI shows before export (rule 37). |
| Domain RFCs | Registered units; built-in names and ports; which port types exist; validation of `config`, `attrs`, `per-port`, `payload`, and the domain table. |

## Open questions

Resolved at acceptance on 2026-10-13, except where marked deferred.

| # | Question | Resolution |
|---|---|---|
| 1 | Should `end` be mandatory? | **Yes** (rule 14). Reviewed against the project's principles: a bounded experiment is the safe default, the UI can always say when a run ends, and nothing runs forever by omission. Continuation is an explicit, recorded intervention. |
| 2 | SHA-256 for both module identity and scenario hash? | **Yes.** Both are identities a person may verify with ordinary tools. The trace digest of RFC 001 is an internal, performance-sensitive chain and may use a different function; that choice stays with RFC 001. |
| 3 | A `revision` counter in the manifest? | Deferred to the UI external design. Nothing in this RFC depends on it. |
| 4 | Maximum sizes: actors, connections, ports per actor, manifest bytes. | Deferred to measurement in release 0.1 (NFR-013). The limits exist from the first release; their values come from measurement. |
