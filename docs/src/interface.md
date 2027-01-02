# The browser interface

The application of release 0.5: one window, one scenario, one run at a time, in English or Japanese. The Host runs in a worker; the shell on the main thread shows what the view model holds and draws the scene on a canvas. A scenario of the network shows its topology; a scenario of the circuit domain shows its schematic and the plots of its signals; a scenario of the market shows the price as candles with the volume, the order book's ladder, each agent's position and profit and loss, and the sessions' topology as a second view ([The market](./market.md)). A scenario runs at the seed it declares.

## Running it

If you only want to use florn, read [Getting started](./getting-started.md): it needs a download and a browser, and nothing else. The application is inside the runner of the release page: `florn app` serves it on your own computer (127.0.0.1) and nowhere else (the bundle `florn-app-<version>.tar.gz` holds the same files, with a small `serve.py` for a computer that has no runner of the release). After one visit the application starts offline and says "Available offline".

If you work on florn, build it from a checkout:

```sh
cargo install --locked wasm-bindgen-cli --version 0.2.126   # once; the version the crate pins
ci/build-shell.sh
cd ci/browser && npm ci && node serve.js
```

and open `http://127.0.0.1:8765/`. The test server sets the same headers as `florn app` and `serve.py`. The headers make the page "cross-origin isolated", which lets the display share memory with the Host; a server that cannot set them still serves the application, which then says in its status line that telemetry uses messages, with the same content.

Each release ships the built application as `florn-app-<version>.tar.gz`. To put it on a web server, serve its contents with the headers of `florn app` and `serve.py` at a path that does not change between versions (for example `…/0.5.0/`); the application never updates itself in place, and the person chooses the version they open. The SHA-256 of every file of the bundle is in the release notes.

## What is on the screen

| Area | What it holds |
|---|---|
| Header | The scenario's name; Run, Pause, Step with its unit, Speed, Reset, Go to (a tick, or a time with its unit: `1s`, `250ms`), Actors (all resident, or swapping beyond the capacity); the language; the status line: the run's state, the instant, the interventions, the transport notice, dropped records, the limiting factor (memory and swapping among them), the swapping counts, the measured draw time, the offline state, the version and origin |
| Learning labs and files | The bundled scenarios, the OSPF lab first and the motor lab (a PID loop holds a speed) among them, each with a story of what to watch and the interventions to try; open and save a scenario, import a module, export a run record after a preview, replay a run record, load a checkpoint; what you opened, saved or imported, kept in this browser as a cache and listed with its size, each to reopen or export |
| Actors | Every actor by name, one Tab stop, arrow keys inside, Enter selects: the canvas's twin |
| Scenario | Authoring: place actors from the palette, connect ports, set attributes and parameters, schedule changes, apply; every problem at its field, the Host's refusals included. A scenario with built-in actors (the `net-blackhole` example, a circuit's plant) is taken whole into the editor, each built-in with its configuration, and written back to the scenario it was made from; only a Host that does not report a built-in's name leaves the panel naming the actors it could not take, and then the editor neither applies nor saves such a draft; the scenario that is loaded still runs as it was |
| Schematic | The circuit's scene: each actor a box with its pins on the top edge and its signal ports on the bottom, each net a bus with the ground marked, each signal an arrow from its producer to its consumers; a click selects, the wheel zooms, the arrow keys pan |
| Plots | The circuit's waveforms, one lane for each unit with its own axis and a shared time axis; the legend above each lane; "Fit" shows the whole run and "Follow the run" its newest part; a run that ends while the plots follow it shows the whole run; a table beside the canvas holds the same numbers, and the arrow keys move a cursor along them |
| Topology | The actors and connections; messages in flight; a link down is dashed and a faulted actor is a cross; drag, wheel and keys pan and zoom; a click selects |
| Inspector | The selected actor, connection, message or world (for a circuit: a pin's voltages and current, a net, a signal's held value, and for the world the solver's step, iterations and rejections; a source's value can be set while the plant runs, as an intervention); an actor's configuration as fields; the latest telemetry decoded by the module's layouts; the link and actor interventions, each saying when it applies; for the world, the kept checkpoints with their instants and memory, "Take a checkpoint now", "Export", "Branch from here", and the parent of a branch |
| Timeline | The run's record from the trace and the Host's events, filtered by actor and kind; a row of a message's arrival, or with a send, opens the message inspector, which shows that message and lists what the row sent; "Step to here", backward too |
| Interventions | What was asked and when it applied; those undone by going back, to re-apply at their instants or discard; the ended run's, to keep as scheduled changes: every kind of intervention (a link, a source, a node taken down, a message, a frozen signal) becomes a change that carries its `kind`, at its instant, and acts at the start of its tick; one asked for a later tick keeps its place, and one applied at once moves before that tick's other events, which the list says for that kind only; one this view does not know the content of, or whose target is not in the draft, stays with its reason, because a change that would do nothing is refused, never saved |
| States | Every notification as a sentence in the chosen language, with its code |

Replay and playback are two words for two things: the application replays (executes again from the inputs, applying the recorded interventions at their instants); it does not play back a trace in this release.

## Scheduled changes

A scheduled change is an intervention written into the scenario: when, to what, which kind, and its content.

