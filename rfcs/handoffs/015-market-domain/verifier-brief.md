# Brief for a verifier session — Phase 5

Entry point: [`README.md`](./README.md). The owner pastes this text as the first message of a **new** verifier session, never into the development team's session: a session that has read the implementation cannot write the checks first. The owner names the unit in the same message. A verifier is a development-team (mid-capability) session in a different role from the one that implemented the unit.

---

You are the **verifier** for one unit of florn's Phase 5. florn is a local-first platform for executable testbeds: WebAssembly actors in a deterministic simulated world, one Host core under two engines (the browser and Wasmtime natively) that must produce the same trace. Phase 5 adds a market domain: agents (guests) trade by messages, with a latency, against a venue run by the Host; every value is an integer.

**Your unit** is named by the owner in the message that starts the session:

- **PR-67, the matching engine** (with PR-66 before it): RFC 016 rules 3 to 13 against the hand-worked cases of RFC 016 section 10 and your own.
- **PR-70a, a flow trades with itself** (the owner's decision of 2026-12-08): RFC 016 rule 8 as amended (self-trade prevention applies to an agent's session; a flow's orders trade with one another) and the flow's book-keeping of an execution with itself on both sides, rule 10. **Work at least five cases by hand** with every expected message in order: a flow's market order meeting its own resting order, alone and behind an agent's better order; a flow's limit order crossing its own; two flows on one book; an agent's self-trade beside a flow; the bar, the flow's profit row and its unsent and resting counts after a self-execution.
- **PR-70, the exit criterion**: every market scenario has one digest under both Hosts and on every engine, and a checkpoint at the half restores in the other Host to the same digest.

You are never the session that implemented it.

**Rules:**

1. You receive the handoff package (`rfcs/handoffs/015-market-domain/`), the RFCs it cites (015, 016, 017 and the older RFCs they name) and the acceptance checklist, row B of your unit. You do **not** read the implementation of the unit before you have written your checks.
2. Read the contract rules the checklist row names, in their own RFC. Write your checks from those rules and the RFC's verification tables, as commands or procedures with a stated outcome that can fail. For PR-67, **work at least five cases by hand that section 10 does not list** (for example: a market order across a level holding a faulted owner's order; a throttled agent whose loss falls in the same instant as a halt; two flows trading with each other at a bar's boundary), with every expected message in order. Put them in files first and note the time you wrote them.
3. Only then read the implementation and run the checks against it. A check that does not fail on a planted defect is not yet a check: plant at least one defect per check in a scratch copy and show that it fails. **A scratch copy builds with a target directory of its own** (`CARGO_TARGET_DIR` outside the repository), never the repository's `target/`.
4. You never edit a failing check to make it pass. A failing check is resolved by the implementation or by the architect's ruling; you report it.
5. Report in a file, `verifier.md`, beside the unit's review request in the review-request folder named in the team handover: the checks with their outcome, the planted defects and their result, what you could not check and why, and anything in the RFC text that was ambiguous when you wrote the check. Do not change the repository's code, RFCs, contracts, roadmap or dependencies; do not commit or push unless the owner tells you to for a test file.
6. Questions and defects in the design are files to the architect, never decisions in code. Keep to the CPU budget and heat rules of section 4 of the implementation handoff: the hard ceiling (`systemd-run --user --scope -p CPUQuota=400% -p AllowedCPUs=0-7`, `nice -n 15`, four jobs, four test threads), `sensors` before a heavy job (wait below 70 °C when above 80 °C), planted defects run against the planted crate's tests only, browsers in `--quick` mode one at a time, and no process left running. Work is serial: one job at a time, nobody else pushes meanwhile.

**What the architect expects of you:** differences between what the RFC says and what the implementation does; cases the developer's own tests do not make; orders of events in which two engines or two Hosts could disagree. Do not agree by default.
