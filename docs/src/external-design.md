# External Design

| | |
|---|---|
| **Document** | florn external design, revision 4 |
| **Status** | Revision 4 **proposed** 2026-12-02 for the owner's acceptance: the market workspace, with the decisions of §10.2. Revision 3 was proposed 2026-10-31: the circuit workspace, with the decisions of §10.1. Revision 2 was accepted 2026-10-14, with the five decisions of §10 taken, and supersedes the draft of 2026-09-28. |
| **Owner** | nabbisen |
| **Scope** | What a person or a program sees of florn: the system's boundaries, the personas and their journeys, the user interface, the control interface, the files, the failure semantics, the hosting, and the vocabulary. |
| **Not here** | How the Host is built (RFC 005), what a guest is (RFC 002), how a module is admitted and limited (RFC 003), the scenario model and package (RFC 004), determinism (RFC 001), the threat model (RFC 006), the error catalogue (RFC 007). This document cites them and does not restate them. |
| **Change history** | Revision 1, 2026-09-28: draft, with a role model, a workspace model, an authorization matrix, a data model, and a threat model. Revision 2, 2026-10-14: the role, workspace, and authorization models are retired (florn is a single-user local tool, SEC-010); the data model and the threat model moved to the RFCs; the user interface, the personas, the control interface, and the vocabulary are designed from the accepted requirements, RFC 001 to 005, and the Stage 0 proofs of concept. Accepted the same day; §10 records the decisions. Amended 2026-10-20 (release 0.1.0): the runner's replay takes the scenario and the modules again. Amended 2026-10-31 (after release 0.3.0): the checkpoint file in §3.9, the runner's `resume` and the 0.3 options, the measured capacity figure. Revision 3, 2026-10-31 (release 0.4.0, proposed): the circuit workspace of RFC 012 to 014 — journey J7, the schematic and the plots (§3.2), the inspectors of a plant (§3.6), the states of a plant that stops converging and of a replay compared within tolerance or not at all (§3.8), the additions to the control interface (§4), the circuit's terms (§8), the decisions of §10.1, and the traceability row of §3.2; the Newcomer persona's planning cell. Revision 4, 2026-12-02 (release 0.5.0, proposed): the market workspace of RFC 015 to 017 — journey J8, the price chart, the book ladder and the profit and loss table (§3.2), interventions kept as scheduled changes with their `kind` (§3.4, §3.5), the inspectors of the venue, a session and a flow (§3.6), the market's statement that it is a model (§7), the market's terms (§8), the decisions of §10.2, and the traceability rows of §3.2 and §3.6. |

Requirement identifiers refer to the [requirements specification](./requirements.md). RFC numbers refer to `rfcs/` in the repository.

## 1. System context

florn is one application that runs on one person's machine. At its boundary there are five parties.

| Party | What it is | What crosses the boundary |
|---|---|---|
| **The user** | One person, at a graphical interface or a command line. There are no accounts, roles, or shared workspaces (SEC-010). | Commands, files the user chooses, and what the user reads on the screen. |
| **The application** | The Browser Host with its user interface, served from a versioned address and running entirely in the browser; or the Native Host, headless from the first release and graphical later. | Nothing leaves the machine unless the user exports it (WEB-002). The browser application makes no request to any origin but its own (WEB-009). |
| **Guest modules** | WebAssembly modules the user supplies or that come bundled. Untrusted (SEC-001). | Only the functions of their contract, bound at admission (SEC-002). No clock, file, network, or process access (SEC-003). |
| **Files** | Scenarios, packages, modules, run records, and the diagnostic log, on the user's disk. | The durable form of everything. Storage inside the browser is a cache (WEB-012). |
| **The distribution origin** | The address from which a version of the application is loaded. Each released version has an immutable address and never updates itself under a user (WEB-010). | The application's own files, once; afterwards the application starts offline (WEB-003). |

A sixth party, native external resources — real network interfaces, host files, devices — exists only for the Native Host, only through explicit capability profiles, and only after release 0.6 (MIG-006). Nothing in this document depends on it, and no interface in florn pretends to be portable while depending on it.

## 2. Personas and journeys

### 2.1 Personas

| Persona | Who, in the first releases | Works with | Designed for in |
|---|---|---|---|
| **Learner-operator** (primary) | The owner | The graphical interface: build, run, break, inspect, save, replay | Release 0.2 |
| **Module author** | The developer, then the owner | The guest contract, the SDK, the conformance kit | Release 0.1 |
| **Automation user** | The verifier and continuous integration | The headless runner, manifests, run records, digests | Release 0.1 |
| **Domain developer** | The developer | The core crates, a domain's world and contract | Release 0.2 |
| **Newcomer** | Nobody yet: a person who did not build florn. The first test with such people — alone with the application, journeys J1, J3, J4, J5 and the procedure of going back — is planned for release 0.3 and runs at the owner's pace; its findings become issues | The same graphical interface | Release 0.3, with that test |

The learner-operator wants to understand *why* a system behaves as it does by watching it and changing conditions; does not want to read a protocol specification first, to configure a solver, or to guess what a control will do; and succeeds when, after a session, they can explain what they saw. The newcomer is the design target for clarity: the interface shows the minimum first, and the owner's familiarity with florn is not the standard (UI-012).

### 2.2 Journeys

A journey is one complete task. A release is accepted when its journeys work (requirements §22).

