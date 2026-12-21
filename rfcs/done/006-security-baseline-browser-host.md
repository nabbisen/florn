# RFC 006 — Security baseline for the browser Host

**Status.** Amended 2026-11-29 by PR-55 (release 0.4.0, rule 5, rule 3's three kinds of change): one **capability** and four flows are added since 0.3.0, each with its control and its test. The capability: a guest of the circuit's controller world can call two Host functions, `read-input` (a held signal's value as the activation began, from the Host's own state) and `set-output` (a recorded `send` of a finite value on a port of the actor's, applied at commit), and the device model's `evaluate` is a place where the Host lifts a list whose size the guest chose; the control is C18. The flows: the circuit's state in a checkpoint file, a section of bytes the domain parses (C19); the plant's size, a number a scenario chose that sizes a matrix, a list of breakpoints and a guest's pins (C20, section 7); the service worker's cache of the WebAssembly files, written on installation and kept alive until the write ends, with nothing of it served but under rule 33's headers (C12); the control interface's trailing optional sections and the display stream's version 2, parsed by the shell from the Host and validated against the bytes left (C14). The fuzz targets `checkpoint` and `module` have seeds (rule 7). Amended 2026-10-31 by PR-30 (release 0.3.0, rule 5): four flows added since 0.2.0, each with its control and its test. The checkpoint file (`.florn-checkpoint`), a new input of zone Z0 parsed by the Host under the maxima of section 7 (2 GiB file, the per-actor memory at most the actor's limit, counts checked before allocation; the kit's maxima test refuses a file one byte over and a four-billion module count in bounded time) with the identity checked field by field before anything is restored (`checkpoint.mismatch`). Origin storage, the user's own files kept as a cache by the application's origin (the Cache API with an index), holding only what the user opened, saved, imported or exported, listed with its size, evictable by the browser and said so; nothing of it reaches the Host but as the same bytes a file would. The installable application: a manifest and two icons served and cached with the application from its own origin; installation grants nothing and changes no behaviour, the same files at the same immutable path (the journeys check the manifest, its icons' origin and the address after every journey). The second transformation of untrusted modules, florn's own metering pass (RFC 010), fuzzed as the first is under rule 7 (`module.rs` admits under both versions) and bounded by the maxima of RFC 003 and the longest check-free path. Amended 2026-10-27 by PR-20: rule 5's advisory check lists two "unmaintained" notices on build-time dependencies of the browser shell's framework (a proc-macro helper and the catalogue parser's YAML reader), neither of which ships in florn, each with its reason in `deny.toml`; the licence allowance gains the Boost licence (permissive) of a hashing crate the same framework uses at build time; the gate weighs the features florn builds, not the framework's server-side ones. Implemented (0.1.0, 2026-10-20); accepted 2026-10-14. Open question 1 decided at acceptance: MPL-2.0 and every other copyleft licence are refused outright (rule 6). Section 7 carries the exact maxima since 2026-10-20 (PR-13). Rule 7 amended 2026-10-20 by PR-14a: fuzz targets built and scheduled; mutation testing deferred to 0.2. Amended 2026-10-29 by PR-22 (release 0.2.0, the review of rule 5): the release adds three data flows, each inside the zones of section 3. The shell's file import and export (external design section 3.9): a file the user picks is a Z0 input handed to the Host as bytes and parsed there by the parsers of C5 and C6 under the maxima of section 7, never by the shell; an export is the Host's bytes handed back through the preview of C7. The display ring (RFC 005 rule 14): shared memory the Host's worker writes with sixteen-byte records of its own making after an activation has ended, read by the page once per frame; a guest never reaches it (C1) and the isolation it needs is C17. The catalogues' text and the labs' stories: data of the application, rendered as text like every other string (C15) and searched for the words of section 6 in CI. C15's test exists from this release: a scenario named with markup renders as text in the journeys. C16's probe stays as 0.1.0 stated it: the ceiling is assumed by browser family, since a probe uses up what it measures. Amended 2026-10-29 by PR-23 (RFC 009 rule 6): section 7 gains the checkpoint file's row. Amended 2026-12-20 by PR-74 (release 0.5.0, rule 5's step 1 for the market domain; RFC 015's consequences for this RFC): four flows are added since 0.4.0, each with its control and its test, as rows C21 to C24: the bytes a guest sends to the venue (Host matching code reads them), the bytes of a message in a scenario file, a built-in whose work a scenario sizes, and the market's state in a checkpoint file. Section 7 gains the market's maxima. Amended 2026-12-21 by PR-74b (release 0.5.0): C25 says that the bundle's `examples/` folder, which the tarball now holds, is neither embedded nor served. Amended 2026-12-21 by PR-74a (release 0.5.0, rule 5's step 1 for the runner's server): one flow is added, the bytes a program sends to `florn app`, as row C25; rule 7 gains the `request` target.
**Tracks.** Requirements SEC-001 to SEC-012, WEB-002, WEB-005, WEB-006, WEB-009, WEB-010, WEB-012, ACT-003, ACT-005, ACT-006, ACT-010, DATA-003, DATA-007, MIG-006, MIG-008, AUTO-005. Requirement IDs refer to `docs/src/requirements.md`.
**Touches.** The threat model of the browser Host, scoped to what is built; the controls that answer it, each pointing at the RFC that specifies the mechanism; what florn deliberately does not claim; the security review that every release performs; the supply-chain policy.
**Depends on.** [RFC 002](./002-guest-contract.md) (what a guest can reach), [RFC 003](./003-module-admission-and-limits.md) (admission and limits), [RFC 004](./004-core-model.md) (manifest and package identity), [RFC 005](./005-host-architecture.md) (the Host, the control interface, hosting), and the external design (`docs/src/external-design.md`, §1, §3.9, §6).

