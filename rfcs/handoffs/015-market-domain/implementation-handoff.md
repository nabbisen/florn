# Phase 5 implementation handoff

Entry point: [`README.md`](./README.md). This document says what each area must do for release 0.5.0 and when it is done. Rule numbers name their RFC. The RFCs are the authority: where this text and an RFC differ, the RFC wins and the difference is reported to the architect.

## 1. Summary

Release 0.4.1 left the core with two domains and every scheduled change applied or refused. Phase 5 adds a discrete third domain built to find what the core cannot carry under many events. The rule of the phase: **the core changes only where RFC 015 section 9 says so**, in the units of milestone M1, each with a test, before any market code exists. The market domain is a new crate that implements the `Domain` trait and nothing else of the Host; if a unit of M2 or later needs a change to the kernel, the ABI, an engine adapter or the control interface that M1 did not make, that is a new finding (stop, write to the architect).

Three properties hold from the first line of market code and are what the reviews look for:

- **Integers only.** No `f32` or `f64` in `florn-domain-market` outside the display conversion of C-2 (b) (RFC 015 section 10, Discreteness), checked by the kit over the crate's source.
- **Bounded at validation.** Every limit has a maximum (RFC 015 rule 3); the book, an activation and an instant are bounded by RFC 016 rule 13 before the run starts. No agent can end the run by sending.
- **Checked arithmetic.** Products in 128 bits, converted back with a check; a failed check is `market.arithmetic` and a Host fault, never a wrapped value (RFC 016 rule 11).

## 2. Toolchain and dependencies

**No dependency is added in Phase 5.** The market needs none: integers, the core's decimal arithmetic (C-8), the domain's seeded streams. Any dependency is a change request to the architect first. Two new crates are created, `florn-domain-market` and `florn-guest-market`; `ci/check-deps.py` and the order of `ci/publish.sh` learn them in the unit that creates each.

## 3. The areas

### 3.1 The carry-overs (PR-58)

Phase 4's three items (decision D5): one time conversion, shared by the view model and the core, so that two copies cannot drift (the view model's copy in `florn-ui-model/src/goto.rs` goes, its comparison test stays against the one function); the timeline's rows, keyed today by `(index, selected)` (`florn-ui-web/src/shell/panels/timeline.rs`), checked for the fault PR-56b fixed in the actors list (a keyed row that shows another record's content after the window moves), fixed if they have it; and a fuzz target for `Domain::restore` that runs every shipped domain's restore over mutated states (RFC 015 rule 20 adds the market's in PR-68).

Done when: one function converts a time in the view model and the core; a journey step moves the timeline's window and reads the right record; the restore target runs 60 seconds clean per domain.

### 3.2 The core's findings (PR-59 to PR-63)

RFC 015 section 9, in this order: C-8 and C-6 (PR-59), C-5 and C-7 (PR-60), C-1 (PR-61), C-2 (PR-62, PR-63). Read each row's "Change" column in the RFC; this section adds only what the units need to know.