| # | Journey | Release | Acceptance |
|---|---|---|---|
| J1 | Open a bundled learning lab, run it, watch neighbours form and routes converge in the topology, the timeline, and the inspector. | 0.2 | AC-008 |
| J3 | Break a link during the run; watch reconvergence; step through events; inspect a packet. Replay the run with its intervention and get the same digest. | 0.2 | AC-009 |
| J4 | Save the scenario to a file; reload it; replay the same run, including the intervention. | 0.2 | AC-010 |
| J2 | Build a topology from nothing: place routers, connect them, set link delay and loss. | 0.2 | AC-011 |
| J5 | Import a module from a file, see its manifest and hash, place it in a topology, run. | 0.3 | §22.3 |
| J6 | Run the same scenario headless on the Native Host and compare the digest with the browser's. | 0.1 | AC-001, AC-003 |
| J7 | Open the motor lab, run it, watch the speed settle and the controller's samples step along it, see the load step, change the set point, export the run with its trace and payloads, and replay it to a match or a match within tolerance. | 0.4 | §22.3 |
| J8 | Open the market lab, run it, watch the price form in the chart, the ladder move and the profit and loss table change; see the two trend followers earn differently because of latency; halt trading by an intervention at a later time and see orders rejected with `halted` in the timeline; keep the intervention as a scheduled change and save the scenario, the keep dialog showing no warning; export the run record with its trace, and replay it under the Native Host to `matched` (RFC 017 rule 10). | 0.5 | §22.3 |

Across all journeys: the language switches without reload and Japanese is typed through an input method (AC-012); no request leaves the origin (AC-013); the application starts offline (AC-014); every control works by keyboard (AC-015); the owner confirms that each control did what its label led them to expect (AC-016).

## 3. The user interface

### 3.1 Principles

| Principle | Statement | Requirement |
|---|---|---|
| Minimum first | The default view shows what the current task needs. Advanced information is one deliberate step away, never hidden and never forced. | UI-012 |
| A control says what it does | Every control's label states its effect, including the unit of a step and the instant at which an intervention applies. No control changes the logical world without saying so. | UI-003, DES-011 |
| States, not failures | A fault, a limit, an invalid scenario, or a capacity problem is shown as a state with a cause and a next step, in the user's language, never as a generic error. | UI-009, CTL-003 |
| Nothing silent | What the application cannot do, it says: shared memory unavailable, a limit approached, actors swapping, a run that diverges on replay. | WEB-007, NFR-004 |
| The same thing has one name | Labels use the glossary term (§9). Replay and playback are two words for two things. | UI-011, glossary |
| Canvas content has a twin | Everything drawn on a canvas exists as page content too: a list or table with the same elements, selectable by keyboard. | UI-008 |
| The display never touches the run | Rendering, pacing, panels, and inspectors cannot change the trace. Inspection never calls a live guest. | UI-007, DES-012 |
| Emulation has limits, and they are stated | Where a result is shown, the interface says that guests run under zero-time execution without an operating system, and what that proves and does not prove. | UI-014 |

### 3.2 Layout

One window, one scenario, one run at a time.

```text
+------------------------------------------------------------------------------+
| florn  [scenario name]   Run ▸  Pause ‖  Step ▾  Speed ▾  Reset  Go to…      |
|         Language ▾   Status: t = 12.000 s · running at 1×   · Available offline |
+---------------------+-------------------------------------+------------------+
| Actors              |                                     | Inspector        |
| (list: the twin of  |   Topology / scene                  |  of the selected |
|  the canvas)        |   (2D canvas; pan, zoom, select)    |  actor, link,    |
|                     |                                     |  message, world  |
+---------------------+-------------------------------------+------------------+
| Timeline  (events in order; filters; "step to here")        | Plots (optional) |
+------------------------------------------------------------------------------+
```

| Area | Content | Requirement |
|---|---|---|
| Header | Scenario name; run controls; language; status line (logical time, pacing, offline state, capacity or swapping notice when relevant) | UI-003, UI-011, WEB-007 |
| Actor list | Every actor by name, in a list that is one Tab stop; arrow keys move inside it; Enter selects. The accessible twin of the canvas. | UI-008 |
| Topology or scene | The domain's view: nodes, connections, moving messages; for the circuit domain a schematic of the plant (RFC 014 rule 6); for the market domain a price chart of candles in one ink with volume below, the book ladder and the profit and loss table, and the sessions' topology one key away (RFC 017 rule 6); the chart's accessible twin is a table of the bar at the cursor (RFC 017 rule 7). Drawn by the scene layer on a 2D canvas (RFC 005 §8). | UI-001, NET-008, PHY-011, FIN-007, FIN-008 |
| Inspector | The selected element's details (§3.6). Fields are enabled only when something is selected. | UI-004 |
| Timeline | The ordered events of the run (§3.7). | OBS-004 |
| Plots | Sampled values over logical time, when a domain defines them: for the circuit domain the sensors' and the controllers' series, with each controller sample marked as a step (RFC 014 rules 1 to 8). Visible together with the rest when the window allows (UI-005); otherwise a tab. | PHY-011, UI-005, OBS-009 |

Each domain has its workspace with the same frame and run controls and its own scene, inspectors, and plots (UI-001, OBS-009). Panels can be resized; none can be lost: a hidden panel is reachable from the header.

### 3.3 Run controls