## Summary

florn runs untrusted executable code on one person's machine, inside a browser. The baseline is small and it is entirely built: a guest can reach nothing but the functions of its contract; every module passes one admission step that bounds what it can consume; nothing leaves the machine unless the user exports it, and the application contacts no origin but its own; every module and scenario is identified by the hash of its bytes; the application is served from an immutable versioned address under the isolation headers; and the dependencies are permissive and checked on every build.

This RFC states that model as threats, controls, and the things florn does not claim, so that the next release can check whether a change added a data flow, an integration, or a capability — and update the model rather than assume it.

## Background

The earlier draft modelled a managed, multi-user product: seven human roles, an authorization matrix, module signing, audit retention, and a native capability broker. The owner removed all of it from the baseline: florn is a single-user local tool with no identity to bind roles or signatures to (SEC-010), and a document that says "signed", "role", or "audit" without a key holder or an identity makes a claim the product cannot honour. What remains is the part that is real, and the proofs of concept measured each mechanism: the strict Content Security Policy under which a core module runs with no generated script; the fault points that are identical under every engine; the instance ceiling the browser imposes; the headers that isolation needs; and the empty network log.

## Terms

The terms of the requirements glossary apply. In addition:

| Term | Meaning |
|---|---|
| **Asset** | Something whose loss, alteration, or disclosure would harm the user: their data, their runs' integrity, their machine, the application's availability. |
| **Trust boundary** | A line across which data or control passes from a less trusted party to a more trusted one, and where validation happens. |
| **Trust state** | What florn knows about a module: *validated* (admitted) or *rejected*. Nothing else (SEC-010). |
| **Threat** | A way an actor could harm an asset across a boundary. |
| **Control** | What florn does about a threat, specified in a named RFC and verified by a named test. |

## 1. Scope and assumptions

**Rule 1.** This RFC covers the browser Host and its user interface as built for releases 0.1 to 0.5, and the native headless Host where §9 says so. It does not cover the native graphical application (release 0.6) or any native capability that touches real resources (MIG-006); those get an RFC of their own before they exist.

**Rule 2.** Assumptions. The user's machine, operating system, and browser are trusted; an attacker who already runs code as the user is outside the model. The browser's same-origin policy and its WebAssembly sandbox are the platform's boundaries and are assumed to hold. The user is one person who does not attack themself.

**Rule 3.** The model is scoped to what is built. A release that adds a data flow (a new file format, a new transport), an external integration (a new origin, a native resource), or a capability (a new Host function a guest can call) updates this RFC in the same release (SEC-011, roadmap release checklist).

## 2. Assets

| Asset | Harm to avoid | Owner of the control |
|---|---|---|
| The user's scenarios, modules, run records, and telemetry | Leaving the machine without the user's action; being read by a guest | §5 controls C1, C7, C8 |
| The integrity of a run | A result that differs from what the inputs determine, silently; a run that cannot be reproduced | C9, C10, C11 |
| The availability of the Host and the browser | A guest or a scenario that freezes the Host, the page, or the browser | C2, C3, C4, C5 |
| The user's machine | A guest or the application reaching outside the browser's sandbox | C1, the browser |
| The integrity of the application itself | Running an altered application or an altered dependency | C12, C13 |

## 3. Trust boundaries

```text
   Z5 distribution origin ──(HTTPS, immutable version path)──► Z1 shell (main thread)
                                                                   │ control interface: validated commands
   Z0 inputs: modules, manifests, packages, run records,           ▼
      checkpoints, files chosen by the user ──(validation)──► Z2 Host (dedicated worker)
                                                                   │ admission, imports of the world only
                                                                   ▼
                                                              Z3 guest instances (WebAssembly sandboxes
                                                                   inside the Host's worker)
   Z4 origin storage (a cache) and files on disk ◄──(export preview)── Z1 / Z2
```

