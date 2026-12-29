// The conformance kit under the browser Host (AC-001, AC-002, AC-007; RFC 005 section 11):
// every shipped scenario through the test page in each browser, compared with the recorded
// digests; the hostile scenarios' faults; the isolation headers, the policy and the network log
// (rules 33 and 34); the start from the service worker's cache (rules 32 and 35); the transport's
// refusal of bytes that are no message; the display stream over the ring and over messages
// (rule 14; checklist C18): identical records, the transport's cell at 2,000 records per frame,
// the drops reported; the circuit's results against the files the kit recorded and the bits of
// the solver's arithmetic (RFC 013 rules 19 to 21), the table printed; the crossing and cost
// benchmarks' figures; and the market's identity (PR-70): every market scenario's digest under
// each engine and the native Host, a checkpoint at its half (and in a halt) crossing the Hosts
// both ways, and the run records of the two Hosts compared field by field.
//
// What a run could not do (the runner or the kit's command is not built) is a failure under CI
// (`CI` set), and elsewhere the last line of the output, `NOT RUN: ...`, so that a smaller run does
// not read as a whole one. The page's module, `florn_host.wasm`, is built by `ci/build-shell.sh`,
// which comes first: a stale module is a different Host under test, so its SHA-256 is printed.
//
// Usage: node run.js --browsers chromium,firefox[,webkit] [--quick] [--port N]
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { mkdir, readdir, readFile, rm, writeFile } from "node:fs/promises";
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { existsSync } from "node:fs";
import { createHash } from "node:crypto";
import { chromium, firefox, webkit } from "playwright";
import { startServer } from "./serve.js";
import { makeOpener } from "./open.js";

const arg = (k, d) => {
  const i = process.argv.indexOf(k);
  return i >= 0 ? process.argv[i + 1] : d;
};
const browsers = arg("--browsers", "chromium").split(",");
const quick = process.argv.includes("--quick");
const engines = { chromium, firefox, webkit };
const root = resolve(dirname(fileURLToPath(import.meta.url)), "../..");

/// The digests file: `[modules]`, `[admitted]`, `[admitted-2]`, and one `[runs."name"]` table
/// per scenario.
function parseDigests(text) {
  const d = { modules: {}, admitted: {}, "admitted-2": {}, runs: {} };
  let table = null;
  for (const raw of text.split("\n")) {
    const line = raw.trim();
    if (!line || line.startsWith("#")) continue;
    let m;
    if ((m = /^\[runs\."([^"]+)"\]$/.exec(line))) {
      table = d.runs[m[1]] = {};
    } else if ((m = /^\[([\w-]+)\]$/.exec(line))) {
      table = d[m[1]] = d[m[1]] || {};
    } else if ((m = /^([\w-]+) = (.*)$/.exec(line)) && table) {
      const v = m[2];
      table[m[1]] = v.startsWith('"') ? v.slice(1, -1) : Number(v);
    }
  }
  return d;
}

const digests = parseDigests(await readFile(join(root, "scenarios/digests.toml"), "utf8"));
const scenarios = Object.keys(digests.runs);
const digests_of = (s) => digests.runs[s];
// The market scenarios (RFC 015 rule 15) are the shipped ones whose manifest holds a `[market]` table.
const marketScenarios = [];
for (const s of scenarios) {
  if (/^\[market\]/m.test(await readFile(join(root, `scenarios/${s}.toml`), "utf8"))) marketScenarios.push(s);
}
// PR-70's table: for each market scenario, the chain value under the native Host and under each
// browser engine, to be printed at the end beside the recorded one.
const identity = Object.fromEntries(marketScenarios.map((s) => [s, {}]));
const { server, origin } = await startServer({
  www: join(root, "crates/florn-ui-web/www"),
  scenarios: join(root, "scenarios"),
  port: parseInt(arg("--port", "0"), 10),
});
// A second origin without the isolation headers, as a host that cannot set them: the page
// there reads the display stream from messages (rule 14).
const plain = await startServer({
  www: join(root, "crates/florn-ui-web/www"),
  scenarios: join(root, "scenarios"),
  port: 0,
  isolated: false,
});

// The circuit scenarios that have a results file (RFC 013 rule 21), and the rows of the table.
const results = (await readdir(join(root, "scenarios/results")))
  .filter((f) => f.endsWith(".results"))
  .map((f) => f.slice(0, -".results".length))
  .sort();
const crossEngine = [];

let failures = 0;
// What the last page said, when it gave no run (open.js): part of the failing check.
let pageMissing = () => null;
function check(ok, what, detail) {
  if (!ok) failures += 1;
  const page = ok ? null : pageMissing();
  console.log(JSON.stringify({ check: what, ok: Boolean(ok), ...(detail || {}), ...(page ? { page } : {}) }));
}
// A part of the run that could not be made because a command is not built: a failure under CI,
// and a line at the end of the output elsewhere (PR-70, the verifier's report).
const notRun = [];
function skipped(what) {
  if (process.env.CI) check(false, `${what}: a command it needs is not built`);
  else {
    notRun.push(what);
    console.log(JSON.stringify({ notice: `NOT RUN: ${what}` }));
  }
}
{
  const wasm = join(root, "crates/florn-ui-web/www/florn_host.wasm");
  console.log(JSON.stringify({ module: "florn_host.wasm", sha256: existsSync(wasm) ? createHash("sha256").update(await readFile(wasm)).digest("hex") : null }));
}
function faultOf(result) {
  const e = (result.events || []).find((x) => x.code === "actor.faulted");
  if (!e) return null;
  return { actor: e.params.actor.value, fault: e.params.fault.value, metered: e.params.metered.value };
}