| Control | Label (English) | What it does | Effect on the logical world |
|---|---|---|---|
| Run | Run | Advances the run at the chosen speed until paused or until `end`. | None: pacing (RFC 001 rule 9) |
| Pause | Pause | Stops advancing at the next instant boundary. The status line shows the instant. | None |
| Step | Step one event · one instant · one tick · to a tick | Advances by the unit shown on the control (RFC 001 §2.1). The unit is part of the label; the default is one event. | None |
| Speed | 0.1× · 1× · 10× · as fast as possible | Sets pacing: logical time per wall-clock time. | None |
| Reset | Reset | Ends the run and returns to tick 0 with the same inputs. Interventions of the ended run are kept as a list the user can keep as scheduled changes or discard. | A new run |
| Go to time | Go to… | Enters a tick or a time with a unit. Backward: restores the nearest checkpoint and executes forward (RFC 001 rule 53; release 0.3). Forward: runs to there. | None |
| Continue past end | Continue to… | Offered when the run has reached `end`. Sets a later end. | An intervention, recorded (RFC 004 rule 14) |

The status line always shows the current instant as a time with a unit and as a tick on request, whether the run is paused or running, the pacing, and whether the run has interventions ("This run has 2 interventions; replay applies them.").

### 3.4 Authoring

| Action | How | Rule |
|---|---|---|
| Place an actor | From a palette of actor kinds: the bundled modules and built-ins of the scenario's domains, and imported modules. The interface assigns the identity (RFC 004 rule 7) and a name the user can change. | UI-002, BUS-008 |
| Connect | Drag from a port to a port; or select two ports and connect. A connection may join more than two ports where the domain allows (RFC 004 rule 2). | BUS-001 |
| Set attributes | A form from the actor kind's parameters (RFC 002 rule 12) or the domain's connection attributes. Quantities are typed as one token with a unit (`5ms`, `1.2ohm`); the field shows the expected dimension and refuses a bare number with the reason (RFC 004 rules 23 to 25). | DATA-010 |
| Schedule a change | "At 30 s, take this link down" is a scheduled change in the scenario (RFC 004 §3.8), listed under the timeline before the run starts. From release 0.5 a change may carry an intervention's `kind`, and a market change always does (RFC 015 finding C-1). | RFC 001 §7.1 |
| Validate | Continuously, with every error shown at the field it concerns and in a list, each with its code and text (RFC 004 §7). A scenario with errors cannot run; the Run control says why. | SEC-005, UI-009 |
| Edit during a run | Allowed as interventions: the change applies at the next instant boundary, the interface shows at which, and the run's intervention list grows (§3.5). | DES-011, BUS-008 |

Every scenario has an `end` (RFC 004 rule 14). The interface asks for it when a scenario is created and shows it before the run starts.

In release 0.4 a circuit scenario is loaded (a bundled lab, or a file), its parameters, solver profile and interventions are edited, and it is saved; placing built-ins and drawing nets is a later release, and the interface says so where the palette would be (RFC 014 rule 16). For the circuit domain this is a recorded limitation of UI-002.

In release 0.5 a market scenario is edited the same way: its parameters, sessions and scheduled changes; placing a venue or a flow graphically is a later release (RFC 017 rule 15). For the market domain this is a recorded limitation of UI-002.

### 3.5 Interventions

An intervention is any change the user makes to the running world: breaking or restoring a link, changing a parameter, adding or removing an actor, halting or resuming trading, continuing past `end`.

1. The control that causes it says so ("Take link l31 down at the next instant").
2. The Host applies it at the next instant boundary and reports the instant; the interface shows it ("applied at 30.000 012 s") and adds it to the run's intervention list.
3. The timeline shows it as an event of its own class, distinguishable from the scenario's scheduled changes.
4. Replay applies the recorded interventions at their instants (RFC 001 rule 36); the interface says so before replay starts.
5. The user can turn a run's interventions into scheduled changes of a new scenario ("Save as scenario with these changes"). From release 0.5 every intervention can be kept: a change may carry `kind`, and "keep" always writes it; a change without `kind`, the only form of 0.4, is still read (RFC 015 finding C-1). A kept intervention acts at the start of its tick and is a change, not an intervention, in the trace. For one requested for a later tick that changes nothing the actors see; one applied at once moves before the other events of its instant, and the keep dialog says so for that kind only. Nothing is saved as a change that would do nothing (RFC 004 rule 20). In 0.4.1 an intervention addressed to an actor, such as a message or a node taken down, or a frozen signal, could not be kept, stayed in the list, and said why.

### 3.6 Inspectors