| Zone | Holds | Trust | What crosses into it is validated by |
|---|---|---|---|
| Z0 — inputs | Everything the user opens or imports | Untrusted | The Host's parsers and the admission step (C5, C6) |
| Z1 — shell | The user interface on the main thread | Trusted code; untrusted as a source of commands | The Host validates every command (C14) |
| Z2 — Host | Kernel, admission, domains, control interface, in a worker | Trusted; the control boundary | — |
| Z3 — guests | Instances of admitted modules, in the same worker as the Host | Untrusted | The WebAssembly sandbox, the contract, admission, the limits (C1 to C4) |
| Z4 — storage | Origin storage and the user's files | The user's data | Export is explicit; storage is a cache (C7) |
| Z5 — origin | The address the application is served from | Trusted for the version it serves; the only remote party | Immutable version paths over HTTPS; hashes in the release notes (C12) |

Guests run inside the Host's worker, not in a worker of their own: the boundary between Z2 and Z3 is the WebAssembly sandbox plus the admission step, not process isolation. This is stated so that nobody assumes more.

## 4. Threat actors

| Actor | Can | Cannot |
|---|---|---|
| **T1 — malicious module author** | Supply a module that misbehaves in every way WebAssembly allows: loops, recursion, memory growth, bad pointers, floods, malformed sections, forbidden imports, misuse of the contract | Run anything but WebAssembly under the contract; see or touch anything outside its own memory |
| **T2 — malicious scenario or package author** | Supply a manifest or package that is huge, malformed, self-contradictory, or that references a module by a false hash | Make the Host allocate before validating; run a module whose bytes do not hash as declared |
| **T3 — malicious artifact source** | Hand the user a file that claims to be something else | Defeat identity by hash; make a tampered file admit as the original |
| **T4 — hostile or compromised origin, or the network between** | Serve an altered application | Alter a version already cached by the user's service worker; hide from the hashes in the release notes |
| **T5 — malicious or defective dependency** | Enter the build through the Rust ecosystem | Pass the licence and advisory checks unnoticed; add script at run time (there is none) |

Retired from the earlier draft: the over-privileged user (there is one user and no privilege to escalate) and the external network adversary (the browser Host has no network).

## 5. Threats and controls

Each control names the RFC that specifies the mechanism and the test that verifies it.

