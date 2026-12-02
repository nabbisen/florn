# RFC 017 — The market workspace: the price chart, the book, profit and loss, exact numbers, the model stated, the market lab and journey J8

**Status.** Proposed 2026-12-02 by the architect, for release 0.5.0 (Phase 5), with RFC 015 (the domain) and RFC 016 (the venue). Before acceptance it is read by a design reviewer other than its author (decision D6). **Amended 2026-12-02 after that review** (findings R-14, R-16, R-20, R-23, R-28 to R-30): the bar in progress at the end, the kept halt acting at the start of its tick, the inspection's tables, the full depth on request, the first screen's table without cash, how a bar is placed and merged, the lab's tick. This RFC owns what a person sees of a market run in the application and the runner, and the external design's revision 4 that goes with it.

**Tracks.** Requirements FIN-007, FIN-008, OBS-003, UI-001, UI-004, UI-005, UI-008, UI-009, NFR-004, AC-008 (its form, for the new journey). Requirement IDs refer to `docs/src/requirements.md`.

**Touches.** The view model and the scene (RFC 005 section 8): a market workspace with a price chart, a book ladder and a profit and loss table; the series of RFC 015 finding C-2; the inspectors of RFC 016 rule 14; money and quantities as text; the catalogues in English and Japanese; the learning lab `market-lab`, its story and journey J8; the guide's chapters; the external design's revision 4.

## 1. What a person sees of a market