| Selected | Shows | Never |
|---|---|---|
| Actor | Name and identity; kind and module hash; configuration as declared by the manifest with units; status (running, faulted with the fault kind and metered work, not resident); the faults of this run; the telemetry channels with their latest values and a link to the plot; "open in timeline". | Reads the guest's memory; calls the guest (DES-012). Inspection that needs guest code runs on a copy restored from exported state (RFC 005 rule 19). |
| Connection | Name and identity; its ports; the domain's attributes with units; the messages in flight on it. | |
| Message | Origin, sequence number, instant sent and delivered; the raw bytes; the decoded fields where the domain provides a decoder (NET-007). | Decodes with guest code. |
| World | The domain's state: for a plant the solver's step proposal, method, last iterations and rejected attempts and, when it stops, why and what to change (RFC 013 rule 17; RFC 014 rule 9); for a market the model price and the trading state (RFC 016 rule 14); the link table. | |
| Built-in (circuit) | Its kind and parameters as written; from the last accepted step its pin voltages and current; a sensor's last sample. | Advances the plant to show a value (RFC 012 rule 8). |
| Controller (circuit) | Its parameters and its last `control` report: what it read, what it set, the error it computed. | Calls the guest. |
| Net and signal (circuit) | A net's voltage; a signal's held value, its unit and its producer. | |
| Venue (market) | The instrument, the trading state, the last trade and the bar in progress; the best five levels of each side (price, quantity, number of orders), and every level on request; a row per session: owner, "faulted" and when, position, cash, profit and loss or "no price yet", resting orders, messages in flight and messages not sent. Amounts exact, in the currency; a position and a profit and loss with a sign and a word (RFC 016 rule 14; RFC 017 rules 4 and 5). The statement that the market is a model (§7). | Changes the book or the accounts: it reads the state after the last handled event (RFC 001 rule 39). |
| Session (market) | Its latency; its market data's delay, the latency plus one tick (RFC 016 rule 4); its limits; its row of the venue's table. | |
| Flow (market) | Its parameters; its resting orders; the orders it did not send, with the reason of the last; the model price, labelled "the model price: a seeded model, not a real market". The statement that the market is a model (§7). | |

Editing in an inspector before a run changes the scenario; during a run it is an intervention (§3.5).

### 3.7 Timeline

The ordered record of the run: activations, messages, timers, faults, interventions, scheduled changes, and domain events, each with its instant, its origin, and its target. Filters by actor, by kind, and by time window. "Step to here" advances or, from release 0.3, moves backward to the selected event's instant. The timeline reads the trace; it is never a source of truth of its own (RFC 001 rule 44).

For a market run the timeline shows by default the changes, interventions, warnings, faults and rejections; the orders and the venue's reports, one record each, are a filter away (RFC 017 rule 6).

### 3.8 Faults, limits, and errors

Every message the Host produces for the user is a stable code with typed parameters; the interface turns it into text in the user's language (CTL-003, RFC 007). The interface presents it as a state with three parts.

| Part | Content |
|---|---|
| What happened | One sentence in the glossary's words. |
| Why | The cause the Host knows: the fault kind, the limit and its value, the field and the rule, the capacity and the need. |
| What to do | The next step the user can take: raise a limit in the scenario, fix the field, reduce the scenario, replace the module, export the diagnostic log. |

| Situation | Example of the state as shown |
|---|---|
| An actor's activation exhausted its budget | "Router r3 stopped at 12.4 s: its activation exceeded the execution budget (10,000,000 units). Its later events are dropped, as the scenario's policy says. Raise `budget` for class `router` in the scenario, or inspect the module." |
| A scenario field is wrong | "`delay` on link l31 needs a unit: 5 is not a duration. Write `5ms`." |
| The scenario is larger than this browser can hold | "This scenario needs 300 resident actors; this browser can hold 123. Run it on the Native Host, or reduce the scenario." (From release 0.3: "…or let florn swap actors, which slows the run by about 10×.") |
| Shared memory is unavailable | One line in the status area: "Telemetry uses messages on this page; shared memory is unavailable." The run is unaffected. |
| Replay diverges | "Replay diverged between records 12,000 and 22,000. The run's inputs or this version of florn differ from the recorded ones. Export both run records to compare." |
| Replay matches within tolerance (a plant, on another Host) | "Replay matches within tolerance: 14 of 2,000 values differ in the last bits; the largest difference is 2.2e-16 rad/s, on m1.speed at 0.41 s." |
| Replay cannot be compared (a plant) | "The digests differ and this record has no payloads, so the values cannot be compared. Export the run with its trace and payloads." |
| A plant stops converging | "The plant stopped at 0.41 s: the solver could not converge at its smallest step (device d1, 50 iterations). Raise `newton.max-iterations`, choose `gear2`, lower `min-step` where it is above one tick, check the device model, or let the plant `hold` while the controller keeps sampling." |
| A market would be too busy for one instant | "This market could need 118,776 events at one instant; the limit for the market is 50,000. Use fewer distinct latencies, or lower `max-resting` or `max-in-flight`." (RFC 016 rule 13) |
| An agent faulted | Its row of the profit and loss table says "faulted at 61.2 s"; its resting orders were cancelled; its position and profit and loss stay as they were (RFC 016 rule 9). |
| An agent sends more than its session allows | A warning, once per session: "Agent a2 sent more than `max-in-flight` allows; 140 messages were not sent." The session's inspector keeps the count (RFC 016 rule 3). |
| The machine failed the Host | "The run ended: the machine could not provide memory within the limits. This condition is not reproducible; it is recorded in the diagnostic log." (RFC 001 rule 65) |

Three families are never mixed (CTL-004): a value a guest receives from a domain function is the guest's business and is not shown as an error; a fault is a trace record and a state of an actor; an error of the user's input is a state of the form.

### 3.9 Files: save, load, export, import