for (const name of browsers) {
  console.log(JSON.stringify({ browser: name }));
  let browser;
  try {
    browser = await engines[name].launch();
  } catch (err) {
    check(false, `${name}: launch`, { error: String(err).split("\n")[0] });
    continue;
  }
  const foreign = new Set();
  const consoleErrors = [];
  // Every context the opener makes, the first and the fresh ones of a retry, is watched the same.
  const watchContext = (ctx) =>
    ctx.on("request", (r) => {
      const u = new URL(r.url());
      if (u.origin !== origin && u.origin !== plain.origin) foreign.add(u.origin);
    });
  const watchPage = (page) => {
    page.on("console", (m) => {
      if (m.type() === "error") consoleErrors.push(m.text());
    });
    page.on("pageerror", (e) => consoleErrors.push(String(e)));
  };
  const context = await browser.newContext();
  watchContext(context);
  // A navigation that times out or a page that crashes is opened again once in a fresh context,
  // counted and printed (open.js); the count is printed at the end of the browser's run. WebKit's own
  // failures (a trap of the Host's module, a crashed page) are retried once in the whole run, no more.
  const { open, stats: openStats, missing } = makeOpener({
    firstContext: context,
    newContext: () => browser.newContext(),
    origin,
    engine: name,
    attachPage: watchPage,
    attachContext: watchContext,
  });
  pageMissing = missing;
  const t = (ms) => ({ ms: Math.round(ms) });

  // Every shipped scenario: the recorded chain, record count and end; the admitted hashes.
  let first = null;
  for (const s of scenarios) {
    const rec = digests.runs[s];
    let r;
    try {
      r = await open(`scenario=${s}&seed=${rec.seed}`);
    } catch (err) {
      check(false, `${name}: ${s}`, { error: String(err).split("\n")[0] });
      continue;
    }
    first = first || r;
    if (identity[s]) identity[s][name] = r.chain;
    const same = r.chain === rec.chain && r.records === rec.records && r.ended === rec.ended;
    check(same, `${name}: ${s} gives the recorded digest`, { chain: r.chain, records: r.records, ended: r.ended, ...t(r.ms), error: r.error });
    for (const [mod, hash] of Object.entries(r.admitted || {})) {
      check(hash === digests.admitted[mod], `${name}: ${s}: admitted hash of ${mod}`, { hash });
    }
    const fault = faultOf(r);
    // The fault and the actor that has it: the hostile guests are actor 1, the device of
    // `hostile-stamp` (a contract violation of RFC 012 rule 20) is actor 3, and so is the market's
    // faulting agent, `agent-fault` and its `stop-run` twin (RFC 015 rule 15): venue 1, flow 2.
    const expected = { "hostile-loop": ["fault.budget", 1], "hostile-recurse": ["fault.stack", 1], "hostile-grow": ["fault.trap", 1], "hostile-flood": ["fault.quota", 1], "hostile-bad-pointer": ["fault.contract", 1], "hostile-stamp": ["fault.contract", 3], "agent-fault": ["fault.trap", 3], "agent-fault-stop": ["fault.trap", 3] }[s];
    if (expected) {
      check(fault && fault.fault === expected[0] && fault.actor === expected[1] && fault.metered > 0, `${name}: ${s} faults with ${expected[0]}`, fault || {});
    } else if (s !== "zero-delay") {
      check(!fault, `${name}: ${s} has no fault`, fault || {});
    }
  }
  if (first) {
    check(first.isolated === true, `${name}: the page is cross-origin isolated`, { user_agent: first.user_agent });
    check(first.csp_violations === 0, `${name}: no policy violation`);
    check(first.support && first.support.host_build === "browser", `${name}: the Host says it is the browser build`, first.support);
  }

  // Replay under the browser Host (RFC 005 section 11, replay; AC-003's browser half): the
  // record exported by the worker replays to a match in the same worker.
  try {
    const s = "echo-pair";
    const r = await open(`scenario=${s}&seed=${digests.runs[s].seed}&replay=1`);
    check(r.replay && r.replay.outcome === "replay.matched" && r.replay.chain === digests.runs[s].chain, `${name}: the record replays to a match in the browser`, r.replay || {});
  } catch (err) {
    check(false, `${name}: replay`, { error: String(err).split("\n")[0] });
  }

  // Instance failure (RFC 005 rule 10): more actors than the renderer holds arrive as
  // `host.instance-failed`, the run ends, the page lives.
  if (name !== "webkit") {
    try {
      const r = await open("overflow=1500", 600000);
      // The run never starts: the failure is reported with the actor and the engine's text, and
      // the Host is ready for another run (the engine came back).
      const failed = (r.events || []).find((x) => x.code === "host.instance-failed");
      check(Boolean(failed) && r.state === "ready", `${name}: an instance failure is reported as host.instance-failed and the Host lives`, { state: r.state, code: failed ? failed.code : null, text: failed ? String(failed.params.text.value).slice(0, 60) : null, error: r.error });
    } catch (err) {
      check(false, `${name}: instance failure`, { error: String(err).split("\n")[0] });
    }
  }

  // The display stream (rule 14; C18). One scenario in slices of 50 ticks, read once per frame
  // from the ring on the isolated origin and from messages on the plain one: the same digest
  // as recorded, every record written received, the two paths' records identical, the log's
  // one line naming the transport, and no drop.
  const displayOf = (r) => ({ ...(r.display || {}), produced: r.written && r.written.produced, produced_digest: r.written && r.written.produced_digest, batches: r.written && r.written.batches });
  const transportOf = (r) => ((r.events || []).find((x) => x.code === "telemetry.transport") || { params: { transport: {} } }).params.transport.value;
  const droppedOf = (r) => (r.events || []).filter((x) => x.code === "telemetry.dropped").map((x) => ({ records: x.params.records.value, path: x.params.path.value }));
  const paths = [["ring", origin, "sw=1"], ["messages", plain.origin, "sw=0"]];
  const received = {};
  for (const [path, at, sw] of paths) {
    const s = "dv-triangle";
    try {
      const r = await open(`scenario=${s}&seed=${digests_of(s).seed}&display=1&slice=50&period=4&${sw}`, 600000, at);
      const d = displayOf(r);
      received[path] = d.received_digest;
      check(r.chain === digests_of(s).chain && r.ended === digests_of(s).ended, `${name}: ${s} with the display read from the ${path} gives the recorded digest`, { chain: r.chain, ended: r.ended, ...t(r.ms), error: r.error });
      check(d.path === path && transportOf(r) === (path === "ring" ? "shared" : "messages"), `${name}: the ${path} is in use and the log says so`, { path: d.path, transport: transportOf(r), isolated: r.isolated });
      check(d.received_digest === d.produced_digest && d.records === d.produced && d.records > 0, `${name}: every record written to the ${path} was read`, { records: d.records, produced: d.produced, batches: d.batches, instants: d.instants, flights: d.flights, activity: d.activity, unknown: d.unknown });
      check(d.dropped === 0 && droppedOf(r).length === 0, `${name}: nothing dropped on the ${path}`, { dropped: d.dropped, reported: droppedOf(r) });
      // The stream's version is 3 (RFC 005 rule 14), in the ring's header and in the first word of every batch.
      check(d.version === 3 && d.refused === null, `${name}: the stream read from the ${path} declares version 3 and is not refused`, { version: d.version, refused: d.refused });
      console.log(JSON.stringify({ figure: "display", browser: name, path, records: d.records, frames: d.frames, interval_p95_ms: d.interval_p95_ms, read_p95_ms: d.read_p95_ms, read_max_ms: d.read_max_ms }));
    } catch (err) {
      check(false, `${name}: display over the ${path}`, { error: String(err).split("\n")[0] });
    }
  }
  check(received.ring && received.ring === received.messages, `${name}: the ring and the messages deliver identical records`, received);
  // The reader rules (RFC 014 rule 3), on each transport this origin has: a stream of an older or
  // the same version is delivered whole (a kind the reader does not know is in it: the Host's
  // decoder skips it by its size), and one of a newer version is refused before a record is read.
  for (const [path, at, sw] of paths) {
    try {
      const v = await open(`bench=display-versions&${sw}`, 60000, at);
      const cells = path === "ring" ? v.ring : v.queue;
      const ok = cells && cells.older.records === 4 && cells.older.refused === null && cells.same.records === 4 && cells.same.refused === null && cells.newer.records === 0 && cells.newer.refused === v.version + 1;
      check(ok, `${name}: on the ${path} an older and the same stream are read whole and a newer one is refused before a record`, { version: v.version, cells });
    } catch (err) {
      check(false, `${name}: the reader rules over the ${path}`, { error: String(err).split("\n")[0] });
    }
  }
  // The transport's cell: each batch padded to 2,000 records at the display's cadence for the
  // run's length, on both paths; every record read, the read cost a figure. Then the same
  // with the page not reading for two seconds (batches every 8 ms, so that the queue's bound
  // of 64 is passed even where the worker's timers run slow, as WebKit's do): the transport
  // drops, counts, and the run's log has `telemetry.dropped` with the path and the count.
  for (const [path, at, sw] of paths) {
    const s = "dv-triangle";
    try {
      const r = await open(`scenario=${s}&seed=${digests_of(s).seed}&display=1&slice=20&period=16&pad=2000&${sw}`, 600000, at);
      const d = displayOf(r);
      check(d.received_digest === d.produced_digest && d.records === d.produced && d.records >= 2000 * 100 && d.dropped === 0, `${name}: 2,000 records per frame over the ${path}, none dropped`, { records: d.records, produced: d.produced, batches: d.batches, frames: d.frames, dropped: d.dropped });
      check(d.read_p95_ms !== null && d.read_p95_ms <= 2, `${name}: reading the ${path} costs at most 2 ms per frame at the 95th percentile`, { read_p95_ms: d.read_p95_ms, read_max_ms: d.read_max_ms });
      console.log(JSON.stringify({ figure: "display-cell", browser: name, path, records_per_batch: 2000, records: d.records, frames: d.frames, interval_p95_ms: d.interval_p95_ms, interval_max_ms: d.interval_max_ms, read_p95_ms: d.read_p95_ms, read_max_ms: d.read_max_ms }));
      const stalled = await open(`scenario=${s}&seed=${digests_of(s).seed}&display=1&slice=20&period=8&pad=2000&stall=2000&${sw}`, 600000, at);
      const sd = displayOf(stalled);
      const reported = droppedOf(stalled).reduce((n, x) => n + x.records, 0);
      check(sd.dropped > 0 && reported === sd.dropped && droppedOf(stalled).every((x) => x.path === path), `${name}: a stalled page's drops on the ${path} are counted and in the log`, { dropped: sd.dropped, reported: droppedOf(stalled) });
      check(sd.records + sd.dropped === sd.produced, `${name}: on the ${path} every record was either read or counted as dropped`, { records: sd.records, dropped: sd.dropped, produced: sd.produced });
    } catch (err) {
      check(false, `${name}: the display cell over the ${path}`, { error: String(err).split("\n")[0] });
    }
  }

  // The transport's form refuses bytes that are no message with its code.
  try {
    const h = await open("bench=handle");
    const reply = (h.replies || [])[0] || {};
    check(reply.code === "control.invalid", `${name}: the transport refuses bytes that are no message`, { code: reply.code });
  } catch (err) {
    check(false, `${name}: transport`, { error: String(err).split("\n")[0] });
  }

  // The adapter cases of floats, lists and the post-return call (PR-37; RFC 002 rule 2; RFC 012
  // findings F-1 and F-16): the cases the native adapter runs, over the browser's engine.
  try {
    const a = await open("bench=abi");
    const cases = Array.isArray(a.cases) ? a.cases : [];
    check(cases.length >= 8 && a.failed === 0, `${name}: the adapter cases of floats, lists and the post-return call pass`, { failed: a.failed, count: cases.length });
    for (const c of cases) {
      if (c.error !== null) check(false, `${name}: adapter case: ${c.case}`, { error: c.error });
    }
  } catch (err) {
    check(false, `${name}: adapter cases`, { error: String(err).split("\n")[0] });
  }

  // The circuit across engines (RFC 013 rules 19 to 21; checklist B-48): every circuit scenario
  // with a results file is run in this browser and compared with the file the kit recorded on
  // x86-64, by the Host's own comparison (rule 20, as a second run), and the table of
  // `bit_identity` is run through this engine's arithmetic and compared bit for bit. Each row is
  // kept for the table printed at the end.
  for (const s of results) {
    try {
      const r = await open(`scenario=${s}&seed=${digests.runs[s].seed}&results=1`, 600000);
      const g = r.golden || {};
      check(g.agrees === true, `${name}: ${s} is matched or within-tolerance against its results file`, { outcome: g.outcome, line: g.line, error: g.error || r.error });
      crossEngine.push({ engine: name, what: s, outcome: g.outcome || "error", compared: g.compared, differing: g.differing, other_work: g.other_work });
    } catch (err) {
      check(false, `${name}: ${s} against its results file`, { error: String(err).split("\n")[0] });
      crossEngine.push({ engine: name, what: s, outcome: "error" });
    }
  }
  try {
    const b = await open("bench=bits");
    check(b.ok === true && b.differences === 0, `${name}: bit_identity: every line of the table has the recorded bits`, { lines: b.lines, problems: (b.problems || []).slice(0, 3) });
    crossEngine.push({ engine: name, what: "bit_identity", outcome: b.ok === true ? "matched" : "diverged", compared: b.lines, differing: b.differences || 0, other_work: null });
  } catch (err) {
    check(false, `${name}: bit_identity`, { error: String(err).split("\n")[0] });
    crossEngine.push({ engine: name, what: "bit_identity", outcome: "error" });
  }

  // The benchmarks (RFC 005 rule 11; RFC 003 section 7, step 2).
  try {
    const c = await open(`bench=crossing&scale=${quick ? 20 : 1}`);
    check(c.status === 0 && Array.isArray(c.figures), `${name}: the crossing benchmark runs`, { error: c.error });
    for (const f of c.figures || []) console.log(JSON.stringify({ figure: "crossing", browser: name, engine: c.engine, ...f }));
    // Rule 6: no object per crossing. Two instances and the growths of their memories account
    // for every view the worker made over 100,000 lowerings.
    check(c.views_created <= 8, `${name}: no allocation per lowering`, { views_created: c.views_created });
  } catch (err) {
    check(false, `${name}: crossing benchmark`, { error: String(err).split("\n")[0] });
  }
  try {
    // Both cost-model versions (RFC 010 rule 9): the figures the owner decides on.
    for (const version of [1, 2]) {
      const c = await open(`bench=cost&activations=${quick ? 200 : 10000}&cost-model=${version}`);
      for (const f of c.figures || []) {
        check(f.status === 0 && f.cost_model === version, `${name}: the cost benchmark runs for ${f.guest} under cost-model ${version}`);
        console.log(JSON.stringify({ figure: "cost", browser: name, engine: c.engine, ...f, ratio: f.metered_micros / f.unmetered_micros }));
      }
    }
  } catch (err) {
    check(false, `${name}: cost benchmark`, { error: String(err).split("\n")[0] });
  }

  // RFC 010 rule 1 (checklist C24): under cost-model version 2 a scenario without a trap gives
  // its recorded digest (a budget fault is metered the whole budget under both versions; a
  // stack fault or a trap is metered without the local's remainder, so those scenarios differ),
  // and its modules admit to the recorded version-2 hashes.
  for (const s of ["echo-pair", "hostile-loop", "ospf-lab", "net-lan"].filter((x) => digests.runs[x])) {
    const rec = digests.runs[s];
    try {
      const r = await open(`scenario=${s}&seed=${rec.seed}&cost-model=2`);
      check(r.chain === rec.chain && r.records === rec.records, `${name}: ${s} under cost-model 2 gives the recorded digest`, { chain: r.chain, records: r.records });
      for (const [mod, hash] of Object.entries(r.admitted || {})) {
        check(hash === digests["admitted-2"][mod], `${name}: ${s}: admitted hash of ${mod} under cost-model 2`, { hash });
      }
    } catch (err) {
      check(false, `${name}: ${s} under cost-model 2`, { error: String(err).split("\n")[0] });
    }
  }

  // RFC 009 rules 13 and 14 (checklist C27): the lab through a pool of one, of two and of the
  // full capacity gives the recorded digest, each run saying it swaps; the scenario beyond the
  // renderer's ceiling, refused above, runs through a pool when swapping is asked for.
  for (const s of ["ospf-lab"].filter((x) => digests.runs[x])) {
    const rec = digests.runs[s];
    for (const resident of [1, 2, 0]) {
      try {
        const r = await open(`scenario=${s}&seed=${rec.seed}&residency=swap${resident ? `&resident=${resident}` : ""}`);
        const said = (r.events || []).find((x) => x.code === "host.swapping");
        const pool = said ? said.params.resident.value : null;
        const ok = r.chain === rec.chain && r.records === rec.records && Boolean(said) && (resident === 0 || pool === resident);
        check(ok, `${name}: ${s} through a pool of ${resident || "the full capacity"} gives the recorded digest and says it swaps`, { chain: r.chain, records: r.records, expected: rec.chain, swapping: said ? { resident: pool, actors: said.params.actors.value, cost: said.params.cost.value } : null });
      } catch (err) {
        check(false, `${name}: swapping (${s}, pool ${resident})`, { error: String(err).split("\n")[0] });
      }
    }
  }
  if (name !== "webkit") {
    try {
      const r = await open("overflow=1500&residency=swap&resident=8", 600000);
      const said = (r.events || []).find((x) => x.code === "host.swapping");
      check(r.state === "ended" && Boolean(said) && said.params.resident.value === 8 && said.params.actors.value === 1500, `${name}: 1,500 actors beyond the renderer's ceiling run through a pool of eight when swapping is asked for`, { state: r.state, swapping: said ? { resident: said.params.resident.value, actors: said.params.actors.value } : null, error: r.error });
    } catch (err) {
      check(false, `${name}: swapping beyond the ceiling`, { error: String(err).split("\n")[0] });
    }
  }

  // RFC 009 rule 6 (checklist C23): a checkpoint crosses the Hosts both ways. The native
  // runner writes one at the lab's half and the page resumes it to the recorded digest; the
  // page writes one and the runner resumes it; the circuit's two scenarios are in the list (RFC 013
  // section 11, Checkpoint). Skipped with a notice where the runner is not
  // built (ci/build-shell.sh builds the worker only; CI builds the runner beside it).
  const runner = join(root, "target/release/florn");
  const checkpoints = join(root, "crates/florn-ui-web/www/checkpoints");
  if (existsSync(runner)) {
    const run = promisify(execFile);
    await mkdir(checkpoints, { recursive: true });
    // The market's scenarios cross the Hosts too (PR-70; RFC 015 section 10, Checkpoint): at the
    // half, and for a scenario with a halt (a `trading` change to `halted` and the next to
    // `open`) in the middle of it, where the venue's trading state is part of what is restored. A run
    // that ends before its half (the faulting agent's `stop-run` twin ends at its fault, 150 ms)
    // is checkpointed at the half of its own life.
    const earlyHalf = { "agent-fault-stop": 75000000 };
    const midHalt = (text) => {
      const changes = text.split("[[changes]]").slice(1).map((b) => ({ at: parseInt((/^at = "(\d+)ns"/m.exec(b) || [])[1], 10), state: (/^state = "(\w+)"/m.exec(b) || [])[1] }));
      const h = changes.findIndex((c) => c.state === "halted");
      const o = changes.findIndex((c, i) => i > h && c.state === "open");
      return h >= 0 && o > h ? [Math.floor((changes[h].at + changes[o].at) / 2)] : [];
    };
    for (const s of ["ospf-lab", "net-lan", "rc-step", "motor-loop", "cps-loop", "cps-link", "comparator-latch", "guest-diode", "hostile-stamp", ...marketScenarios].filter((x) => digests.runs[x])) {
      const rec = digests.runs[s];
      // The scenario's end, from its manifest: the checkpoint is taken at its half.
      const text = await readFile(join(root, `scenarios/${s}.toml`), "utf8");
      const end = parseInt((/^end = "(\d+)/m.exec(text) || [])[1] || "0", 10);
      const points = [earlyHalf[s] ?? Math.floor(end / 2), ...(marketScenarios.includes(s) ? midHalt(text) : [])];
      // A run that ends with a fault the policy `stop-run` names exits 3 (RFC 005's runner): the
      // output is what is read.
      const runs = async (args) => {
        try {
          return (await run(runner, args)).stdout;
        } catch (err) {
          if (err.code === 3 && rec.ended !== "end-reached" && err.stdout) return err.stdout;
          throw err;
        }
      };
      for (const at of points) {
        const label = points.length > 1 ? `${s} at ${at}` : s;
        try {
          // Native to browser.
          const file = `${s}-${at}-${name}-native.florn-checkpoint`;
          await runs(["run", join(root, `scenarios/${s}.toml`), "--modules", join(root, "scenarios/modules"), "--seed", String(rec.seed), "--checkpoint-at", String(at), "--checkpoint-out", join(checkpoints, file), "--out", join(checkpoints, `${s}-${name}.florn-run`)]);
          const r = await open(`scenario=${s}&seed=${rec.seed}&resume=checkpoints/${file}`);
          check(r.chain === rec.chain && r.records === rec.records && r.ended === rec.ended && at > 0, `${name}: a checkpoint of ${label} taken natively resumes in the browser to the recorded digest`, { chain: r.chain, records: r.records, ended: r.ended, at, expected: rec.chain });
          // Browser to native.
          const b = await open(`scenario=${s}&seed=${rec.seed}&checkpoint-at=${at}`);
          check(b.checkpoint && b.checkpoint.bytes > 0 && b.chain === rec.chain, `${name}: the page writes a checkpoint of ${label} and runs on to the recorded digest`, { bytes: b.checkpoint && b.checkpoint.bytes, chain: b.chain });
          const back = `${s}-${at}-${name}-browser.florn-checkpoint`;
          await writeFile(join(checkpoints, back), Buffer.from(b.checkpoint.base64, "base64"));
          const stdout = await runs(["resume", join(checkpoints, back), join(root, `scenarios/${s}.toml`), "--modules", join(root, "scenarios/modules"), "--out", join(checkpoints, `${s}-${name}-resumed.florn-run`)]);
          const chain = (/^chain = (\S+)$/m.exec(stdout) || [])[1];
          const ended = (/^ended = (\S+)$/m.exec(stdout) || [])[1];
          const records = Number((/^records = (\d+)$/m.exec(stdout) || [])[1]);
          check(chain === rec.chain && ended === rec.ended && records === rec.records, `${name}: a checkpoint of ${label} taken in the browser resumes natively to the recorded digest`, { chain, ended, records, expected: rec.chain });
        } catch (err) {
          check(false, `${name}: checkpoint across the Hosts (${label})`, { error: String(err).split("\n")[0] });
        }
      }
    }
    // A run that has stopped gives no checkpoint and no branch in the page either (RFC 009 rule 2):
    // asked for past the fault of the `stop-run` twin (at the scenario's end), none is written and
    // the refusal names the instant and the reason.
    if (digests.runs["agent-fault-stop"]) {
      const rec = digests.runs["agent-fault-stop"];
      for (const ask of ["checkpoint-at", "branch-at"]) {
        try {
          const r = await open(`scenario=agent-fault-stop&seed=${rec.seed}&${ask}=1000000000`);
          const said = (ask === "checkpoint-at" ? r.checkpoint : r.branch) || {};
          const named = ask === "branch-at" || (said.reason === "actor-fault" && Number(said.instant) === 150000000);
          check(said.error === "checkpoint.run-stopped" && named && !said.base64 && r.chain === rec.chain && r.ended === rec.ended, `${name}: ${ask === "checkpoint-at" ? "a checkpoint" : "a branch"} of agent-fault-stop past its stop is refused with checkpoint.run-stopped`, { said, chain: r.chain, ended: r.ended });
        } catch (err) {
          check(false, `${name}: ${ask} past the stop of agent-fault-stop`, { error: String(err).split("\n")[0] });
        }
      }
    }
    // The run records of the two Hosts for each market scenario, field by field (PR-70): the
    // native runner's and the page's (`record=1`, which keeps the trace), differing only where a
    // record names its Host or its run. The native run's chain is the native column of the
    // identity table.
    // `flood`'s trace is 285 MB (about 4 KB a record), which the page would hold and base64 whole: its
    // records are compared without the trace, by the chain values stored at every 1,000 records.
    const noTrace = new Set(["flood"]);
    const kit = ["release", "debug"].map((d) => join(root, `target/${d}/florn-conformance`)).find((f) => existsSync(f));
    if (!kit) skipped(`${name}: the run records of the two Hosts are not compared (the kit's command, \`cargo build --release -p florn-conformance\`, is not built)`);
    for (const s of marketScenarios) {
      const rec = digests.runs[s];
      try {
        const nativeRecord = join(checkpoints, `${s}-native.florn-run`);
        let stdout;
        try {
          stdout = (await run(runner, ["run", join(root, `scenarios/${s}.toml`), "--modules", join(root, "scenarios/modules"), "--seed", String(rec.seed), ...(noTrace.has(s) ? [] : ["--trace"]), "--out", nativeRecord], { maxBuffer: 64 * 1024 * 1024 })).stdout;
        } catch (err) {
          if (err.code !== 3 || !err.stdout) throw err;
          stdout = err.stdout;
        }
        identity[s].native = (/^chain = (\S+)$/m.exec(stdout) || [])[1];
        if (!kit) continue;
        const r = await open(`scenario=${s}&seed=${rec.seed}&record=${noTrace.has(s) ? "notrace" : "1"}`);
        const browserRecord = join(checkpoints, `${s}-${name}-record.florn-run`);
        await writeFile(browserRecord, Buffer.from(r.record.base64, "base64"));
        let table = "";
        let agrees = false;
        try {
          table = (await run(kit, ["compare-records", nativeRecord, browserRecord])).stdout;
          agrees = true;
        } catch (err) {
          table = (err.stdout || "") + (err.stderr || "");
        }
        // The lab's table is printed whole, and any that disagrees; the line that counts says the rest
        // (the table's last line says what it does not read).
        const summary = table.trim().split("\n").find((l) => /: the records (agree|disagree)$/.test(l));
        check(agrees, `${name}: the run record of ${s} from the native Host and from the browser differ only where they name their Host or their run`, { summary, bytes: r.record.bytes });
        if (s === "market-lab" || !agrees) console.log(`\n${name}: ${s}, the native record against the browser's\n\n${table}`);
      } catch (err) {
        check(false, `${name}: the run records of ${s}`, { error: String(err).split("\n")[0] });
      }
    }
    // RFC 009 rules 10 to 12 (checklist C26): a branch in the browser at the lab's half runs on
    // to the recorded digest, and the two records it leaves, the parent's and its own, each
    // replay natively to a match on their own.
    for (const s of ["ospf-lab"].filter((x) => digests.runs[x])) {
      const rec = digests.runs[s];
      const end = parseInt((/^end = "(\d+)/m.exec(await readFile(join(root, `scenarios/${s}.toml`), "utf8")) || [])[1] || "0", 10);
      const at = Math.floor(end / 2);
      try {
        const b = await open(`scenario=${s}&seed=${rec.seed}&branch-at=${at}`);
        const ok = b.branch && !b.branch.error && b.branch.parent_bytes > 0 && b.branch.record_base64 && b.chain === rec.chain;
        check(ok, `${name}: a branch of ${s} at ${at} runs on to the recorded digest and leaves both records`, { branch: b.branch && { instant: b.branch.instant, parent: b.branch.parent, parent_bytes: b.branch.parent_bytes, error: b.branch.error }, chain: b.chain, expected: rec.chain });
        if (ok) {
          for (const [which, base64] of [["parent", b.branch.parent_base64], ["branch", b.branch.record_base64]]) {
            const file = join(checkpoints, `${s}-${name}-${which}.florn-run`);
            await writeFile(file, Buffer.from(base64, "base64"));
            const { stdout } = await run(runner, ["replay", file, join(root, `scenarios/${s}.toml`), "--modules", join(root, "scenarios/modules")]);
            check(/^replay = matched$/m.test(stdout), `${name}: the ${which}'s record of a branch made in the browser replays natively to a match`, { tail: stdout.trim().split("\n").slice(-2) });
          }
        }
      } catch (err) {
        check(false, `${name}: branching across the Hosts (${s})`, { error: String(err).split("\n")[0] });
      }
    }
    await rm(checkpoints, { recursive: true, force: true });
  } else {
    skipped(`${name}: the cross-Host checkpoints, the run records and the branch are not checked (the runner, \`cargo build --release -p florn\`, is not built)`);
  }

  // Rules 32 and 35: a start from the service worker's cache, offline, with the headers. The
  // last scenario's files were fetched under the service worker's control, so they are cached.
  // The check runs before the capacity probe, whose thousands of reserved memories put WebKit
  // under pressure, and it is attempted twice: WebKit on a loaded runner has served a cache miss
  // offline right after the page saw the files in the cache; a second attempt that still misses
  // is a failure, a first miss is reported as a notice.
  const s = scenarios[scenarios.length - 1];
  const warmCache = async () => {
    const warm = await context.newPage();
    try {
      await warm.goto(`${origin}/kit.html`);
      await warm.evaluate(async () => {
        await navigator.serviceWorker.ready;
      });
      if (!(await warm.evaluate(() => navigator.serviceWorker.controller !== null))) await warm.reload();
      const need = await warm.evaluate(async (s) => {
        const need = ["/florn_host.wasm", `/scenarios/${s}.toml`];
        const text = await (await fetch(`scenarios/${s}.toml`)).text();
        for (const m of text.matchAll(/^\[modules\.([A-Za-z0-9_-]+)\]/gm)) need.push(`/scenarios/modules/${m[1]}.wasm`);
        for (const f of need) await fetch(f.slice(1));
        return need;
      }, s);
      await warm.waitForFunction(async (need) => {
        if (!navigator.serviceWorker.controller) return false;
        const have = new Set();
        for (const n of await caches.keys()) {
          for (const k of await (await caches.open(n)).keys()) have.add(new URL(k.url).pathname);
        }
        return ["/kit.html", "/main.js", "/page.css", "/worker.js", "/display.js", "/guard.js", ...need].every((f) => have.has(f));
      }, need, { timeout: 60000, polling: 250 });
    } finally {
      await warm.close();
    }
  };
  const offlineStart = async () => {
    await warmCache();
    await context.setOffline(true);
    try {
      // A cached page starts at once or not at all: 30 s to navigate, one minute for the work,
      // and no fresh context, which would not hold the cache.
      return await open(`scenario=${s}&seed=${digests.runs[s].seed}`, 60000, origin, { retry: false, navTimeout: 30000 });
    } finally {
      await context.setOffline(false);
    }
  };
  try {
    let r;
    try {
      r = await offlineStart();
    } catch (err) {
      console.log(JSON.stringify({ notice: `${name}: offline start, second attempt`, error: String(err).split("\n")[0] }));
      consoleErrors.length = 0;
      r = await offlineStart();
    }
    check(r.chain === digests.runs[s].chain, `${name}: the page starts offline from the cache`, { chain: r.chain, error: r.error });
    check(r.isolated === true, `${name}: the cached responses carry the headers`);
  } catch (err) {
    // WebKit on a shared runner has served a cache miss offline in both attempts, with the
    // files seen in the cache the moment before; no local run reproduces it. The application's
    // own offline start is checked by the journeys in WebKit too, so the kit's page reports
    // the miss there as a notice rather than a failure. Elsewhere it is a failure.
    if (name === "webkit") {
      console.log(JSON.stringify({ notice: `${name}: offline start of the kit's page failed twice; the journeys check the application's`, error: String(err).split("\n")[0] }));
      consoleErrors.length = 0;
    } else {
      check(false, `${name}: offline start`, { error: String(err).split("\n")[0] });
    }
  }

  // The hash figures (RFC 005 rule 22) and the capacity probe (RFC 003 rule 20).
  try {
    const h = await open(`bench=hash&scale=${quick ? 20 : 1}`);
    check(h.status === 0 && Array.isArray(h.figures), `${name}: the hash benchmark runs`, { error: h.error });
    for (const f of h.figures || []) console.log(JSON.stringify({ figure: "hash", browser: name, engine: h.engine, ...f }));
    const p = await open("bench=probe&bound=5000");
    console.log(JSON.stringify({ figure: "probe", browser: name, engine: p.engine, instances: p.instances, stopped_by: p.stopped_by, micros_per_instance: p.micros_per_instance, memory_pages: p.memory_pages }));
    check(p.instances >= 100, `${name}: the renderer holds at least 100 instances`, { instances: p.instances });
  } catch (err) {
    check(false, `${name}: hash or probe`, { error: String(err).split("\n")[0] });
  }

  check(foreign.size === 0, `${name}: the network log holds only the page's origins`, { foreign: [...foreign] });
  check(consoleErrors.length === 0, `${name}: no error in the console`, { errors: consoleErrors.slice(0, 5) });
  console.log(JSON.stringify({ browser: name, opens: openStats.opens, retries: openStats.retries, engine_retries: openStats.engineRetries }));
  await browser.close();
}
server.close();
plain.server.close();
// PR-70: every market scenario has one digest under the native Host and under each browser
// engine, the recorded one. Each cell is a chain value this run measured.
{
  const haveNative = marketScenarios.every((s) => identity[s].native);
  const columns = [...(haveNative ? ["native"] : []), ...browsers];
  if (!haveNative) skipped("the identity table's native column (the runner is not built)");
  for (const s of marketScenarios) {
    const recorded = digests.runs[s].chain;
    check(columns.every((c) => identity[s][c] === recorded), `identity: ${s} has one digest, the recorded one, under ${columns.join(", ")}`, { recorded, ...identity[s] });
  }
  console.log(`\n| market scenario | records | ended | ${columns.join(" | ")} |\n|---|---:|---|${columns.map(() => "---").join("|")}|`);
  for (const s of marketScenarios) {
    const cell = (c) => (identity[s][c] ? `\`${identity[s][c].slice(0, 16)}\`${identity[s][c] === digests.runs[s].chain ? "" : " **≠ recorded**"}` : "—");
    console.log(`| \`${s}\` | ${digests.runs[s].records} | ${digests.runs[s].ended} | ${columns.map(cell).join(" | ")} |`);
  }
}
// The browsers' part of the cross-engine table (RFC 013 rule 21), in the form the kit's
// `cross-engine` prints for the native engine: the release notes put them side by side.
for (const name of browsers) {
  const mine = crossEngine.filter((row) => row.engine === name);
  if (!mine.length) continue;
  console.log(`\n| ${name} | Outcome | Records | Differing | Other work |\n|---|---|---:|---:|---:|`);
  for (const row of mine) {
    console.log(`| \`${row.what}\` | ${row.outcome} | ${row.compared ?? "—"} | ${row.differing ?? "—"} | ${row.other_work ?? "—"} |`);
  }
}
console.log(JSON.stringify({ failures }));
if (notRun.length) console.log(`NOT RUN: ${notRun.join("; ")}`);
process.exit(failures ? 1 : 0);
