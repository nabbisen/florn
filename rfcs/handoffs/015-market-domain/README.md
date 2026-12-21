# Phase 5 handoff package — market, release 0.5.0

Entry point for the implementation of RFC 015, 016 and 017, accepted on 2026-12-02. Written 2026-12-02. **The schedule below is proposed to the owner with this package; the team starts PR-58 when the owner authorises it and starts the job.** The roles are those of Phase 4: the architect designs, plans and reviews; the development team implements from this package; a verifier session checks two units (decision D6); the owner authorises and starts each job. The work is serial, on `main` alone, and the roles exchange files (OD-13; the rules and the authorisations are in the contributing chapter).

| Document | What it is |
|---|---|
| [`implementation-handoff.md`](./implementation-handoff.md) | What each area must do and when it is done; the rules that hold in every unit, the CPU and heat rules among them |
| [`task-breakdown-pr-plan.md`](./task-breakdown-pr-plan.md) | Eighteen units, PR-58 to PR-75, in the order they are done and grouped in milestones; the progress table |
| [`acceptance-qa-checklist.md`](./acceptance-qa-checklist.md) | The checks per unit, each beginning with the contract rules the unit touches; journey J8; the release review of 0.5.0 |
| [`verifier-brief.md`](./verifier-brief.md) | The brief for a verifier session, ready to paste, for the two units that have one |

## What Phase 5 delivers

The roadmap's Phase 5, the third domain: several agent guests trade against a matching engine, and the trace is identical under both Hosts. Agents are guests of the world `florn:market/agent`; they talk to one venue, run by the Host, only by messages over sessions with a latency each. The venue keeps one central limit order book with price–time priority, prevents self-trades and enforces each session's limits before matching. A seeded flow, Host code, is the model of the rest of the market. Every value is an integer. The application gains a price chart of candles, the book ladder, a profit and loss table, the market's inspectors, the learning lab `market-lab` and journey J8.

The purpose beyond the feature is to test the core under high event volume. RFC 015 section 9 names every change the core needs (C-1, C-2, C-5 to C-8), and milestone M1 makes them before any market code exists. **A change the core needs that the table lacks is a new finding**: stop, write it to the architect, and the RFC is amended first.

## The milestones and the order

Planned by evidence, not by date. Each ends with a report from the architect to the owner.

| M | Name | Units | Ends with |
|---|---|---|---|
| M0 | The package | (the architect's) | This package; the requirements and glossary revised; external design revision 4 proposed |
| M1 | The core prepared | PR-58 to PR-63 | Phase 4's three carry-overs closed; C-1, C-2, C-5 to C-8 made, each tested in the kit's test domain or in the domain it changes; every shipped scenario keeps its digest; a dispatched CI run green. No market code yet |
| M2 | The market, headless | PR-64 to PR-70 | Agents trade against the venue natively and through the kit in three browsers; every market scenario has one digest under both Hosts and on every engine; a checkpoint at the half restores in the other Host; the run record's budget is measured. **This is the roadmap's exit criterion** |
| M3 | The application | PR-71 to PR-73 | J8 and `market-lab` pass in Chromium, Firefox and WebKit; the guide's chapters in both languages; the owner's hands-on pass at their own pace |
| M4 | Release 0.5.0 | PR-74 to PR-75 (PR-74a, PR-74b, PR-74c) | The security audit and the threat model's new rows; the compatibility page; the release notes carry the evidence for the exit criterion; the owner approves the tag |

The critical path is PR-61 (a change that carries an intervention) and PR-62 (series declared by a domain), on which the market's shocks and chart depend, then PR-64 to PR-67 (the domain, the contract, the venue) to PR-70 (the cross-Host identity). A milestone does not wait for the owner's pending hands-on checks of earlier releases.

## Start here: milestone M1, the core prepared (PR-58)

For each unit, read its row in `task-breakdown-pr-plan.md`, the matching section of `implementation-handoff.md` and its row in `acceptance-qa-checklist.md` (B-nn) before you write anything. Each review request begins with the contract rules the unit touches, quoted from their own RFC. Push with `git push upstream main`; stage files by name. **A code and its RFC 007 row land in the same commit**: `the_catalogue_is_the_rfc` reads RFC 007.

## How a unit goes

1. The owner starts the job. One unit is in flight at a time and nobody else pushes meanwhile.
2. Read the unit's row in the plan, the RFC rules it cites **in their own RFC**, and the code it touches.
3. Implement; the routine of the contributing chapter green locally, within the CPU and heat rules (implementation handoff, section 4); the digests of `scenarios/` unchanged unless the unit says why; a commit message under 400 characters; stage files by name.
4. Push, wait for CI. A red WebKit job on the macOS runner is re-run once; a second failure, or any other red job, is reported. Write the review request, with the evidence, in the review-request folder of the team handover.
5. For the two units marked **V** a new verifier session runs its checks, written before it reads the implementation, and reports in a file beside the review request. The architect reviews the unit and the verifier's report, and records the outcome in the progress table.
6. A question, a defect found in the design, or a finding against the core is a file to the architect and not a decision in code.

## What stays out

Several instruments, auctions, order modification, hidden orders (decision D1); latency per direction or with jitter (D2); self-trades allowed (D3); fees; other marks than the last trade; a replay venue (RFC 016 rule 15 says what it would need; after Phase 6); a depth chart, several instruments' views, charts of agents' own telemetry, graphical authoring of a market beyond parameters, sessions and changes (RFC 017 rule 15); the native shell (0.6). Anything the owner did not decide is an open question in an RFC or in this package, never a quiet choice in code.