| What | File | Contains | Rule |
|---|---|---|---|
| Scenario | `name.toml`, the manifest | The scenario (RFC 004 §3) | Readable in a diff; saved and loaded by the user (DATA-004) |
| Package | `name.florn` | The manifest and the modules it references, by hash (RFC 004 §6) | For sharing a world |
| Module | `name.wasm` | A guest with its manifest (RFC 002 §3) | Imported by the user; admitted before it can act |
| Run record | `name.florn-run` | The run's identity and inputs, the digests, optionally the trace and the diagnostic log (RFC 005 rule 29) | For reproducing and comparing a run; never contains scenario text or module bytes |
| Checkpoint | `name.florn-checkpoint` | The run's identity and inputs by hash and the state of every actor and domain at an instant (RFC 009 §2); added in release 0.3.0 | For continuing a run later or elsewhere, and for loading in the application; refused for other inputs with `checkpoint.mismatch` naming the field |
| Diagnostic log | Part of the run record, or alone | Admission results, faults, limit events, interventions, capacity notices (SEC-008) | Exportable on its own |

Rules the interface follows:

1. **The file is the durable form.** Scenarios and run records kept inside the browser are a cache, and the interface says so where they are listed ("kept in this browser; export to keep") (WEB-012).
2. **Export is explicit and previewed.** Before any file is written, the interface lists what it will contain — every module by name and hash, whether payload bytes are included, the size — and the user confirms (RFC 004 rule 37, RFC 005 rule 30, SEC-007).
3. **Import shows before it admits.** A module imported from a file is hashed and its manifest shown — contract, kind, ports, parameters, needs — before it can be placed; a module without a manifest is refused with the reason (WEB-005, ACT-009). A package lists its modules and their hashes; a partial package lists what is missing (RFC 004 rule 35).
4. **Nothing leaves by itself.** There is no sharing feature that sends anything anywhere; sharing is a file the user hands over (SEC-006).

### 3.10 Replay and playback

| | Replay | Playback |
|---|---|---|
| What it is | Executing the run again from its inputs (RFC 001 rule 49) | Displaying a stored trace; nothing executes |
| Control | "Replay this run" | "Play back the recorded trace" |
| Result shown | "Replay matches the recorded run at every stored point", or the first interval of divergence (§3.8) | The timeline and the scene move; no actor runs |
| Needs | The scenario, the modules, the version of florn that produced the run | The trace with payloads |

The two words are never exchanged, in the interface or in the documentation.

### 3.11 Accessibility

The conformance target of UI-008 is **WCAG 2.2 level AA** for everything that is page content, plus these rules for the canvas, which the standard does not cover:

| Rule | Why |
|---|---|
| Every canvas has an accessible twin (§3.2) and a text description of what it shows, updated when the selection or the counts change. | Text on a canvas is invisible to assistive technology. |
| Every list is one Tab stop; arrow keys move inside it; the focused element is always visible and inside the viewport. | A 500-item list was 500 Tab stops in a proof of concept until this rule existed. |
| Status is never colour alone: a faulted actor has a shape and a word, not only a colour. | UI-008 |
| Live status changes (instant, fault, limit) are announced through a live region, at most a few times per second. | Screen readers; the status line is reactive at 2 Hz, not 60 Hz. |
| Motion can be reduced: with the operating system's reduced-motion preference, messages are shown at their positions without animation, and the frame rate of the scene is lowered. | Vestibular safety; also performance. |
| Keyboard tests of the conformance kit bound the number of Tab presses between landmarks. | A test that is allowed to press Tab 600 times proves nothing. |

### 3.12 Internationalisation

| Rule | Detail |
|---|---|
| Every user-visible string comes from a catalogue; keys are checked by tests; a missing key is a failing test. | UI-011; verified in the UI proof of concept |
| First release: English and Japanese. The language switches without reload and keeps everything the user typed. | AC-012 |
| Strings are whole sentences with named placeholders; no concatenation of fragments; plural forms per language. | Japanese and English order their parts differently. |
| Numbers, units, and times are formatted in the interface from values with units; the logical world knows no locale (RFC 001 rule 63). | DES-010, DATA-010 |
| Text fields work with input methods: the interface never writes into a field while the user composes; the field is set only when the selection changes. | Verified with fcitx5 and mozc in Chromium and Firefox |
| Glossary terms have one translation each, used everywhere (§9). | Consistency |

### 3.13 Performance transparency

The interface says what limits a run (NFR-004): the status line shows "limited by: actors · solver · telemetry · display · memory · swapping" when a run cannot keep its chosen pacing, the probed capacity at start-up ("this browser holds about 123 resident actors"), when actors are being swapped and at what cost, and dropped telemetry records on the display path if any (the trace is never affected). The frame budget is a measured figure, not an assumption: draw time at the 95th percentile at most 8 ms and at most 1% of frames longer than twice the display's cadence, with 500 nodes and 200 moving messages (RFC 005 rule 40).

### 3.14 Structure

The interface has three layers — view model, scene, shell — as RFC 005 §8 defines; the browser shell uses Leptos on a 2D canvas. The native shell is decided at the start of Phase 6, by an evaluation and a one-screen spike like the browser shell's, before any Phase 6 implementation; the roadmap carries that as a scheduled item so that it cannot drift. Everything in §3 is a property of the view model and the scene except the framework-specific rendering, so it holds for both shells.

## 4. The control interface

Every front end — the browser interface, the native interface, the headless runner, a script — is a client of one transport-independent interface of commands, queries, subscriptions, and notifications (CTL-001, RFC 005 §6). This section shows it from the client's side.