| # | Threat | Control | Specified in | Verified by |
|---|---|---|---|---|
| C1 | A guest reaches outside its sandbox: files, network, clock, DOM, Host memory | A guest imports only the functions of its world; every other import is refused at admission; no ambient interface exists; the Host lifts values from the guest's memory with range checks and never hands a reference into Host memory | RFC 002 rules 3, 8; RFC 003 rule 5 | Hostile guests with a WASI import and with out-of-range pointers are refused or faulted; AUTO-005 |
| C2 | A guest consumes unbounded execution | Execution budget per activation, counted by instrumentation identically under every engine | RFC 003 §4 | AC-002: the same fault point under every engine |
| C3 | A guest consumes unbounded stack or memory | Stack limiter; memory maximum set at admission; the engine's refusal of growth is returned to the guest, never a crash | RFC 003 §3, §5 | AC-002; the memory-growth guest |
| C4 | A guest floods the Host with effects, payloads, timers, telemetry | Quotas enforced in the import handlers; a violation is the activation's fault and its effects are discarded | RFC 003 rule 17 | The flood guest; each quota exceeded by one |
| C5 | A malformed module crashes the Host or makes it allocate without bound | Validation before anything; size and count maxima; no allocation proportional to a count before the count is checked | RFC 003 §2, rule 4 | Fuzzing of the validator and the lowering code; a module declaring absurd counts is refused in bounded memory |
| C6 | A malformed scenario, package, run record, or checkpoint does the same | Parsers with coded refusals; limits checked before allocation; a checkpoint is restored only when module hash, admission version, and cost model match | RFC 004 §7, rule 39; RFC 003 rule 22; RFC 005 rule 29 | Fuzzing of the manifest and run-record parsers; a manifest with 10⁷ actors refused in bounded memory |
| C7 | Data leaves the machine | No network interface exists in the Host or in guests; the application contacts no origin but its own; export is explicit, previewed, and a file the user hands over; there is no URL that carries scenario content | RFC 005 rules 30, 34; external design §3.9 | AC-013: the network log holds no other origin; the export preview matches the file |
| C8 | A guest exfiltrates through telemetry or the trace | Telemetry goes only to the Host and the display; the trace and the diagnostic log stay on the machine until exported with the preview of C7 | RFC 002 §5.5; RFC 005 §5 | Covered by C7 |
| C9 | A module is replaced by another with the same name | Identity is the SHA-256 of the bytes, in the manifest, the package, and the run identity; a package whose module bytes do not hash as declared is refused; the interface shows the hash | RFC 004 rules 16, 34; RFC 001 rule 40 | A renamed module file fails `module.hash-mismatch` |
| C10 | A run's result is altered or misattributed | The run record is never an input to execution; replay re-executes from the inputs and reports divergence; the run identity carries every input and the environment | RFC 001 rules 41, 49, 50 | AC-003 |
| C11 | State leaks between runs or actors | Every actor has its own linear memory; a new run instantiates fresh; restore creates a fresh instance | RFC 002 rule 39; RFC 003 §6; ACT-003 | The checkpoint tests; the isolation test of the conformance kit |
| C12 | The user runs an altered application | Each version at an immutable address over HTTPS; the application never updates itself; the release notes list the SHA-256 of every served file; the service worker caches what was served (the page's files and the shell's and the Host's WebAssembly on installation, whatever a page fetches later as it is fetched, each write kept alive until it ends) and the interface shows the version and its origin | RFC 005 rule 35; external design §6 | A release checklist item; the version shown matches the release notes; the journeys start the application offline after one visit, and after records of 4 MB are kept, in one context and across two |
| C13 | A dependency brings copyleft, a known vulnerability, or run-time script | Permissive licences only, checked on every build; advisories checked on every build; versions pinned; no script generated at run time and no third-party script in the application, not even for the hosting workaround | SEC-012; RFC 005 rule 44; OD-12 | `cargo deny check` and `cargo audit` in CI; the policy forbids inline and generated script (POC-1 M5) |
| C14 | The shell, or something it renders, acts on the Host without validation | Every command is validated by the Host; an invalid one changes nothing; only `intervene` changes the logical world and is recorded | RFC 005 rules 25, 27 | Each command with invalid parameters produces its code and no change |
| C15 | Text from a module or a scenario is interpreted as markup or script in the shell | The shell renders every string from a manifest, a module, or a file as text; the policy forbids inline script; canvas labels are drawn as text | RFC 005 rule 34; the framework's escaping | A scenario whose actor name is `<script>` and a manifest whose description is markup render as text |
| C16 | A scenario exceeds what the browser can hold and the page dies | Capacity is probed at start-up and checked before anything is instantiated; a warning precedes a limit; instantiation failures are Host faults, never crashes | RFC 003 rule 20; RFC 005 rules 10, 18 | A scenario beyond capacity is refused with the numbers; POC-4's failure modes |
| C18 | A guest of the circuit domain abuses the two functions its world adds, or the list the device model returns | `read-input` answers from the state at the start of the activation and reads nothing the guest did not name; `set-output` is a recorded effect under the quotas of C4, its port must be one of the actor's own and its value finite (else the contract violation `12018`); the device model's `evaluate` is checked for length (`n + n² + 1`) **before** the list is lifted from guest memory, for finite values and for its last entry being 0 or 1 (`circuit.stamp-invalid`, the device faults), a device's timer or send is the contract violation `12019`, one compound activation has one budget, at most one guest device exists (`circuit.device-limit`) and it has two to sixteen pins (`circuit.device-ports`) | RFC 012 rules 11, 18 to 20; RFC 002 rules 44 and 47; RFC 003 rule 12 | `circuit_cps`, `circuit_device` and `circuit_guests` of the kit under both Hosts: the hostile devices (a stamp of the wrong length, a non-finite stamp, a timer, a send, a trap, a non-converging model) and the hostile controllers (a non-finite output, a trap) end as faults of their own actor, the plant goes on or the run ends by the policy |
| C19 | A checkpoint file's circuit state is hostile | The checkpoint's decoder holds a domain's state as opaque bytes under the size maximum of section 7; the circuit reads it at the restore with every count checked against the bytes left before anything is allocated, refuses one that is not its own or does not fit the scenario's plant, and a refused state refuses the restore | RFC 012 rule 29; RFC 009 rules 1 and 6 | `fuzz_seeds` of the kit cuts the state at every length and sets every byte to four values: refused or read, never a panic; the `checkpoint` fuzz target starts from checkpoints of the kit's small guests and of a plant with no guest |
| C20 | A scenario sizes a matrix, a list or a guest's pins without bound | The domain estimates what the plant needs before anything is instantiated and refuses it with `circuit.too-large` naming the size and the bound; the profile's bounds are at most the Host's maxima of section 7 (`circuit.profile-value`); the pending breakpoints are bounded and the run ends with `run.limit-exceeded` when they pass the bound | RFC 013 rule 18; RFC 012 rules 9 and 19 | `circuit_static` (one above each maximum refused, on both Hosts' maxima), `circuit_advance` (the breakpoints), `a_device_module_declares_exactly_one_pin_kind_of_two_to_sixteen_pins` |
| C17 | Shared memory exposes the page to cross-origin timing attacks | The isolation headers that shared memory requires are the browser's mitigation, and the application loads nothing cross-origin | RFC 005 rule 33 | The headers are present on every served and cached response |
| C21 | A guest sends the venue bytes made to crash or confuse the Host's matching code: a message of the wrong size or kind, a price or a quantity outside what the instrument allows, a client id used twice, more messages than its limits | The venue reads each message by its kind's fixed size and layout, with no length taken from the bytes, and refuses a malformed one with a `rejected` naming the reason and, where the bytes show it, the client id; every order is checked against the instrument's bounds and the session's limits (`max-order`, `max-position`, `max-resting`, `max-in-flight`) before the book sees it; prices and quantities are integers whose bounds are validated so that no computation overflows; the guest library takes and refuses exactly what the Host does | RFC 015 rules 3, 6 and 12; RFC 016 rules 3, 4 and 11 | `market_contract.rs` (`each_malformed_form_is_refused_with_its_request_and_its_readable_client_id`, `the_two_readings_take_and_refuse_the_same_bytes`); `market_venue.rs`; the `market` fuzz target (the readings take and refuse the same bytes, and what is taken encodes to the bytes read) |
| C22 | A scenario file, possibly from a shared package, carries bytes that a scheduled change delivers as a message (a `message` change: RFC 015 finding C-1) | The bytes are written in hexadecimal in the manifest's text, which section 7 bounds, and read by the manifest's reader (an odd number of digits or a character that is no digit is refused as a type error); more than the payload maximum of section 7 is refused at validation with the manifest's too-large refusal naming the bytes found and the maximum; a `message` to a built-in is refused with `control.invalid` (it was accepted and ignored before 0.5.0); the guest that receives one has the contract's own limits and treats every message as untrusted (C1, C4) | RFC 004 rule 20; RFC 015 findings C-1 and C-7 | The `manifest` fuzz target (the reader of hexadecimal); `changes_kind.rs`; `market_change.rs` (`a_scheduled_change_is_refused_with_the_same_codes`); `domain_hooks.rs` (`a_message_to_a_builtin_is_refused_with_control_invalid_naming_the_target`) |
| C23 | A scenario sizes the work of a built-in (the venue, a flow) so that one activation does more than the Host can hold | A built-in's quotas are the Host's maxima (RFC 003 rule 19, as amended by PR-59), and the market bounds its work below them at validation: at most 500 sessions, the sum of `max-resting` at most 20,000, the sum of `max-in-flight` at most 5,000, and the events of one instant within half the scenario's `events-per-instant` by the formula of RFC 016 rule 13 (`market.sum-maximum`, `market.instant-bound`); a built-in that faults ends the run with `host-fault` and `run.builtin-faulted`, where it was skipped from then on | RFC 015 rule 3 and finding C-6; RFC 016 rule 13; RFC 008 rule 19 | `builtin_faults.rs` (`a_builtin_activation_at_the_hosts_maxima_commits`, `the_fault_switch_ends_the_run_with_host_fault_and_the_code`); `market_codes.rs` (`the_sums_over_the_sessions_have_maxima`); `market_throttle.rs` (the instant's bound, one beyond and one within); `market_budget.rs` (`a_venue_at_the_sums_maximum_can_be_inspected`) |
| C24 | A checkpoint file's market state is hostile, or does not belong with the file's kernel part | The market's state is held as opaque bytes under the checkpoint's maximum and read by the domain with every count checked against the bytes left, whole, before any of it is taken: a state that is not this scenario's (its sessions, its flows, its book's order, its limits and prices) is refused and changes nothing. **What is not checked:** a market state is not cross-checked with the kernel's queue of messages and timers in the same file, so a file may carry the market of one instant with the queue of another. What that costs is a flow that draws once more or less, or stays silent, and the agents told the venue's answers at other times; it is never a trade outside the rules, because every order the venue then sees passes the checks of C21 and every trade is at a price inside the instrument's bounds, for whole lots, and an agent never trades with itself. A file is the user's, and a user who edits one gets a run of what was written | RFC 015 rule 20; RFC 016 rule 16; RFC 009 rules 1 and 6 | The `restore` fuzz target (the market's state mutated field by field, never a panic, an allocation the bytes did not pay for or a hang); `domain_restore.rs`; `market_checkpoint.rs` (`what_is_not_a_state_is_refused_and_changes_nothing`, `a_state_with_one_byte_changed_is_refused_or_exports_again`); `market_checkpoint_splice.rs` (six files with the queue of one instant and the market of another, each restores and runs to the end, every trade within the rules) |
| C25 | A program on this computer, or a page of another origin, sends the runner's local server (`florn app`) bytes made to read a file it should not, to crash it, to tie up its connections or to learn something it does not serve | The server listens on 127.0.0.1 only: the address is not an argument. It answers from a table of files built into the binary, by exact path, so it opens no file, lists no folder and decodes no path: `..`, an encoded `..`, a doubled or a trailing slash, a percent sign and a path of another case are not in the table and are answered 404. Only GET and HEAD are answered (405 with `Allow` for any other method); the request line is read to 2,048 bytes and the head to 8,192 bytes and 64 header lines, and a request beyond them, in a form it does not read (an absolute URL, a bare line feed, a folded or nameless header line) or of another version of HTTP is refused with 414, 431, 400 or 505 before any path is looked at; no request body is read; a connection is closed after its answer; at most 64 connections are served at once, and the time of each is bounded **in total**, not per read or write (a client that sends or reads a byte at a time gets no more than the whole): 10 seconds from the accept to the end of the head, 30 seconds from the first byte of the answer to its last, and 2 seconds and 256 KiB for what the client still sends after the answer, which the server reads so that closing does not reset the answer a browser is reading. Every answer, an error included, carries the headers of RFC 005 rule 33, and the media types are those of the test server of the browser checks. The build embeds the files of the bundle that `ci/bundle.sh` made and nothing else (the bundle also holds `serve.py` and the `examples/` folder, which are in the tarball for a person to read and run and are neither embedded nor served), each checked against the bundle's list of SHA-256 digests (a file that differs, one the list does not name, one it names and the folder lacks, or a name outside `A-Za-z0-9._/-` fails the build); `serve.py` and `examples/` are not embedded. A build from source embeds nothing and serves nothing. **What it does not defend:** the server holds no secret, no scenario of the user's and no run, only the files of the release, which are public; any program on this computer, **of any user** (the loopback address is shared by all of them), and a page that reaches the port by rebinding a name, can read them, and that gives them nothing the release page does not, and the same programs can fill the 64 connections for as long as they keep opening them. **The origin:** the browser keeps the person's files for the application (origin storage, RFC 005 rule 36) under `http://127.0.0.1:PORT`, so a program that holds that port when the page is opened is served that origin's storage. `florn app` refuses a port that is taken and says so, which is the defence there is; the person keeps it by opening the page only while `florn app` (or `serve.py`) says it is listening. `serve.py` has the same property | RFC 005 rules 31 and 33; PR-74a | The `request` fuzz target (the runner's own parser file, with its invariants: a read request is a GET or HEAD of a printable path, a decision stands when bytes are added); `app/tests.rs` (every file with its headers and type, HEAD, the paths and methods and forms refused, the loopback address, the limit of connections, the three deadlines in total (a client that sends a byte at a time, one that reads nothing, one that goes on sending after its answer), the media types and headers equal to `ci/browser/serve.js`'s); `ci/check-bundle.py --florn` over the built binary, byte for byte; the journeys run against `florn app`; the build's digest check, with five planted bundles that fail it |

## 6. What florn does not claim

**Rule 4.** florn makes none of these claims, and no document, label, or message may suggest them.

| Not claimed | Why | What the user sees instead |
|---|---|---|
| Modules are signed, verified, or trusted | No identity to bind a signature to; no key holder | The hash and the origin the user supplied; the trust states *validated* and *rejected* |
| Actions are audited | No identity to attribute them to | A diagnostic log of what the Host did, for diagnosis |
| Roles or permissions | One user | Nothing |
| Protection against an attacker on the user's machine or in the user's browser | Outside the model (rule 2) | Nothing |
| Isolation of guests from each other beyond the WebAssembly sandbox | Guests share the Host's worker | The statement in §3 |
| Confidentiality of exported files | Once exported, a file is the user's to protect | The export preview says what the file contains |
| Any security property of the native graphical application or of native resource access | Not built; separate RFC | Nothing |

The words *signed*, *audit*, *role*, *permission*, and *trusted module* do not appear in the user interface or in the documentation for these releases.

## 7. Input validation maxima

The maxima below bound every allocation that untrusted input could size. They are Host constants, published in the support matrix, and a scenario may only lower the ones RFC 004 exposes.

| Input | Maximum | Where checked |
|---|---|---|
| Module file | 32 MiB; 100,000 functions, 10,000 globals, 16 tables with 1,000,000 elements, 10,000 segments with 32 MiB of data, 1,000 imports, 1,000 exports, 64 custom sections | RFC 003 rule 5, before parsing further |
| Manifest text | 4 MiB; 16 domains, 10,000 modules, 100,000 actors, 4,096 ports per actor, 1,000,000 connections, 4,096 ports per connection, 100,000 scheduled changes, 1,024 limit classes, names of 256 bytes; the exponent of a quantity, once normalised, 1000 in magnitude; counts checked before the elements are parsed | RFC 004 rules 23, 39 |
| Package | 10,256 entries, 2 GiB in all, a module entry 32 MiB; entries hashed as they are read | RFC 004 §6 |
| Run record | 1,000,000 entries, an entry 1 GiB, 4 GiB in all; a chunk is parsed only after its declared size is checked | RFC 005 rule 29 |
| Checkpoint | Memory size at most the actor's memory limit; global and table counts as the layout declares | RFC 003 rule 22 |
| Payload, telemetry, effects, timers | The quotas of RFC 003 §5: 64 KiB, 16 KiB, 1,000 and 64 by default; 16 MiB, 16 MiB, 100,000 and 65,536 at most | The import handlers |
| Control-interface message | Unknown fields refused; a trace window of at most 10,000 records | RFC 005 rule 27 |
| Checkpoint file | 2 GiB; an actor's memory at most that actor's memory limit; at most the scenario's actors, each one of them; every count checked against the bytes left before anything is allocated; a domain's state is read by the domain under the same discipline (the circuit's, C19) | RFC 009 rule 6, in the checkpoint's decoder and at restore |
| Plant | Unknowns at most 256 by default, at most 512 in the browser Host and 1,024 in the native Host (`8·n²` bytes of matrix: 2 MiB and 8 MiB); pending breakpoints at most 65,536 by default, 262,144 in the browser Host (8 MiB) and 1,000,000 in the native Host (32 MB); a guest device has two to sixteen pins and at most one exists; `evaluate` returns exactly `n + n² + 1` values, the length checked before the lift | RFC 013 rule 18; RFC 012 rules 9 and 19; the domain's `validate` and the call-in handle |
| Market | At most 500 sessions; the sum of `max-resting` at most 20,000 and the sum of `max-in-flight` at most 5,000; a session's `max-order` and `max-position` at most 2³² − 1, `max-resting` and `max-in-flight` at most 1,000; one instrument; `max-price` at most 16,777,215 price steps; a name of at most 16 characters and a currency of at most 8; the events of one instant within half the scenario's `events-per-instant` by the formula of RFC 016 rule 13; a message of a fixed size for its kind (the longest 64 bytes) | RFC 015 rules 3, 4 and 6; RFC 016 rule 13; checked at validation by `florn-domain-market`, each one beyond refused with its code and one within accepted (`market_codes.rs`, `market_throttle.rs`) |

The values were set with the defaults of RFC 003 rule 19 in Phase 1 (2026-10-20, PR-13) and are the constants of the model, admission, record and control crates.

## 8. The security review

**Rule 5.** Every release performs the review below before it is tagged (roadmap release checklist, item 2). The architect performs it; the verifier runs the tests; the owner sees the result in the release notes.

| Step | Question | Evidence |
|---|---|---|
| 1 | Did this release add a data flow, an external integration, or a capability? | The diff of the control interface, the contracts, the file formats, the origins, the Host functions |
| 2 | If yes, is this RFC updated in the same release? | The RFC's change note |
| 3 | Do the controls of §5 still hold? | The named tests pass on every supported engine |
| 4 | Do the dependencies pass? | `cargo deny check licenses advisories bans sources` and `cargo audit` clean; the allow-list of rule 6 |
| 5 | Did fuzzing run since the last release? | The fuzz targets of rule 7 ran for the agreed time without a crash, or the crashes are fixed |
| 6 | Does any document or label make a claim of §6? | A search for the forbidden words |
| 7 | Are the served files' hashes in the release notes? | The release notes |

**Rule 6.** Licence allow-list for anything linked into florn: Apache-2.0, Apache-2.0 WITH LLVM-exception, MIT, BSD-2-Clause, BSD-3-Clause, ISC, Zlib, 0BSD, Unicode-3.0, Unicode-DFS-2016, CC0-1.0. Anything else fails the build, including MPL-2.0 and every other copyleft licence, weak or strong; a crate offering a choice of licences passes if one of its choices is on the list. An exception is an owner decision recorded as an amendment of this rule, never a per-crate override in the build configuration. Measured at acceptance: the Stage 0 dependency trees (324 crates in the browser interface stack, 168 in the core and engine stack, 331 in the telemetry stack) contain no copyleft crate, so the rule costs nothing today; the crates it is known to exclude (`colored`, `option-ext` through `dirs`, `resvg` and `usvg`) all have permissive alternatives. Test-only tools (Playwright and its browsers) are not linked and are outside the list.

**Rule 7.** Fuzz targets, run with `cargo-fuzz` by the verifier: the module validator; the admission transformation on valid modules (the output must validate); the canonical ABI lifting of every type of the subset; the manifest parser; the package reader; the run-record and checkpoint readers; the control-interface decoder; from 0.5, the request that `florn app` reads (PR-74a). Mutation testing (`cargo-mutants`) measures whether the hostile-guest tests would notice a removed check. Amended 2026-12-21 (PR-74a): the `request` target fuzzes the parser of the request that `florn app` reads, the runner's own source file included by its path (it uses only the standard library), from requests of a browser and the forms the server refuses (`fuzz/seeds/request/`; an input length of 16 KiB). Amended 2026-10-20 (PR-14a, the owner's decision): the fuzz targets exist under `fuzz/` for the eight parsers of untrusted input (manifest, package, run record, `run.toml`, checkpoint, control message, trace record, module), run by continuous integration weekly, on dispatch and on every tag, and before a tag by the release checklist; mutation testing is deferred to release 0.2. Amended 2026-11-29 by PR-55 (release 0.4.0): the `module` target starts from the shipped modules of `scenarios/modules` (valid files of 19 KB to 106 KB; an input length of 128 KiB) and the `checkpoint` target from fifteen checkpoints of the kit's own small guests and of a plant with no guest (`florn-conformance fuzz-seeds`; none over 512 KiB, the target's input length, 2.7 MB in all), because a checkpoint of the shipped modules holds every actor's memory and is 1.2 to 5 MB, which grew the cached corpus by 350 MB in two minutes (PR-34a); the job prints each target's executions and its peak resident memory, which the release notes record.

