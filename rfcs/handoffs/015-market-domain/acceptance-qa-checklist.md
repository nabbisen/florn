# Phase 5 — Acceptance and QA checklist

Entry point: [`README.md`](./README.md). The checks the architect runs in review, the checks the verifier writes first for the two units marked **V**, and the owner's journey. Each row of section B begins with **the contract rules the unit touches**: the developer quotes them from their own RFC in the review request, and the verifier reads them there before writing a check. A check is a command or a procedure with a stated outcome; a check that cannot fail is not a check.

## A. The journey (external design revision 4; RFC 017 rule 10)

| # | Journey | Procedure | Passes when |
|---|---|---|---|
| J8 | Open `market-lab`; run; watch the price form, the ladder move and the profit and loss change; see the two followers differ by latency; halt trading at a later time and see orders rejected with `halted`; keep the intervention and save; export the run record with its trace; replay it natively | In Chromium, Firefox and WebKit by `ci/browser/journeys.js`; then the owner by hand | The journey runs in three browsers; the timeline's default filter shows the rejections; the keep dialog shows no warning; the saved scenario reloads and rejects the same orders; the browser's record replayed natively prints `matched`; the owner confirms each control did what its label led them to expect (AC-016) |

## B. The checks per unit

| Unit | Contract rules to quote first | Checks |
|---|---|---|
| B-58 | Decision D5; RFC 009 (restore) | One time conversion remains (a search finds no second); the timeline shows the right record after its window moves; the restore target runs 60 seconds clean per domain and is in `ci/fuzz.sh` |
| B-59 | RFC 015 C-6, C-8; RFC 003 rule 19; RFC 008 rule 19; RFC 007 section 8 | `quantity_whole` gives 10050 for `100.50CR` at `0.01CR` and refuses `100.505CR` and `100.50USD` with the core's codes; a built-in activation at the Host's maxima commits; the fault switch ends the run with `run.builtin-faulted`, and no scenario can reach the switch |
| B-60 | RFC 015 C-5, C-7; RFC 008 rules 1, 5, 14 | A fault is heard by the domain in the same instant; a notice written from `deliver` and from `builtin` reaches the run record; `EndRequest::HostFault` ends the run with `host-fault`; a delivery to its own sender draws no `flight`; a `message` to every built-in of three domains is `control.invalid`; every shipped digest unchanged |
| B-61 | RFC 015 C-1; RFC 004 rule 20, section 3.8; RFC 001 rule 34; RFC 005 rule 26 | A kind-less change and its `kind` form give one digest; every kind of the network and the circuit kept, reloaded and applied at the start of its tick; a later-tick intervention kept leaves the actors' records unchanged; the dialog warns only for one applied at once, in both languages; a `message` change of more than the `payload` maximum is refused; the hex reader rejects odd length and non-hex digits |
| B-62 | RFC 015 C-2 (a) to (c); RFC 014 rules 1 to 5 | The circuit's plots and digests unchanged; 2²⁴ − 1 shown exact and 2²⁴ with "≈" in a readout and its table; a series a domain did not declare is not drawn |
| B-63 | RFC 015 C-2 (d), (e); RFC 005 (control version 1) | The old answer's format test unchanged; an old reader reads a new answer; amounts formatted without a float (a search of the formatter); negative and zero amounts keep sign and scale |
| B-64 | RFC 015 rules 1 to 6, 9, 10, 19; RFC 007 table 4.8 | Each code of rule 19 the unit owns produced by a scenario; every range end one beyond and one within, each with `attr-range`, `param-range` or `key-range` and both ends; a currency that is a core or domain unit is `market.currency`; `max-price` of 16,777,216 steps is `market.price-bounds`; no `f32` or `f64` in the crate outside C-2 (b) |
| B-65 | RFC 015 rules 11, 12; RFC 002 rules 19, 47 | The WIT and `messages.md` equal the RFC (the tests fail on a changed byte); each malformed form refused with `malformed`, its `request` and its readable `client-id`; a core-world module with a session port is `market.not-agent`; an agent with an `f64` field is `market.telemetry-float` and a non-market module beside it is admitted; `market.param-unit` from the start hook |
| B-66 | RFC 016 rules 4 to 8, 11 | The section 10 cases for these rules, each with its exact messages in order; the property test never fails a checked operation; an order crossing a worst case of 2⁶² is `cash-range`; a fill never breaks the position limit |
| B-67 | RFC 016 rules 1 to 3, 9, 12 to 14; RFC 015 rules 9, 16 to 18 | The remaining section 10 cases; at one instant a shock, a bar's timer, arrivals and reports in class order; at most one `market-data` per agent per instant; the throttle's sticky loss and one notice per instant with the right fields; a faulted agent's orders unfillable in its instant and cancelled at the next microstep; the instant bound refused one above and run one below |
| B-68 | RFC 016 rules 10, 16; RFC 015 rule 20 | The flow's draws identical whatever its orders did (two runs with different books); the only rejections addressed to a flow are the two rule 10 names; its unsent count and reason in the inspector; a checkpoint at a flow's mid-run restores to the same digest under the other Host; the restore target refuses mutated states |
| B-69 | RFC 015 rules 13 to 15; RFC 016 rules 3, 17 | `would_send` gives the venue's reason for each limit and `in-flight` for the throttle; no shipped agent but `crosser`, `flooder` and `bad-layout` is ever rejected or throttled in the draft lab, except by the story's halt and by `order-unknown` for a cancel that met its order already filled (RFC 015 rule 14); the budget measured on both Hosts, with the numbers |
| B-70 | The roadmap's exit criterion; RFC 015 section 10; RFC 016 section 10 (second round) | One digest per market scenario on every engine and both Hosts; a checkpoint at the half restores in the other Host to the same digest |
| B-70a | RFC 016 rules 8, 10 (V) | An agent's order meeting its own resting order is cancelled `self-trade` as before; a flow's order meeting its own trades at the resting price and is reported to the flow twice, its cash and position unchanged; every scenario with a flow gives its recorded digest on both Hosts; `market-quiet` forms a price and bars, and `market-latency`'s followers trade and earn differently; no `self-trade` is ever addressed to a flow |
| B-71 | RFC 017 rules 1 to 7 | Each drawn bar equals its `bar` report and covers its span; merged bars keep first open and last close; the bar in progress equals the inspection, also at the end; money and position texts of RFC 017 section 7; a faulted row says "faulted" and its time; the timeline's default filter |
| B-72 | RFC 017 rules 6, 7, 11, 14; RFC 016 rule 14 | Keyboard reach and cursor; colour removed, rise and fall told by shape and words; the session inspector shows the market data's delay; the label sets equal; the draw budget with 50 agents |
| B-73 | RFC 017 rules 8 to 10, 12 | J8; the model's statement in the four places, in both languages; the guide's chapters exist in both languages and their examples run |
| B-74 | RFC 006 (threat model); RFC 015 Compatibility | The three threat-model rows; every fuzz target run clean; the compatibility page names C-1, C-6 and C-7 with who is affected and what to do; every amendment RFC 015 and 017 list is in its RFC |
| B-75 | The release checklist of the roadmap | Every digest recorded; the notes carry the exit criterion's evidence; the docs match the RFCs |

## C. The release review of 0.5.0

| Check | Passes when |
|---|---|
| Exit criterion | Several agent guests trade against the matching engine; the trace is identical under both Hosts (PR-70's table) |
| Security | The audit is recorded; the new data flows (scenario message bytes, guest bytes to Host matching code, built-ins at the Host's maxima) are in the threat model |
| Users not misled | The model is stated in four places; the compatibility page is linked from the notes |
| Docs | Requirements, glossary and external design revision 4 match the RFCs as shipped |