| Journey step | Commands and queries |
|---|---|
| Open a scenario | `load-scenario` (manifest or package); `scenario` query for the interface to render; validation notifications |
| Start | `new-run` with a seed the user chose or "choose for me" (the seed is then shown; it is an input); `support` and `capacity` queries at start-up |
| Run, pause, step, speed | `advance` with its unit, `pause`, `set-pacing` — none changes the logical world |
| Break a link | `intervene` with the domain's payload; the notification names the instant at which it applied |
| Inspect | `actor`, `trace-window` queries; `telemetry` and `events` subscriptions; nothing calls a guest |
| Save, export | `export` with a preview first; the file kinds of §3.9 |
| Replay | `replay` with a run record; the comparison notification |
| Go back, branch (0.3) | `checkpoint`, `restore`, `branch` |

Rules that every client can rely on: a command is validated before it acts, and an invalid command changes nothing and produces a coded notification (CTL-002); only `intervene` (and, from 0.3, `restore` and `branch`) changes the logical world, and each such command is recorded as an input (DES-011); every notification is a code with typed parameters, and the client owns the text (CTL-003); a client and a Host of different interface versions refuse each other with a code.

The headless runner (`florn` on the command line) is the automation user's front end: `florn run <scenario> [--seed N]` prints the digest and writes a run record; `florn replay <run> <scenario> --modules <dir>` prints the comparison (a run record carries the hashes of the scenario and the modules, not their bytes, so both are given again and checked; amended 2026-10-20 with release 0.1.0); `florn admit <module>` prints the manifest and the admission result; `florn probe` prints the capacity (AUTO-001). The whole control interface also has a **text form on standard streams**, designed now on one assumption and implemented with the native shell in Phase 6, or earlier if a script needs it first. The assumption: `florn serve --stdio` reads one command or query per line and writes one notification or answer per line, each a JSON object with the same names, fields, and codes as the canonical interface (RFC 005 §6), with binary payloads as base64 and the interface version in the first line each way. Nothing in the interface is text-specific, so this form can be added without changing a client's model; the native shell's in-process transport and this text transport are designed together because they are the two transports the browser does not use. Release 0.3.0 added `florn resume <checkpoint> <scenario>`, which continues a run from a checkpoint file, and the run inputs `--cost-model N` (RFC 010) and `--residency resident|swap` (RFC 009); the usage text of `florn help` is the reference (amended 2026-10-31).

Release 0.4.0 adds to version 1 (RFC 012 section 11): `trace-window` entries carry the payloads of the reports, a new `inspect` query answers for a built-in (its kind, parameters and state), a net, a signal and the world, `replay` answers `matched`, `within-tolerance`, `diverged` or `needs-payloads` (RFC 013 rule 20), and the display stream's version is 2.

Release 0.5.0 adds to version 1 (RFC 015 section 9): a scheduled change may carry an intervention's `kind` (C-1); a domain declares the series it draws, and a series may be an integer field (C-2 (a) to (c)); an `inspect` answer may carry exact amounts and tables, as a trailing optional section an older front end ignores (C-2 (d), (e)); a `message` intervention to a built-in is refused with `control.invalid` (C-7).

## 5. Failure and recovery semantics

What the user sees and what is recorded, for every class of failure.

| Failure | Scope | What the user sees | What is recorded | Recovery |
|---|---|---|---|---|
| Guest trap, budget, stack, quota, or contract violation | One activation, then the actor | The actor's state changes to faulted with the kind; the scenario's policy for its later events is shown (ACT-011) | A fault record in the trace; the diagnostic log | Reset the run; raise the limit; replace the module. The run stays reproducible: the fault is part of the trace. |
| Memory refused to a guest within its limit, or the engine's own stack exhausted | The run | "The run ended; this condition is not reproducible" (RFC 001 rule 65) | The diagnostic log, marked not reproducible | Run again; or on the Native Host |
| Invalid scenario | Loading | Every error at its field with code and text | Nothing runs | Fix the fields |
| Module refused at admission | Import or loading | The reason, with the feature, import, or limit named | The diagnostic log | Replace the module; raise the limit |
| Capacity exceeded | Starting | The need and the capacity, before anything is instantiated | The diagnostic log | Reduce; the Native Host; swapping (0.3) |
| A built-in faults (a defect of the Host, from 0.5) | The run | The run ended with `host-fault`, naming the built-in (`run.builtin-faulted`) | A fault record; the diagnostic log | Report it; nothing in the scenario causes it (RFC 015 finding C-6) |
| Solver non-convergence | A domain's step | A state of the world inspector with the step and the policy applied | A domain event in the trace | Change the solver profile or the step |
| Telemetry dropped on the display path | Display | A count in the status area | Not in the trace | Nothing to recover: the trace is complete |
| Replay divergence | A replay | The first divergent interval and the likely reasons | The comparison in the diagnostic log | Export both run records |
| Corrupt or mismatched checkpoint | Restore (0.3) | Refused with the mismatch named (module hash, admission version, cost model) | The diagnostic log | Use a checkpoint of this run |
| Browser storage evicted | The cache | Items that were only in the browser are gone; the interface said they were a cache | — | Files on disk are unaffected |

The principle: a recoverable failure never changes the meaning of a run silently. Faults are visible in replay; a restored checkpoint preserves scenario and module identity; loss on the display path is never confused with loss of state.

## 6. Hosting and distribution