## 9. The native headless Host

**Rule 8.** The native headless Host of release 0.1 has the same baseline with these differences: there is no hosting (§3 Z5 does not exist; the binary is a release artifact with its hash in the release notes); the Host reads and writes the files the user names on the command line and nothing else; there is no shell, so C14 and C15 apply to the command line's parsing instead. It grants no capability outside the virtual world (MIG-006, MIG-008): until the RFC that defines capability profiles exists, the native Host has no file, network, or device access that the browser Host does not have, except the files named on its command line.

## 10. Verification

| Property | Test |
|---|---|
| Every control of §5 | Its named test, in the conformance kit, under both Hosts and every supported engine |
| No other origin | A full browser session with every feature used; the network log holds only the application's origin (AC-013) |
| No generated script | The policy of RFC 005 rule 33 reports no violation in a full session; the served files contain no `eval`, `new Function`, or `blob:` script |
| Maxima | For each input of §7, an input one above the maximum is refused in bounded memory and time; one below is accepted |
| Forbidden words | The documentation and the catalogues contain none of the words of §6 in the forbidden sense |
| Dependencies | `cargo deny` and `cargo audit` pass in CI on every push |
| Fuzzing | Each target of rule 7 runs in CI for a fixed time per release |
| Trust states | The interface shows *validated* or *rejected* and nothing else for a module |