```toml
[[changes]]
at = "30s"
target = "r3"          # an actor, a connection, or "world:<domain>"
kind = "node"          # an intervention's kind: link, node, source, signal, message

[changes.payload]      # the intervention's content
up = false
```

A `message` names the actor's port and writes its bytes as hexadecimal text: `port = "setpoint"`, `payload = "0000000000004440"`. A `source` names its actor (`actor = "setpoint"`). A change that cannot be applied is refused when the scenario is opened, naming the field, in the same way whether it writes its `kind` or not; a change or a request with no content is refused, since it would do nothing. The timeline lists the scenario's changes before a run, each with its kind. A change is applied at the start of its tick, before that tick's other events. "Keep as scheduled changes" writes this form for every intervention of the ended run, with names rather than identities. A request the Host refuses leaves the list, with the refusal shown, and is never kept; one that a move back undid is listed as undone. One you asked for a later tick was placed at the start of that tick already, so keeping it changes nothing for the actors; one applied at once landed after the arrivals of its instant, and kept it acts before them. The trace records a change as a change, not as an intervention, so the run's digest differs from the run you intervened in. A change without `kind`, as written before 0.5, is still read: the `link` of a connection or the `source` of the circuit's world.

## Going back, branching and checkpoints

"Go to…" with an instant before now, and "Step to here" on an earlier row, move the run back: the Host restores its nearest kept checkpoint and executes forward to the instant. Interventions applied at or before that tick stay applied: the run reaches them again on the way. When interventions were applied after that instant, or asked and not yet applied, the application says so first and lists each; once you go back they are undone, listed under Interventions with their instants, and each can be re-applied (a new request at its instant, with the same content) or discarded. Going back from the end of a run works the same way.

The world inspector shows the checkpoints the Host keeps, with their instants and the memory they use. "Take a checkpoint now" adds one at the next instant boundary; "Export" writes one as a `.florn-checkpoint` file after a preview; "Load a checkpoint…" under Files starts a run from such a file, which must be of the same scenario and modules, or it is refused with the field named. "Branch from here" ends the current run and starts a new one from this instant with the same inputs so far; the branch's inspector names the parent and the instant, the timeline marks it, and the parent's record is kept under Files to export or replay. A branch begins at its instant: going back stops there.

"Export run record" writes the run's whole trace or none. Where it cannot be read whole the preview says so before anything is written: inside an instant (complete it with one "one instant" step and export again; a run that has ended there cannot complete it, so write the file as it is, or use "Go to…" with an earlier time first), after "Branch from here", and in a run started from a checkpoint file, where the records from the start are not this run's. A parent's record kept at a branch without its trace is said under Files.

## Actors beyond the capacity

The status line's capacity is what this browser can hold. A scenario of more actors than that is refused when Actors is "all resident", with the need and the capacity. Choose "swapping beyond the capacity" to run it anyway: the Host keeps a resident set and brings each actor into a fresh instance before its activation; the status line says "swapping" with the resident and actor counts, "limited by: swapping" when the swaps hold the run back, and the digest is the same as a resident run's on any Host.

## Files kept in this browser

What you open, save, import or export is kept in this browser as a cache, listed under Files with its kind, name and size, and the total; each entry reopens with one click or exports as a file. The file is the durable form: a browser may let the cache go, and the application then says which entry it lost, as a fact. Nothing is kept that you did not open, save, import or export; the bundled labs are not stored.

## Installing the application

The application is installable where the browser offers it: a web application manifest and its icons come from the application's own origin, the service worker is the one that already serves it offline, and nothing else is added. Installation changes no behaviour: the same files, the same version at the same path, the same offline start. No address ever carries content: the URL names at most a bundled lab and the version's path; scenarios, run records and checkpoints travel only as files you export after their preview.

## Language

The language is switched in the header, without a reload and without losing what is being typed. Japanese text enters the form fields through the input method and is drawn on the canvas as typed. Every sentence shown comes whole from the catalogue; nothing is assembled from fragments. The codes are the same in every language.

## What the conformance kit checks

`ci/browser/journeys.js` drives the journeys J1 to J5 and J7 (the motor lab: the speed settles, the load step and its recovery, a set-point change by an intervention, the record exported with its payload bytes and replayed in the application and under the native Host) and the procedures P1 to P4 of the acceptance criteria in Chromium, Firefox and WebKit (J5: a module imported from a file with both hashes shown, placed, run and replayed, the kept file exporting byte for byte; P1: going back with the discard notice and the undone list, re-applied; P2: a branch with its parent named and both records replaying natively; P3: a checkpoint exported, the application opened again, the checkpoint loaded and run to the lab's digest, another scenario's refused; P4: a scenario beyond the capacity refused resident and run swapping to the runner's digest), and the checks of release 0.2: the lab runs and its routes converge in the views; a link taken down is listed with its instant and the run reconverges; a frame decodes in the inspector; the exported run record replays to a match; the saved scenario reloads and replays the saved run to the same digest; the triangle authored from an empty scenario runs to the digest the runner recorded. It also switches the language mid-run and checks the typed text stays, reaches every landmark by keyboard within a bound, starts the application offline, measures the draw time, and asserts the network log holds one origin.

The [learning lab](./lab.md) chapter walks through the OSPF lab in order.

See also, for what the rules are: RFC 005 (the application and its control interface, section 8), the external design (section 3) and, for the circuit's screens, RFC 014.