| Rule | Detail |
|---|---|
| Each released version lives at an immutable address: `…/0.2.0/`. The application never updates itself under a user; the user opens the version they want (WEB-010). | A run recorded under one version can be reproduced under it. |
| The hosting requirement is the isolation headers and the Content Security Policy of RFC 005 rule 33, on every path. | Shared memory for telemetry; nothing cross-origin; no inline or generated script. |
| A host that cannot set headers can still serve florn; the application then uses the message transport and says so in one line. | Measured at no cost at 2,000 telemetry records per frame. |
| After one visit the application starts offline; the interface shows "Available offline" once the cache is complete (WEB-003). | The service worker serves cached responses with the same headers. |
| The interface shows the version it is, where it was loaded from, and whether it is cross-origin isolated, on request. | Support and bug reports. |

## 7. Limits of emulation, as stated to the user

The interface and the documentation state, where a result is shown (UI-014):

> Actors run their real code, but under florn's rules: an activation takes no logical time, there is no operating system, no clock, and no network stack beneath the actor, and the world around it — links, a circuit, a market — is simulated by florn. What you see proves how the actor's logic behaves under those rules. It does not measure the actor's speed on real hardware, and it does not prove that a real network or device would behave the same way. The metered work of each activation is recorded, so that a later version can relate it to time.

A market says more, because there is no real behaviour it emulates (RFC 015 section 1). The first paragraph of the market lab's story, the guide's market chapter, the lab list's line for `market-lab`, and the venue's and the flow's inspectors each state, in both languages and from one set of catalogue keys (RFC 017 rule 9):

> The venue and its flow are a seeded model, not a real market. Prices are in an invented currency. Nothing here predicts any real price.

## 8. Vocabulary

The glossary of the requirements specification (§1) binds this document, the interface, and the public interfaces. Rules for its use (from the glossary paper test):

| Surface | Rule |
|---|---|
| Interface labels | The glossary term in English; one translation per language in the catalogue. |
| Public interfaces: WIT, manifest, control interface, files | The glossary term in kebab-case: `actor`, `connection`, `scheduled-change`, `intervention`, `run-record`. |
| Code | Type and module names follow the same words. A `Link` type exists only inside the network domain. |
| Documentation | The glossary term; a new term is defined in the glossary before it is used. |

Retired words never appear in the interface: *Pattern 1*, *Pattern 3*, *testbed*, *workspace* as a container, *snapshot* (it is *checkpoint*; *export* is the actor-level operation), *gas* and *fuel* (it is *budget*), *simulation* as a name for the product, *agent* and *node* as synonyms of actor, *tick* for a price step (RFC 015 rule 5), *session* as a period of trading (RFC 017 rule 11).

Catalogue defaults for the run controls and the main nouns, English and Japanese. The owner corrects the Japanese; the catalogue is the source afterwards.

| English | Japanese |
|---|---|
| Run · Pause · Step · Speed · Reset · Go to… | 実行 · 一時停止 · ステップ · 速度 · リセット · 時刻へ移動… |
| Scenario · Run (noun) · Actor · Connection · Port · Message · Timer · Fault · Intervention · Scheduled change | シナリオ · 実行記録 · アクター · 接続 · ポート · メッセージ · タイマー · フォールト · 介入 · 予定変更 |
| Replay · Playback · Checkpoint · Trace · Digest | 再実行 · 再生 · チェックポイント · トレース · ダイジェスト |
| Learning lab · Package · Run record · Diagnostic log | 学習ラボ · パッケージ · 実行記録ファイル · 診断ログ |
| Plant · Device model · Sampled controller · Net · Signal · Sample · Waveform · Set point · Load | プラント · デバイスモデル · サンプル制御器 · ネット · 信号 · サンプル · 波形 · 目標値 · 負荷 |
| Agent · Venue · Instrument · Session · Flow · Model price | エージェント · 取引所 · 銘柄 · セッション · フロー · モデル価格 |
| Order book · Limit order · Market order · Fill · Bid · Ask · Spread · Last trade · Halt | 板 · 指値注文 · 成行注文 · 約定 · 買気配 · 売気配 · スプレッド · 直近約定 · 取引停止 |
| Price step · Lot · Position · Long · Short · Flat · Mark · Profit and loss · Gain · Loss · Even | 呼値単位 · ロット · ポジション · 買い持ち · 売り持ち · 持ち高なし · 評価価格 · 損益 · 利益 · 損失 · 損益なし |
| Bar · Candle · Open · High · Low · Close · Volume | 足 · ローソク足 · 始値 · 高値 · 安値 · 終値 · 出来高 |

## 9. What revision 2 removed, and where it went

| Revision 1 content | Now |
|---|---|
| Human roles (owner, designer, operator, observer, publisher, administrators), authorization model, resource scopes, permission set | Retired: florn is a single-user local tool (SEC-010). The personas of §2 describe needs, not permissions. |
| Workspace and member binding | Retired. "Domain workspace" survives as the name of a view. |
| Control, data, and telemetry planes of the browser | RFC 005 §3 and §7. |
| Security objectives, trust zones, threat model, security controls, operational security scenarios | RFC 006 (security baseline for the browser Host), scoped to what is built. |
| Entity model and data lifecycles | RFC 004 (scenario, manifest, package) and RFC 005 (run record, trace, checkpoint). |
| Domain external models | The domain RFCs, from the network domain on. |
| WIT examples | RFC 002 §4 and §7. |
| Sharing and collaboration, import trust rules | §3.9 here, reduced to files and the two trust states *validated* and *rejected*. |
| Open decisions on authentication, identity, server-backed workspaces, signing, retention, role delegation | Closed as out of scope before 1.0 (requirements §3.2); a managed deployment is a separate future design. |