## Alternatives considered

| Alternative | Reason for rejection |
|---|---|
| A worker per guest for process-level isolation | The browser's instance ceiling and memory are per renderer process anyway; a worker per actor costs far more than the WebAssembly sandbox adds; and the Host would cross a message boundary per activation (0.2–0.3 µs becomes tens of µs). Stated as not claimed instead. |
| Module signing and a trust store | No identity, no key holder (SEC-010). A tampered module is already a different module by hash. |
| Encryption of origin storage | The browser's storage is already the user's; a secret on the same machine protects nothing against the attacker of rule 2. Files are the durable form and the user's to protect. |
| A permission dialog for guest capabilities | There are no capabilities to grant in the browser Host. When native capability profiles exist, their RFC designs the grant. |
| Subresource integrity attributes on the application's own files | Useful against a compromised origin only if the page itself is intact; the page is served from the same origin. The hashes in the release notes and the immutable path are the control; SRI may be added without an RFC. |
| Allowing MPL-2.0, by default or per crate | Weak copyleft; the owner's policy is permissive only, and no crate florn links needs it. Refused outright; an exception would amend rule 6. |

## Prior art

| Topic | Precedent |
|---|---|
| WebAssembly as a sandbox for untrusted code | The design of WebAssembly itself; the deterministic-execution guidance of the Wasmtime project |
| Threat modelling by assets, boundaries, actors, and controls | STRIDE-style modelling, reduced to the threats the architecture actually has |
| Local-first applications that contact no third party | The project's own requirements, enforced by a Content Security Policy |
| Licence and advisory gates in CI | `cargo-deny`, `cargo-audit`, as used across the Rust ecosystem |

## Consequences for other RFCs

| RFC | Must provide |
|---|---|
| 007 — Error model | Codes for every refusal named in §5 and §7, and the catalogue rule that none of the words of §6 appears |
| 003 | The maxima of §7 next to its defaults (rule 19) |
| 005 | The release-notes hashes (C12); the fuzz targets' crates |
| Native capability profiles (future RFC, before 0.6 or MIG-006) | The capability broker, the grant, and the update of this model |
| External design | §3.9's trust states and the export preview are this RFC's C7 and C9 |
| ROADMAP | Release checklist item 2 cites this RFC's §8; S0-19's CI runs the checks of rule 5 steps 4 and 5 |

## Open questions

| # | Question | Decided by |
|---|---|---|
| 1 | ~~Is MPL-2.0 acceptable per crate, or refused outright?~~ Decided by the owner at acceptance: refused outright; see rule 6. | — |
| 2 | Whether the served files' hashes are also embedded as subresource integrity attributes | Phase 2, with the hosting |
| 3 | The fixed fuzzing time per release | The verifier, in Phase 1 |