A network run is messages moving on a topology; a circuit run is values changing in time. A market run is **a price forming from orders**, and a learner wants three things at once: the price over time, the book that makes it, and what each agent has gained or lost. Those three are the first screen. Everything else is one step away: trade history, the full depth (every level, from the venue's inspection, RFC 016 rule 14), the sessions and their messages. The frame is the one every domain shares (UI-001): run controls, timeline, inspectors, files.

## 2. The data path

**Rule 1.** The **price chart** draws the venue's `bar` reports (RFC 016 rule 12) as one series per field: open, high, low, close and volume. They are integer series declared by the market (RFC 015 finding C-2 (a)), written to the display stream as `sample` records (RFC 014 rule 3) and rebuilt from `trace-window` beyond the kept records, as RFC 014 rule 2 does for the circuit. A bar is reported at the end of its span, `(k + 1)·S`, and drawn over the span it covers, from `k·S` to `(k + 1)·S`. The bar in progress comes from the venue's inspection and is drawn as open, so that the chart is never behind the run by a whole span; **at the end of a run the last span stays in progress** (RFC 016 rule 12) and is shown so, labelled "in progress" in the chart and its table. When there are more bars than pixel columns, bars are merged as bars (the first open, the highest high, the lowest low, the last close, the volumes summed), never by the minimum and maximum of each field on its own (RFC 014 rule 4's reduction, which has no meaning for an open or a close).

**Rule 2.** The **book ladder** and the **profit and loss table** are the tables of the venue's inspection (RFC 016 rule 14; RFC 015 finding C-2 (e)), read once per drawn frame while the run advances, and once when it pauses or the person moves in time. An inspection changes nothing (RFC 001 rule 39), and it is the state after the last handled event, so the ladder and the table always agree with each other and with the inspector. **Trade history** is the `trade` reports of a window, from `trace-window`, on request.

**Rule 3.** **Numbers are exact or marked** (RFC 015 finding C-2 (b) and (c)). A price is drawn and shown exactly, because the market bounds every price below 2²⁴ price steps (RFC 015 rule 6), where a 32-bit float is the integer. A volume of 2²⁴ lots or more is shown with "≈" before it in the chart's readout and its table. The ladder, the table and the inspectors show exact amounts formatted by decimal arithmetic. **A plot never disagrees with a table**: where both show a number, they show the same digits. A span without a trade is a gap in the chart and a row "no trade" in its table, never a repeated price.

**Rule 4.** Money and quantities as text (RFC 007 rule 19). A price or an amount is shown as its count of price steps times the price step, in the instrument's currency, with the currency symbol untranslated: `100.50 CR`, never `10050`. A quantity is a whole number of lots with the word for lots (`12 lots`, `12 ロット`). A position or a profit and loss always carries **its sign and a word**: `+12 lots (long)`, `−3 lots (short)`, `0 lots (flat)`, `+40.00 CR (gain)`, `−12.50 CR (loss)`, `0.00 CR (even)`, in both languages (損益なし for even).

**Rule 5.** **Profit and loss before the first trade is "no price yet"** (RFC 016 rule 11), never zero: an agent that has traded nothing has no mark to value a position by, and a zero would say it broke even.

## 3. The workspace

**Rule 6.** The scene for a scenario that declares the market domain. The **price chart** (canvas, the scene layer): time across in the run's time unit, price up in the currency; one mark per bar with its open, high, low and close (a vertical line from low to high, a tick to the left at the open and to the right at the close, so that the direction reads from the shape); volume as columns below on its own axis; the timeline's current instant as a cursor; the last trade's price as a labelled line. The **book ladder** (a table): the best five price levels of each side with their quantity and number of orders, sells above and buys below, the spread between them stated in price steps and currency, and the trading state when halted in words. The **profit and loss table**: one row per agent with its position and its profit and loss (cash, which a beginner would read as a loss after an ordinary buy, is in the inspector, not on the first screen); the flows below them in a group headed "the model's flow", their rows marked as the model's (RFC 015 section 1). The topology of sessions (venue in the middle, each agent and flow joined to it with its latency written on the line) is the scene's second view, one key away, where messages are seen travelling (RFC 016 rule 2).

**Rule 7.** The accessible twin and the GUI rules (UI-008; the owner's GUI rules). The chart is one Tab stop; the arrow keys move the cursor by one bar (Home and End to the ends, Page keys by the window); a table beside it lists the bar at the cursor (span, time, open, high, low, close, volume, trades) and is the twin a screen reader reads. The ladder and the profit and loss table are tables in the document, reached and read by keyboard. **Colour is never the only cue**: buy and sell, gain and loss, rise and fall are each said by a word, a sign or a shape (rules 4 and 6). The palette gives buy and sell neutral hues of equal weight and no red-green convention, because the convention differs between markets (in Japan, red often means a rise). Contrast meets WCAG 2.2 AA (external design section 3.11).

## 4. The lab and the journey

**Rule 8.** The learning lab of 0.5, `market-lab`, in the application's lab list with its story in both languages, as `motor-lab` is: one venue and one flow on an instrument in the neutral currency `CR` (credits, クレジット), with `market-maker` and two `trend-follower`s at 1 ms and 20 ms latency (RFC 015 rule 14), for three minutes at a tick of `1us`, `tie = "by-seed"`. At one minute a shock moves the reference up; at two minutes trading halts for ten seconds. The story walks the learner through the flow forming a market, the market maker's quotes on the ladder, the two followers earning differently from the same rule because of latency (FIN-005), the shock and how each agent's profit and loss answers it, and the halt; and it asks them to apply a halt themselves by the `market` intervention and to **keep it as a scheduled change** (RFC 015 finding C-1), saying what keeping means: a halt applied at once acted after the orders of its instant, and kept it acts at the start of its tick, before them. Its rates meet the run record's budget (RFC 016 rule 18).

**Rule 9.** **The model is stated** (RFC 015 section 1; external design section 7). The first paragraph of the lab's story, the guide's market chapter, the lab list's line for `market-lab`, and the flow's and the venue's inspectors each say, in both languages, that the venue and its flow are a seeded model and not a real market, that prices are in an invented currency, and that nothing here predicts any real price. The words are catalogue keys, so that they cannot drift apart.

**Rule 10.** Journey **J8** (the external design's table): open `market-lab`; run; watch the price form in the chart, the ladder move and the profit and loss table change; see the latency difference between the two followers; apply a halt by intervention and see orders rejected with `halted` in the timeline; keep the intervention as a scheduled change and save the scenario, and, since it was applied at once, see the keep dialog say that it will act at the start of its tick; **export the run record with its trace**; replay it under the native Host and read `matched`. Acceptance: the journey runs in Chromium, Firefox and WebKit by `ci/browser/journeys.js`, and the runner's replay of the browser's record prints `matched` (a discrete domain is compared exactly, RFC 015 section 1).

## 5. The catalogues, the guide and the external design

**Rule 11.** Every label of the chart, the ladder, the table, the inspectors and the lab's story is a catalogue key in English and Japanese (RFC 007 rules 14 to 17), and a missing key in either language fails the label test. The glossary gains, one translation each: agent (エージェント; a market actor that trades, RFC 015), venue (取引所), session (セッション), order book (板), limit order (指値注文), market order (成行注文), fill (約定), position (ポジション), profit and loss (損益), price step (呼値単位), lot (ロット), spread (スプレッド), halt (取引停止), flow (フロー; the model's orders). The codes of RFC 007 table 4.8 and the two enumerations get their `what`, `why` and `next` sentences in both languages.

**Rule 12.** The guide gains a market chapter in both languages (the lab, what the screens show, what the model is not) and the module authors' chapter gains "Writing an agent" (`florn-guest-market`, the message contract, money in price steps, integer telemetry only). Both are written with the lab, not after it: the lesson of Phase 4's PR-56a and PR-56b.

**Rule 13.** The external design's revision 4 (`docs/src/external-design.md`), proposed to the owner with this RFC's acceptance: section 3.2's layout row names the market's scene (rule 6); section 3.6 gains the venue, session and flow inspectors (RFC 016 rule 14); the journey table gains J8; section 7 gains the market's statement (rule 9); section 8, the vocabulary of rule 11; section 11's traceability rows for FIN-007 and FIN-008.

## 6. What the user-interface work contains

**Rule 14.** The pieces of the plan, so that none is found missing late (the lesson of RFC 014 rule 15):

1. *Series declared by a domain* (RFC 015 finding C-2 (a)): the view model takes the market's declarations and stops assuming `probe` and `control`; the circuit's series are unchanged, by test.
2. *Integer series and the "≈" mark* (C-2 (b), (c)).
3. *Exact amounts and tables in inspections* (C-2 (d), (e)), and the amounts' formatting by decimal arithmetic for both languages.
4. *Tables in the workspace*: the ladder and the profit and loss table as document tables beside the canvas, updated per frame without moving the reader's focus.
5. *The bar mark* in the scene layer: a vertical line with two side ticks, and columns for volume, beside RFC 014's primitives.
6. *The sessions' topology* drawn by the existing topology scene with a star layout around the venue.
7. *The draw budget* (RFC 005 rule 40, p95 at most 8 ms) asserted with the chart, the ladder and the table updating at the lab's rates, and with a scenario of 50 agents.

**Rule 15.** Not in 0.5: authoring a market graphically beyond editing parameters, sessions and changes; a depth chart; several instruments' views; charts of agents' own telemetry (an agent's reports are shown in the timeline and its inspector).

## 7. Verification

| Property | Test |
|---|---|
| Bars | In the browser run of `market-lab`, each drawn bar equals the `bar` report of the trace exactly and covers its span; the bar in progress equals the venue's inspection, also at the end of the run; bars merged into one column keep the first open and the last close |
| Two paths | After going back past the kept records, the bars rebuilt from `trace-window` equal the live ones exactly |
| Agreement | At every pause of the journey, the ladder, the profit and loss table and the venue's inspector show the same digits; no plot readout differs from its table |
| Money as text | `10050` steps at `0.01CR` is shown `100.50 CR` in both languages; a position and a profit and loss carry a sign and a word, zero included; before the first trade every agent's profit and loss reads "no price yet" |
| Volume mark | A bar of 2²⁴ lots or more is shown with "≈" in the readout and the twin table |
| Colour | With colour removed (a grey-scale rendering in the journey), buy and sell, gain and loss and rise and fall are still distinguishable by text and shape |
| Keyboard | The chart, ladder and table are reached within the journeys' keyboard bound; the cursor moves by bar; the twin table reads the bar |
| The model stated | The four places of rule 9 show the statement in both languages; the label test fails without it |
| J8 | The journey in Chromium, Firefox and WebKit; the browser's record replayed natively prints `matched`; the kept halt reloads as a scheduled change at the start of its tick and rejects that tick's orders with `halted` |
| Draw budget | Rule 14 item 7 holds in all three browsers |
| Languages | The key sets of the two label files are equal |

## Alternatives considered

| Alternative | Reason for rejection |
|---|---|
| Coloured candles (filled red and green bodies) as the price mark | Colour would be the only cue, and its meaning differs between markets; the open-high-low-close mark reads by shape |
| A new display record carrying 64-bit integers | Prices are bounded below 2²⁴ price steps, where the existing record is exact; a volume beyond is marked. A new record would change the stream for a case the bound removes (RFC 015 finding C-2) |
| Drawing every trade instead of bars | OBS-003 and FIN-008: the Host reduces before display; a trade is one request away in the history |
| Profit and loss shown as 0 before the first trade | It says the agent broke even when nothing values its position |
| Ranking agents by profit and loss | A ranking turns a lesson into a contest and moves rows under the reader; rows keep the agents' order |
| A realistic currency in the lab | It makes the model look like a market a learner could trade |

## Consequences for other RFCs and the requirements

| RFC | Must provide |
|---|---|
| 005 | Section 8's scene layer gains the bar mark and the market's scene; rule 40's budget asserted for the market |
| 007 | The catalogue keys of rule 11; table 4.8's sentences |
| 014 | Rule 1's sources and rule 5's units are read as the circuit's declarations (RFC 015 finding C-2 (a)) |
| External design | Revision 4 (rule 13) |
| Requirements | FIN-007 is rules 1, 2 and 6; FIN-008 is RFC 016 rule 12 with rules 1 and 3 |

## Open questions

| # | Question | Decided by |
|---|---|---|
| 1 | Whether the ladder's five levels per side suffice for the lab's first screen (the full depth is one step away, section 1) | The lab's pull request, from the story |
| 2 | The bar span of the lab (one second, or five) | The lab's pull request, from the chart at the lab's rates |