## 10. Open decisions

Decided by the owner on 2026-10-14.

| # | Decision | Outcome |
|---|---|---|
| 1 | The accessibility target (§3.11) | **Accepted:** WCAG 2.2 level AA for page content plus the canvas rules. |
| 2 | Dropped telemetry records on the display path (§3.13) | **Accepted:** shown as a count in the status area. |
| 3 | The Japanese catalogue defaults (§8) | **Confirmed** as defaults, to be improved as appropriate; the catalogue is the source afterwards. |
| 4 | The native shell (§3.14) | **Accepted** for release 0.6, with the decision scheduled: evaluation and spike at the start of Phase 6, before implementation. |
| 5 | A text form of the control interface (§4) | **Designed now on a stated assumption**, implemented with the native shell in Phase 6, or earlier if a script needs it. |

### 10.1 Decisions of revision 3

Proposed 2026-10-31; the owner's decision is recorded here when taken.

| # | Decision | Recommendation |
|---|---|---|
| 6 | The plots panel shows the sensors' series by default and the controllers' off (RFC 014 rule 7) | Accept |
| 7 | The Japanese terms of the circuit domain in §8 | Accept as defaults, to be improved as the Japanese catalogue was |
| 8 | Graphical authoring of a plant is not in 0.4 and is recorded as a limitation of UI-002 for the circuit domain (§3.4; RFC 014 rule 16) | Accept |
| 9 | J7 is the acceptance journey of release 0.4, beside the exit criterion of the roadmap | Accept |

### 10.2 Decisions of revision 4

Proposed 2026-12-02; each was taken in RFC 015 to 017, accepted by the owner that day. The owner's decision on the revision is recorded here when taken.

| # | Decision | Recommendation |
|---|---|---|
| 10 | A candle is drawn in one neutral ink, hollow for a rise and filled for a fall; buy and sell get neutral hues with no red–green convention (§3.2; RFC 017 rules 6 and 7) | Accept |
| 11 | A position and a profit and loss always carry a sign and a word: `+12 lots (long)`, `-12.50 CR (loss)`, `0.00 CR (even)` (§3.6; RFC 017 rule 4) | Accept |
| 12 | Profit and loss before the first trade reads "no price yet", never zero (§3.6; RFC 017 rule 5) | Accept |
| 13 | The market is stated to be a model in four places: the lab's story, the guide's market chapter, the lab list's line, the venue's and the flow's inspectors (§7; RFC 017 rule 9) | Accept |
| 14 | A market run's timeline shows by default the changes, interventions, warnings, faults and rejections; the orders and the venue's reports are a filter away (RFC 017 rule 6) | Accept |
| 15 | A session's inspector shows its market data's delay as the latency plus one tick, since market data is published once per tick (§3.6; RFC 016 rules 4 and 14) | Accept |
| 16 | The keep dialog warns only for an intervention applied at once, which moves to the start of its tick when kept (§3.5; RFC 015 finding C-1) | Accept |
| 17 | The Japanese terms of the market domain in §8 | Accept as defaults, to be improved as the Japanese catalogue was |
| 18 | J8 is the acceptance journey of release 0.5, beside the exit criterion of the roadmap | Accept |
| 19 | Graphical authoring of a market is not in 0.5 and is recorded as a limitation of UI-002 for the market domain (§3.4; RFC 017 rule 15) | Accept |

## 11. Traceability

| Section | Requirements |
|---|---|
| 1 | ARCH-007, WEB-001, WEB-002, WEB-009, WEB-010, SEC-001 to SEC-003, SEC-010, MIG-006 |
| 2 | §2.1, §22.2, §22.3 |
| 3.1 | UI-003, UI-007, UI-008, UI-009, UI-011, UI-012, UI-014, DES-011, DES-012, WEB-007, NFR-004 |
| 3.2 | UI-001, UI-004, UI-005, OBS-004, OBS-009, NET-008, FIN-007, FIN-008, PHY-011 |
| 3.3 | UI-003, DES-004, RFC 001 §2.1, RFC 004 rule 14 |
| 3.4 | UI-002, BUS-001, BUS-008, DATA-010, SEC-005, RFC 004 §3, §4, §7 |
| 3.5 | DES-011, RFC 001 §7 |
| 3.6 | UI-004, UI-009, OBS-005, OBS-006, NET-007, PHY-011, FIN-007, DES-012 |
| 3.7 | OBS-004, NET-009 |
| 3.8 | UI-009, CTL-003, CTL-004, RFC 001 rule 65 |
| 3.9 | DATA-002, DATA-004, DATA-006, WEB-005, WEB-012, SEC-006, SEC-007, SEC-008, ACT-009 |
| 3.10 | DES-007, RFC 001 §11 |
| 3.11 | UI-008 |
| 3.12 | UI-011, DES-010, RFC 001 rule 63 |
| 3.13 | NFR-004, NFR-005, OBS-003, OBS-007 |
| 3.14 | UI-013, RFC 005 §8 |
| 4 | CTL-001 to CTL-004, AUTO-001, AUTO-002, RFC 005 §6 |
| 5 | ACT-005, ACT-011, UI-009, DATA-005, RFC 001 rules 24, 50, 65 |
| 6 | WEB-003, WEB-009, WEB-010, WEB-011, RFC 005 §7 |
| 7 | UI-014, NFR-014 |
| 8 | glossary, PKG-007 |