- **C-6** changes what a network or circuit user sees: a built-in that faults now ends the run (`host-fault`, `run.builtin-faulted`). The fault-injection switch of the kit that produces `run.builtin-faulted` is a test-only feature, never reachable from a scenario (RFC 007 section 8's exception, recorded in its table).
- **C-7** is also visible: a `message` intervention to any built-in is refused with `control.invalid`, in all three domains, at request and, from PR-61, at load.
- **C-5 (d)**: a delivery back to its own sender draws no `flight` record. Check that no shipped network or circuit scenario changes its digest; if one does, stop and report.
- **C-1** is the save path. A change may carry `kind`; the form without it is the 0.4 form, read as the `link` or `source` intervention of its target's domain, and **loads to the same run and digest** as the same change written with `kind`. The keep dialog warns only for an intervention applied at once. A `message` change writes its port by name and its payload as hexadecimal text, at most the `payload` quota's Host maximum; the hexadecimal reader joins the manifest fuzz target's dictionary. `KEPT_KINDS` goes.
- **C-2** has two halves. (a) to (c): a domain declares its series; integer fields may be series; their `sample` record carries a 32-bit float, the integer itself below 2²⁴; text drawn from a sample is exact or marked "≈". The circuit's declarations replace RFC 014 rule 1's fixed sources and its series are unchanged by test. (d) and (e): exact amounts (a signed 64-bit integer, a decimal scale, a unit) and tables in an inspection, formatted by the front end with decimal arithmetic, never through a float, as a trailing optional section of the control answer (an older front end ignores it; the format tests record both forms).

Done when: each row of RFC 015 section 10 that names the finding passes; every shipped scenario keeps its digest; the compatibility notes for C-1, C-6 and C-7 are written in the unit, in `CHANGELOG.md`'s unreleased section.

### 3.3 `florn-domain-market`: the domain, the contract, the venue, the flow (PR-64 to PR-68)

A new crate. Read RFC 015 in full, then RFC 016, before PR-64.

- **PR-64, the domain.** Types, attributes and their ranges, the `[market]` table and the instrument, money (`quantity_whole`, the currency rules of RFC 015 rule 5), classes 9 to 11, the tie warning, and every validation code of RFC 015 rule 19 that the unit can produce, each with its RFC 007 row in the same commit and its sentences in both languages. **One code per kind of mistake** (RFC 015 rule 3): a range is never reported as a type.
- **PR-65, the contract.** `contracts/florn-market/wit/market.wit` and `messages.md`, each equal to RFC 015 rules 11 and 12 by a test; the agent's world admitted from the manifest; the module checks (`market.not-agent`, `market.kind-unknown`, `market.telemetry-float`, `market.param-unit` in the start hook); the codec in `florn-guest-market` and the Host's decoder with its own fuzz target. Every layout round-trips; every malformed form of rule 12 is refused.
- **PR-66 and PR-67, the venue.** RFC 016 rules 1 to 14. Write the hand-worked cases of RFC 016 section 10 as tests **in the first commit of PR-66, before the matching code**, with their expected messages. PR-66 is the book: arrivals in the order of rule 4 (the `client-id` checked first), matching, self-trades, the position limit, the cash range, the two enumerations. PR-67 is everything around it: latency and `flight` records, the throttle (a loss is sticky for its instant; one notice per session per instant, built at its instant), market data published once per tick, the trading state and its notices, faults marked at once (C-5 (a)), the interventions `trading` and `model-price`, bars, the inspection's tables, and the instant's bound of rule 13 refused at validation with `market.instant-bound`. The verifier checks rules 3 to 13 after PR-67.
- **PR-68, the flow and the checkpoint.** RFC 016 rule 10 exactly: five draws always, in order, from the domain's stream labelled `flow`; the flow never sends what the venue would refuse; its inspector counts what it did not send and the last reason. Then the whole state of rule 16 in `export` and `restore`, a version byte first (`restore` accepts exactly what `export` can produce, and a refusal changes nothing), and the market's case in the restore fuzz target.

Done when: the rows of RFC 015 section 10 and RFC 016 section 10 that the unit covers pass; the verifier's report on PR-67 is answered.

### 3.4 The guest library, the ladder and the identity (PR-69, PR-70)

`florn-guest-market` gains the session's book-keeping from the reports, the `client-id` allocation and `would_send` (RFC 015 rule 13); the six guests of rule 14 and the faulting agent; the scenarios of rule 15 and a headless draft of `market-lab` at its rates. **The run record's budget** (RFC 016 rule 17: 200,000 trace records, 32 MiB) is measured on that draft on both Hosts before any view is built; if it fails, the lab's rates are lowered before the budget is, and the architect is told. PR-70 is the exit criterion: one digest per market scenario under both Hosts and every engine, a checkpoint at the half restored in the other Host, the cross-engine table printed.

Done when: the shipped agents keep within every limit in `market-lab` (a test); `flood` reaches its end; the identity table is printed and the verifier's report on PR-70 is answered.

### 3.5 The application (PR-71 to PR-73)

RFC 017. The view model and the scene are tested natively; the journeys prove the rest. Candles in one ink: hollow for a rise, filled for a fall, a single stroke when equal or below 3 pixels (rule 6). Money with its currency, a position and a profit and loss with a sign and a word, "no price yet" before the first trade, "faulted" with its time on a faulted row (rules 4 to 6). The timeline's default filter for a market run (rule 6). The model stated in four places from catalogue keys (rule 9). The guide's market chapter and "Writing an agent" are written **with the lab, not after it**, in both languages (rule 12). The evidence of a unit that has pictures goes in its review-request folder.

Done when: J8 passes in Chromium, Firefox and WebKit by `ci/browser/journeys.js`; the key sets of the two label files are equal; the draw budget holds with 50 agents (rule 14 item 7).

### 3.6 The release (PR-74, PR-75)

The security audit of the new data flows, with RFC 006's three new threat-model rows (RFC 015, consequences for RFC 006); every fuzz target run, the new ones included; the amendments of the done RFCs that RFC 015 and 017 list, each in its own RFC's words; the compatibility page for the three changes network and circuit users notice (RFC 015, Compatibility); the docs checked against the RFCs; then the release candidate and its notes with the evidence of the exit criterion. The owner approves the tag; publishing the crates is the owner's call each time.

## 4. Rules that hold in every unit

- **Contract rules first.** The review request begins with the contract rules the unit touches, each quoted from its own RFC.
- **Digests.** Every shipped scenario keeps its digest unless the unit says why and the review request shows the old and new value. A format or an encoding change needs a new version number and a new recorded value in the kit's format tests. The market's scenarios are recorded in the unit that ships them.
- **Codes.** A code and its RFC 007 row land in the same commit (`the_catalogue_is_the_rfc`); its `what`, `why` and `next` sentences in both languages in the same unit; every code has a test that produces it, except the two RFC 007 section 8 exceptions produced by fault injection (`market.arithmetic`, `run.builtin-faulted`).
- **Dependencies.** None is added (section 2). One exception, as in Phase 4: when `cargo deny` reports an advisory or a yank against a crate already in the lock, the team may update that crate **in the lock only**, to the patched release of the same semver line, if no crate is added or removed and no licence changes, in its own commit with a CHANGELOG line saying whether florn was affected.
- **CPU budget and heat.** The machine is shared, and long full load heats it; `nice` alone only yields to others and does not lower the heat. So:
  1. **A hard ceiling.** Every build, test, browser run and script runs inside `systemd-run --user --scope -p CPUQuota=400% -p AllowedCPUs=0-7 --`, under `nice -n 15`, with `CARGO_BUILD_JOBS=4` and `RUST_TEST_THREADS=4`: at most four cores' worth of work, whatever else is idle.
  2. **Heat first.** Before a heavy job (the full routine, the browser kit, a mutation run, a fuzz run) read `sensors` (Tctl). Above 80 °C, wait until it is below 70 °C. Between heavy jobs, pause rather than chain them.
  3. **Less work, not only slower work.**
     - The full routine (the whole workspace, the browser kit and the journeys) runs once per unit, before the push. While working, run only the touched crates' tests (`-p <crate>`).
     - Mutation checks plant at most about 20 defects per unit, in the new logic, and run only the planted crate's own tests, never the workspace per mutant.
     - The browser kit and the journeys run `--quick`, one browser after the other. WebKit and the other architectures are CI's, off this machine.
     - A fuzz run is 60 seconds per new or changed target locally; longer runs are CI's.
  4. **Nothing needless.** No `cargo clean` of a large crate without need (a rebuild costs an hour of CPU). A session stops every process it started (a server, a watcher, a test) before it reports.
- **Scratch copies.** A copy of the workspace for planted defects or an older commit builds with its own `CARGO_TARGET_DIR`, outside the repository, never the repository's `target/`.
- **File size.** A new file is at most 1,000 lines, tests included; a file a unit would take past that is split in the same change by the area it holds. The venue (book, matching, publication, throttle, bars, flow) is several files from the start.
- **Tests.** New unit tests go in `src/<mod>/tests.rs`; tests validate the design specification and not the written code. The hand-worked cases of RFC 016 section 10 are written before the code they test.
- **Findings and questions.** A defect in the design, a finding against the core that RFC 015 section 9 lacks, or a question is a file to the architect. A unit never changes an RFC, a contract, a file format, the roadmap or a dependency on its own. It may record what it has done where RFC 015 says so: the **Done** note in a row of section 9, and the amendments to older RFCs that RFC 015's and RFC 017's tables of consequences list, in those tables' words; the architect checks them in review.
- **Reviews.** The architect reviews each unit from its review request after the push (serial, on `main` alone, OD-13).
- **Public files cite no private path and no private finding.**
