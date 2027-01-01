// The journeys of release 0.2 through the application (RFC 005 rules 38 to 41; the handoff's
// checklist C20; AC-008 to AC-011), driven as a person would drive them, in each browser:
//   J1 open a bundled lab, run it, watch the topology, the timeline and an inspector;
//   J3 take a link down during the run, see it listed with its instant, step, inspect a
//      frame, export the run record, replay it to a match;
//   J4 save the scenario, reload it, replay the saved run with its intervention: the same digest;
//   J2 author the triangle from an empty scenario with validation at the field, run it: the
//      digest the runner recorded for the shipped scenario.
// Release 0.3 (RFC 009 section 7; the handoff's checklist C28):
//   J5 import a module from a file, read both hashes, place it beside bundled routers, connect,
//      run, replay; the file is kept in this browser and exports byte for byte;
//   P1 go back past an intervention: the application says what it will discard, lists the
//      intervention as undone, re-applies it on request;
//   P2 branch from an instant: the parent named, its record kept, both records replaying natively;
//   P3 export a checkpoint, open the application again, load it, run to the lab's digest;
//   P4 a scenario beyond the browser's capacity: refused resident, run swapping, the status
//      line saying so, the digest the runner gives;
//   the installable manifest and its icons from the origin; the address after every journey.
// Then the rules of rule 41: switch the language mid-run and keep the typed text; reach the
// controls by keyboard with a bound on the presses between landmarks; start offline; and the
// measured frame budget (rule 40) and the network log of one origin (rule 34).
//
// Usage: node journeys.js --browsers chromium,firefox[,webkit] [--port N] [--only J1 [--repeat N] | --only offline]
//                         [--app PATH-TO-FLORN]
//
// `--app PATH` runs the journeys against `florn app` (PR-74a) instead of the kit's server: the runner
// built with FLORN_APP_BUNDLE (the bundle ci/bundle.sh made), started on a free port in an empty
// folder, so that what it serves is what it holds. Nothing else changes: the same journeys, the same
// digests, the same headers.
//
// `--only J1 --repeat N` runs the first journey N times and nothing else, to measure what it does
// under load; a run whose digest differs from the recorded one leaves its record in
// `j1-records/` (a CI artifact when the job fails) to be replayed natively.
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { readFile, mkdtemp, mkdir, writeFile } from "node:fs/promises";
import { existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { execFile, spawn } from "node:child_process";
import { promisify } from "node:util";
import { chromium, firefox, webkit } from "playwright";
import { startServer } from "./serve.js";

const arg = (k, d) => {
  const i = process.argv.indexOf(k);
  return i >= 0 ? process.argv[i + 1] : d;
};
const browsers = arg("--browsers", "chromium").split(",");
const only = arg("--only", null);
const repeats = parseInt(arg("--repeat", "1"), 10);
const engines = { chromium, firefox, webkit };
const root = resolve(dirname(fileURLToPath(import.meta.url)), "../..");

function parseDigests(text) {
  const d = { runs: {} };
  let table = null;
  for (const raw of text.split("\n")) {
    const line = raw.trim();
    let m;
    if ((m = /^\[runs\."([^"]+)"\]$/.exec(line))) table = d.runs[m[1]] = {};
    else if (/^\[/.test(line)) table = null;
    else if ((m = /^([\w-]+) = (.*)$/.exec(line)) && table) table[m[1]] = m[2].startsWith('"') ? m[2].slice(1, -1) : Number(m[2]);
  }
  return d;
}
const digests = parseDigests(await readFile(join(root, "scenarios/digests.toml"), "utf8"));
const triangle = digests.runs["dv-triangle"];
// The learning lab of NET-010: four OSPF routers in a ring with a chord (RFC 008 rule 21).
const LAB = "ospf-lab";
const lab = digests.runs[LAB];

// `florn app`, started as a person starts it: on a free port, in a folder with nothing in it.
async function startApp(binary) {
  const cwd = await mkdtemp(join(tmpdir(), "florn-app-cwd-"));
  const child = spawn(binary, ["app", "--port", "0"], { cwd, stdio: ["ignore", "pipe", "inherit"] });
  const origin = await new Promise((ok, no) => {
    let text = "";
    child.stdout.on("data", (d) => {
      text += d;
      const m = /http:\/\/127\.0\.0\.1:\d+/.exec(text);
      if (m) ok(m[0]);
    });
    child.on("exit", (code) => no(new Error(`florn app exited (${code}) before it said where it is: ${text}`)));
  });
  return { server: { close: () => child.kill() }, origin };
}
const app = arg("--app", null);
const { server, origin } = app
  ? await startApp(resolve(app))
  : await startServer({ www: join(root, "crates/florn-ui-web/www"), scenarios: join(root, "scenarios"), port: parseInt(arg("--port", "0"), 10) });
let failures = 0;
function check(ok, what, detail) {
  if (!ok) failures += 1;
  console.log(JSON.stringify({ check: what, ok: Boolean(ok), ...(detail || {}) }));
}
// What a run observed and is recorded, and no failure: the behaviour of a browser's test contexts that is
// not a person's (PR-55: WebKit's ephemeral contexts lose their storage when idle; its persistent profile,
// which is what a person's browser is, does not).
function observe(ok, what, detail) {
  console.log(JSON.stringify({ observation: what, ok: Boolean(ok), ...(detail || {}) }));
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const state = (page) => page.evaluate(() => window.florn && window.florn.state());
async function until(page, pred, timeout = 60000, what = "condition") {
  const t0 = Date.now();
  for (;;) {
    const s = await state(page);
    if (s && pred(s)) return s;
    if (Date.now() - t0 > timeout) {
      const brief = s && { state: s.state, instant: s.instant, records: s.records, chain: s.chain, replay: s.replay, applied: s.applied, notices: s.notices, codes: (s.codes || []).slice(-8) };
      throw new Error(`${what}: not within ${timeout} ms: ${JSON.stringify(brief)}`);
    }
    await sleep(100);
  }
}
// The model sets the run to `ended` as soon as the end is announced (a progress message or the
// `run.ended` notification) and asks for the run state, whose answer carries the digest. Until that
// answer comes the digest is pending: `chain` is null, never the one of an earlier answer. A journey
// that compares the digest waits only while it is pending (up to `timeout`); a digest that is
// present and differs fails at once, with the evidence kept.
async function endedWithChain(page, expected, timeout = 15000) {
  const t0 = Date.now();
  const first = await state(page);
  let s = first;
  while (s.chain === null && Date.now() - t0 < timeout) {
    await sleep(50);
    s = await state(page);
  }
  return { s, first, waited_ms: Date.now() - t0, pending: first.chain === null };
}
// The state of a run that may have ended, once its digest is there: the model shows the chain as
// pending (null) from the moment it sets `ended` until the run-state answer arrives (RFC 005 rule
// 37; the PR-38 follow-up), so a journey that compares a digest waits while it is. A digest that is
// present and differs is compared at once and fails at once.
async function settledState(page, timeout = 15000) {
  const t0 = Date.now();
  let s = await state(page);
  while (s.chain === null && s.state === "ended" && Date.now() - t0 < timeout) {
    await sleep(50);
    s = await state(page);
  }
  return s;
}
// Keep what a run that ended with another digest than the recorded one leaves: its state, and its
// record exported as a person would, in `j1-records/` for a native replay to its first differing
// record (`florn replay <record> scenarios/ospf-lab.toml --modules scenarios/modules`).
async function keepEvidence(page, name, rep, what) {
  const dirOut = join(dirname(fileURLToPath(import.meta.url)), "j1-records");
  await mkdir(dirOut, { recursive: true });
  const s = await state(page);
  const brief = { what, ended: s.ended, state: s.state, records: s.records, handled: s.handled, chain: s.chain, replay: s.replay, codes: (s.codes || []).slice(-8) };
  let recordFile = null;
  try {
    const [download] = await Promise.all([
      page.waitForEvent("download", { timeout: 20000 }),
      (async () => {
        await page.click("#export-record");
        await page.waitForSelector("#export-preview", { timeout: 10000 });
        await page.click("#export-confirm");
      })(),
    ]);
    recordFile = join(dirOut, `${name}-${rep}-${what}.florn-run`);
    await download.saveAs(recordFile);
  } catch (err) {
    brief.export_error = String(err).split("\n")[0];
  }
  console.log(JSON.stringify({ j1_evidence: brief, record: recordFile }));
}
// WebKit tabs through form fields only unless the person presses Option with Tab (the
// browser's own convention); the journeys press what a person would.
let tabKey = "Tab";
const violationsOf = (page) => page.evaluate(() => (window.florn && window.florn.violations) || []);
// WebKit refuses its own menu-list styling of a `<select>` under `style-src 'self'` and
// logs it as a stylesheet refusal, once per select, from `createElement` itself, with no
// sample: nothing of the application's. A diagnostic run recorded no style attribute, no
// CSSOM write and no markup injection. Those refusals are counted, not failed.
const ownRefusal = (text) => /Refused to apply a stylesheet because its hash, its nonce, or 'unsafe-inline'/.test(text);
const consoleCheck = async (page, errors, what) => {
  const ua = errors.filter(ownRefusal).length;
  const rest = errors.filter((e) => !ownRefusal(e));
  check(rest.length === 0, what, { errors: rest.slice(0, 5), browser_own_style_refusals: ua, violations: (await violationsOf(page)).slice(0, 3) });
};
async function openApp(context, query = "") {
  const page = await context.newPage({ viewport: { width: 1400, height: 900 } });
  const errors = [];
  page.on("console", (m) => {
    if (m.type() === "error") {
      const l = m.location() || {};
      errors.push(`${m.text()} (${l.url || ""}:${l.lineNumber || 0})`);
    }
  });
  page.on("pageerror", (e) => errors.push(String(e)));
  await page.goto(`${origin}/index.html${query}`);
  await page.waitForFunction(() => window.florn && window.florn.state().admitted >= 2, null, { timeout: 60000 });
  return { page, errors };
}
async function engineStops(browser, name, via = "pump") {
  // J9 (RFC 005 rule 32; PR-74c): the browser's engine stops the Host's module while a run goes on. A trap
  // is provoked without a switch in the shipped files: the worker's file is served with a wrapper over the
  // module's pump that throws a WebAssembly.RuntimeError once the page says so (the page keeps no service
  // worker in this context, so that the served file is the one the worker runs). The application says so
  // with the code of its own, in both languages, stops calling the module, disables what reaches it and
  // shows no digest after it.
  // J9b: the same, but the trap is inside a function of the Host that a guest called (the guest's imports are bound
  // to the Host's functions directly, so the trap unwinds through the guest's frames into the worker's catch, which
  // took it as the guest's fault): the Host's mark of such a function is raised when the worker's wrapper throws, so
  // the journey also holds that the Rust side raises it.
  try {
    const stopped = await browser.newContext({ serviceWorkers: "block" });
    await stopped.addInitScript(() => {
      const Real = window.Worker;
      window.Worker = function (...a) {
        const w = new Real(...a);
        window.__hostWorker = w;
        return w;
      };
    });
    let patched = 0;
    await stopped.route("**/worker.js", async (route) => {
      const response = await route.fetch();
      const original = await response.text();
      const hook = "  hostRaw = instance.exports;\n";
      if (!original.includes(hook)) throw new Error("worker.js has no line `hostRaw = instance.exports;`: the journey's wrapper has nowhere to go");
      const wrapper = via === "guest"
        ? `  hostRaw = instance.exports; self.addEventListener("message", (m) => { if (m.data && m.data.provoke) { globalThis.__armed = true; } });\n`
        : `  hostRaw = (() => { const e = instance.exports; let armed = false; self.addEventListener("message", (m) => { if (m.data && m.data.provoke) { armed = true; m.stopImmediatePropagation(); } }); return { ...e, florn_pump_bytes: (...a) => { if (armed) throw new WebAssembly.RuntimeError("Out of bounds memory access (provoked by the journey)"); return e.florn_pump_bytes(...a); } }; })();\n`;
      let body = original.replace(hook, wrapper);
      if (via === "guest") {
        // Inside a function of the Host that a guest called (its mark is raised), the engine stops the Host's module:
        // the Host's read of a guest's memory, made by the Host's `send`, throws as the engine's trap would.
        const read = "  engine_memory_read(i, addr, len, dst) {\n";
        if (!body.includes(read)) throw new Error("worker.js has no engine_memory_read: the journey's wrapper has nowhere to go");
        body = body.replace(read, read + '    if (globalThis.__armed && hostRaw.florn_host_depth() > 0) throw new WebAssembly.RuntimeError("Out of bounds memory access (provoked by the journey inside a function of the Host that a guest called)");\n');
      }
      patched += 1;
      await route.fulfill({ response, body });
    });
    const { page } = await openApp(stopped);
    await openLab(page, via === "guest" ? LAB : "motor-lab", via === "guest" ? 4 : 5);
    await page.selectOption("#speed", "1000");
    await page.click("#run");
    await until(page, (x) => x.state === "running" && x.records > 0, 30000, "the run is going");
    await page.evaluate(() => window.__hostWorker.postMessage({ type: "flushed", provoke: true }));
    await page.waitForSelector('#notices li[data-code="host.engine-trapped"]', { timeout: 20000 });
    const text = (await page.textContent('#notices li[data-code="host.engine-trapped"] .text')) || "";
    check(patched === 1 && /engine stopped the Host/.test(text) && (via === "guest" ? /provoked by the journey inside/ : /Out of bounds memory access/).test(text), `${name}: ${via === "guest" ? "J9b" : "J9"} a trap in the Host's module is said with a code of its own, with what the engine said`, { text: text.slice(0, 200), patched });
    if (via === "guest") {
      // The Host's trap under a guest's call is the Host's, not the guest's: no fault of an actor is told.
      const s = await state(page);
      const faults = (s.codes || []).filter((c) => /^fault\./.test(c));
      check(faults.length === 0, `${name}: J9b the trap inside a function the guest called is not told as the guest's fault`, { codes: s.codes });
    }
    const off = await page.evaluate(() => ({ run: document.querySelector("#run").disabled, pause: document.querySelector("#pause").disabled, step: document.querySelector("#step").disabled, reset: document.querySelector("#reset").disabled, goto: document.querySelector("#goto").disabled, inert: [...document.querySelectorAll("main.layout, .bottom, .controls")].map((e) => e.hasAttribute("inert")), status: document.querySelector("#status-state").textContent }));
    check(off.run && off.pause && off.step && off.reset && off.goto && off.inert.every(Boolean) && /engine/.test(off.status), `${name}: ${via === "guest" ? "J9b" : "J9"} every control that reaches the Host is disabled and the status line says the engine stopped it`, off);
    const before = await state(page);
    await sleep(1500);
    const after = await state(page);
    check(before.records === after.records && before.replies === after.replies && after.chain === null && after.state !== "ended", `${name}: ${via === "guest" ? "J9b" : "J9"} nothing more is shown of the run and no digest is shown`, { before: before.records, after: after.records, chain: after.chain, state: after.state });
    await page.click("#lang-ja");
    await sleep(300);
    const ja = (await page.textContent('#notices li[data-code="host.engine-trapped"] .text')) || "";
    check(/ブラウザーのエンジン/.test(ja), `${name}: ${via === "guest" ? "J9b" : "J9"} the notice is in Japanese when the language is`, { ja: ja.slice(0, 80) });
    await page.close();
    await stopped.close();
  } catch (err) {
    check(false, `${name}: ${via === "guest" ? "J9b" : "J9"}`, { error: String(err).split("\n")[0] });
  }
}

async function openLab(page, name, nodes = 4) {
  await page.click(`button.lab[data-lab="${name}"]`);
  await until(page, (s) => s.state === "ready" && s.nodes === nodes, 30000, `lab ${name} ready`);
}
async function runToEnd(page, speed = "0") {
  await page.selectOption("#speed", speed);
  await page.click("#run");
  await until(page, (s) => s.state === "ended", 120000, "run ended");
}
// Run at the lab's pace to an instant and pause there.
async function runTo(page, tick, speed = "1000") {
  await page.selectOption("#speed", speed);
  await page.click("#run");
  await until(page, (x) => x.instant >= tick || x.state === "ended", 120000, `at ${tick}`);
  await page.click("#pause");
  await until(page, (x) => x.state === "paused" || x.state === "ended", 10000, "paused");
}
// Select a connection by clicking its middle on the canvas (between its two actors).
async function selectLink(page, a, b) {
  const box = await page.locator("#topology").boundingBox();
  const pos = (await state(page)).positions;
  const [x1, y1] = pos[String(a)], [x2, y2] = pos[String(b)];
  await page.mouse.click(box.x + (x1 + x2) / 2, box.y + (y1 + y2) / 2);
  await sleep(400);
  return /Connection|接続/.test(await page.textContent("#inspector-kind"));
}
// RFC 009 rule 22 (SEC-007): the address holds the origin, the path and at most a lab's name.
function addressClean(url) {
  const u = new URL(url);
  const keys = [...u.searchParams.keys()].filter((k) => k !== "lab");
  return u.origin === origin && keys.length === 0 && u.hash === "";
}
async function offlineAfterRecords(browser, name) {
  // PR-55's first commit (PR-54's review, finding 11): the application starts offline after a person has
  // kept several records of the sizes J7 makes. In PR-54's CI runs WebKit's offline start failed once the
  // circuit's journeys had stored records of about 4 MB in other contexts; the journeys were moved and the
  // cause was not found. These two checks store three such records and then start offline: in the context
  // that visited and kept them, and in a context that visited while another kept them.
  // What the browser itself says when a page or the browser goes away under the check (PR-74's audit: in
  // run 49712224172 WebKit's page, context or browser was closed while the records were kept, and nothing said
  // why): a crash of the page, its closing, and the browser's disconnection, with the stage and the time.
  const events = [];
  const t0 = Date.now();
  browser.on("disconnected", () => events.push({ event: "browser disconnected", ms: Date.now() - t0 }));
  const keepRecord = async (ctx, setpoint) => {
    const { page } = await openApp(ctx);
    page.on("crash", () => events.push({ event: "page crashed", setpoint, ms: Date.now() - t0 }));
    page.on("close", () => events.push({ event: "page closed", setpoint, ms: Date.now() - t0 }));
    await page.click('button.lab[data-lab="motor-lab"]');
    await until(page, (x) => x.state === "ready" && x.nodes === 5, 30000, "motor-lab ready");
    await page.selectOption("#speed", "0");
    await page.fill("#goto-tick", "1900000000");
    await page.click("#goto");
    await until(page, (x) => x.instant >= 1899000000 && x.state !== "running", 120000, "at 1.9 s");
    await page.click('#actors button:has-text("sp")');
    await page.waitForSelector("#source-value", { timeout: 10000 });
    await page.fill("#source-value", `${setpoint}rad/s`);
    await page.click("#source-set");
    await until(page, (x) => x.interventions === 1, 10000, "intervention listed");
    await page.click("#run");
    await until(page, (x) => x.state === "ended", 120000, "motor-lab ended");
    await page.check("#export-payloads");
    const [download] = await Promise.all([
      page.waitForEvent("download", { timeout: 20000 }),
      (async () => {
        await page.click("#export-record");
        await page.waitForSelector("#export-preview", { timeout: 10000 });
        await page.click("#export-confirm");
      })(),
    ]);
    await download.path();
    await sleep(800);
    const files = (await state(page)).files;
    await page.close();
    return files.filter((f) => f.kind === "run-record").length;
  };
  // What the service worker's cache holds, read from a page of the origin that needs none of it.
  const cachedUrls = async (ctx) => {
    const page = await ctx.newPage();
    try {
      await page.goto(`${origin}/page.css`);
      return await page.evaluate(async () => (await Promise.all((await caches.keys()).map(async (k) => (await (await caches.open(k)).keys()).map((r) => `${k} ${new URL(r.url).pathname}`)))).flat().sort());
    } finally {
      await page.close();
    }
  };
  // What a context holds, for the record: the files of both caches and the browser's own estimate.
  const storageNote = async (ctx, when) => {
    try {
      const page = await ctx.newPage();
      try {
        await page.goto(`${origin}/page.css`);
        const n = await page.evaluate(async () => {
          const keys = await caches.keys();
          const counts = {};
          for (const k of keys) counts[k] = (await (await caches.open(k)).keys()).length;
          const e = (navigator.storage && navigator.storage.estimate && (await navigator.storage.estimate())) || {};
          return { counts, usage: e.usage, quota: e.quota };
        });
        console.log(JSON.stringify({ storage: `${name}: ${when}`, ...n }));
      } finally {
        await page.close();
      }
    } catch (err) {
      console.log(JSON.stringify({ storage: `${name}: ${when}`, error: String(err).split("\n")[0] }));
    }
  };
  const startOffline = async (ctx, what, report = check) => {
    await ctx.setOffline(true);
    try {
      const { page } = await openApp(ctx);
      await openLab(page, "motor-lab", 5);
      const s = await state(page);
      const isolated = await page.evaluate(() => self.crossOriginIsolated === true);
      report(s.offline === 1 && isolated && s.scene === "schematic", `${name}: offline start ${what}: the application starts from its cache and the circuit's lab opens`, { offline: s.offline, isolated, scene: s.scene });
      await page.close();
    } catch (err) {
      await ctx.setOffline(false);
      let held = [];
      try {
        held = await cachedUrls(ctx);
      } catch (e2) {
        held = [String(e2)];
      }
      err.message += ` | the cache holds ${held.length}: ${held.join(", ")}`;
      throw err;
    } finally {
      await ctx.setOffline(false);
    }
  };
  let stage = "";
  try {
    // One context: visited, three records kept in it, then offline.
    stage = "visit";
    const one = await browser.newContext({ acceptDownloads: true });
    const visit = await openApp(one);
    await openLab(visit.page, "motor-lab", 5);
    await until(visit.page, (x) => x.offline === 1, 30000, "the application is cached");
    await visit.page.close();
    stage = "keep";
    let kept = 0;
    for (const sp of [120, 150, 180]) kept = await keepRecord(one, sp);
    check(kept >= 3, `${name}: offline start after records: three records of the size J7 makes are kept in the context`, { kept });
    stage = "offline";
    await startOffline(one, "in the context that kept the records");
    await one.close();
  } catch (err) {
    check(false, `${name}: offline start after records, one context`, { stage, events, error: String(err).split("\n").slice(0, 8).join(" | ").slice(0, 3000) });
  }
  try {
    // Two ephemeral contexts: the first visits, the second keeps three records, then the first starts offline.
    // Observed, not checked: see `observe`, and the persistent profile below, which is checked.
    stage = "visit";
    const visiting = await browser.newContext({ acceptDownloads: true });
    const keeping = await browser.newContext({ acceptDownloads: true });
    const visit = await openApp(visiting);
    await openLab(visit.page, "motor-lab", 5);
    await until(visit.page, (x) => x.offline === 1, 30000, "the application is cached");
    await visit.page.close();
    stage = "keep";
    for (const sp of [120, 150, 180]) await keepRecord(keeping, sp);
    await keeping.close();
    stage = "offline";
    await startOffline(visiting, "in an ephemeral context that visited while another kept the records", observe);
    await visiting.close();
  } catch (err) {
    observe(false, `${name}: offline start after records, two ephemeral contexts`, { stage, error: String(err).split("\n").slice(0, 8).join(" | ").slice(0, 3000) });
  }
  // A person's browser, one profile: a visit, then records kept in other tabs of the profile, then offline.
  try {
    stage = "persistent profile";
    const profile = await mkdtemp(join(tmpdir(), "florn-profile-"));
    const persistent = await engines[name].launchPersistentContext(profile, { acceptDownloads: true });
    const visit = await openApp(persistent);
    await openLab(visit.page, "motor-lab", 5);
    await until(visit.page, (x) => x.offline === 1, 30000, "the application is cached");
    await visit.page.close();
    for (const sp of [120, 150, 180]) await keepRecord(persistent, sp);
    await startOffline(persistent, "in a persistent profile after records were kept in its other tabs");
    await persistent.close();
  } catch (err) {
    check(false, `${name}: offline start after records, a persistent profile`, { stage, error: String(err).split("\n").slice(0, 8).join(" | ").slice(0, 3000) });
  }
  // Is it the records, or the waiting? A context that visited and then did nothing for 75 seconds (PR-55:
  // WebKit lost the application's cache in a context that sat idle while another stored records; the records'
  // size never reached its quota, and the same happened with no records at all). Four ways to be idle: an
  // ephemeral context with no page, with a blank page, with a page of the application's own origin open, and
  // a persistent profile, which is what a person's browser is.
  const idleKinds = [
    ["an ephemeral context with no page open", "ephemeral", "none"],
    ["an ephemeral context with a blank page open", "ephemeral", "blank"],
    ["an ephemeral context with a page of the application's origin open", "ephemeral", "origin"],
    ["a persistent profile", "persistent", "blank"],
  ];
  for (const [label, kind, keep] of idleKinds) {
    let idle = null;
    try {
      stage = `idle, ${label}`;
      if (kind === "persistent") {
        const profile = await mkdtemp(join(tmpdir(), "florn-profile-"));
        idle = await engines[name].launchPersistentContext(profile, { acceptDownloads: true });
      } else {
        idle = await browser.newContext({ acceptDownloads: true });
      }
      const visit = await openApp(idle);
      await openLab(visit.page, "motor-lab", 5);
      await until(visit.page, (x) => x.offline === 1, 30000, "the application is cached");
      await visit.page.close();
      let open = null;
      if (keep === "blank") open = await idle.newPage();
      if (keep === "origin") {
        open = await idle.newPage();
        await open.goto(`${origin}/page.css`);
      }
      await sleep(75000);
      if (open) await open.close();
      await startOffline(idle, `after 75 seconds idle in ${label}`, kind === "persistent" ? check : observe);
    } catch (err) {
      (kind === "persistent" ? check : observe)(false, `${name}: offline start after 75 seconds idle in ${label}`, { stage, error: String(err).split("\n").slice(0, 8).join(" | ").slice(0, 3000) });
    } finally {
      if (idle) await idle.close().catch(() => {});
    }
  }
}

const runner = join(root, "target/release/florn");
const run = promisify(execFile);
const chainOf = (stdout) => (/^chain = (\S+)$/m.exec(stdout) || [])[1];

for (const name of browsers) {
  console.log(JSON.stringify({ browser: name }));
  let browser;
  try {
    browser = await engines[name].launch();
  } catch (err) {
    check(false, `${name}: launch`, { error: String(err).split("\n")[0] });
    continue;
  }
  if (only === "J9") {
    await engineStops(browser, name);
    await engineStops(browser, name, "guest");
    await browser.close();
    continue;
  }
  if (only === "offline") {
    tabKey = name === "webkit" ? "Alt+Tab" : "Tab";
    await offlineAfterRecords(browser, name);
    await browser.close();
    continue;
  }
  const context = await browser.newContext({ acceptDownloads: true });
  tabKey = name === "webkit" ? "Alt+Tab" : "Tab";
  const foreign = new Set();
  context.on("request", (r) => {
    const u = new URL(r.url());
    if (u.origin !== origin) foreign.add(u.origin);
  });
  const dir = await mkdtemp(join(tmpdir(), "florn-journeys-"));

  // J1 (AC-008): the lab runs; neighbours form and routes converge in the views.
  let recordPath = null;
  let scenarioPath = null;
  let j1chain = null;
  let pendingLooks = 0;
  for (let rep = 0; rep < (only === "J1" ? repeats : 1); rep++) {
  try {
    const { page, errors } = await openApp(context);
    await openLab(page, LAB);
    let s = await state(page);
    const storyText = await page.textContent("#lab-story");
    check(s.nodes === 4 && s.links === 5 && s.timeline >= 2 && storyText.length > 200, `${name}: J1 the lab opens with its topology, its scheduled changes and its story`, { nodes: s.nodes, links: s.links, timeline: s.timeline, story: storyText.length });
    // Before a run, each scheduled change says what it will do (RFC 015 finding C-1).
    const planned = await page.$$eval("#timeline li.row .code", (els) => els.map((e) => e.textContent.trim()));
    check(planned.length >= 2 && planned.every((t) => /link up or down|リンクのアップ・ダウン/.test(t)), `${name}: J1 the list of changes before a run names each one's kind`, { planned });
    // Slowly first (a frame's flight is a few ticks: at 100 ticks per second it crosses a
    // batch boundary and is drawn in flight), then at the lab's pace.
    await page.selectOption("#speed", "100");
    await page.click("#run");
    s = await until(page, (x) => x.state === "running" && x.instant > 10, 30000, "running");
    check(s.state === "running", `${name}: J1 the run runs at the chosen speed`, { instant: s.instant });
    // A flight of two ticks lasts 20 ms at this speed: the shell counts every flight it was
    // shown, so the check does not depend on catching one between two looks.
    s = await until(page, (x) => x.flights_seen > 0 || x.state === "ended", 20000, "a flight");
    check(s.flights_seen > 0, `${name}: J1 frames move on the topology while it runs`, { flights_seen: s.flights_seen });
    await page.selectOption("#speed", "1000");
    s = await until(page, (x) => x.routes >= 4 && x.neighbours >= 2, 60000, "routes in the timeline");
    check(s.routes >= 4 && s.neighbours >= 2, `${name}: J1 neighbours form and routes converge in the timeline`, { routes: s.routes, neighbours: s.neighbours });
    await page.click('button.actor[data-actor="1"]');
    await sleep(600);
    const reports = await page.textContent('dd[data-fact="reports"]');
    check(reports.includes("route") && reports.includes("prefix="), `${name}: J1 the inspector shows the router's routes`, { reports: reports.slice(0, 120) });
    const label = await page.getAttribute("#topology", "aria-label");
    check(label.includes("4") && label.includes("5") && (await page.textContent("#topology-description")).length > 20, `${name}: J1 the canvas has its description and the actors list is its twin`, { label });
    await until(page, (x) => x.state === "ended", 180000, "ended");
    const settled = await endedWithChain(page, lab.chain);
    s = settled.s;
    j1chain = s.chain;
    if (settled.pending) pendingLooks += 1;
    check(s.chain === lab.chain, `${name}: J1 the lab's run has the recorded digest`, { chain: s.chain, expected: lab.chain, records: s.records, ended: s.ended, pending_first_look: settled.pending, waited_ms: settled.waited_ms });
    if (s.chain !== lab.chain) await keepEvidence(page, name, rep, "differs");
    check(addressClean(page.url()), `${name}: J1 the address holds nothing but the origin and the path (RFC 009 rule 22)`, { url: page.url() });
    await consoleCheck(page, errors, `${name}: J1 no error of the application in the console`);
    await page.close();
  } catch (err) {
    check(false, `${name}: J1`, { error: String(err).split("\n")[0] });
  }
  }
  if (only === "J1") {
    console.log(JSON.stringify({ j1_runs: repeats, pending_first_looks: pendingLooks }));
    await browser.close();
    continue;
  }

  // J3 (AC-009): a link taken down during the run; stepping; a frame inspected; export; replay.
  try {
    const { page, errors } = await openApp(context);
    await openLab(page, LAB);
    await page.selectOption("#speed", "1000");
    await page.click("#run");
    await until(page, (x) => x.instant >= 600, 30000, "at 600");
    await page.click("#pause");
    await until(page, (x) => x.state === "paused", 10000, "paused");
    // Select the link r2-r3 from the timeline's scheduled change target? Select by the canvas's twin: the connection inspector through hit testing is the canvas's; the keyboard path is the actors list. The link is selected by clicking its middle on the canvas.
    // The link r2-r3 is where a person sees it: between the two nodes on the canvas.
    const box = await page.locator("#topology").boundingBox();
    const pos = (await state(page)).positions;
    const [x2, y2] = pos["2"], [x3, y3] = pos["3"];
    await page.mouse.click(box.x + (x2 + x3) / 2, box.y + (y2 + y3) / 2);
    await sleep(400);
    let selected = null;
    const kind = await page.textContent("#inspector-kind");
    if (/Connection|接続/.test(kind)) selected = await page.textContent('dd[data-fact="name"]');
    check(selected !== null, `${name}: J3 a link is selected on the canvas`, { selected });
    await page.click("#link-down");
    await page.click("#step");
    let s = await until(page, (x) => x.applied >= 1, 20000, "intervention applied");
    check(s.interventions === 1 && s.applied === 1 && s.links_down === 1, `${name}: J3 the intervention is listed with its instant and the link shows down`, { interventions: s.interventions, applied: s.applied, links_down: s.links_down });
    let applied = "";
    for (let i = 0; i < 30 && !/applied at tick|ティック .* に適用/.test(applied); i++) {
      applied = await page.textContent("#interventions");
      await sleep(100);
    }
    check(/applied at tick|ティック .* に適用/.test(applied), `${name}: J3 the list says where it applied`, { text: applied.slice(0, 80) });
    // Step through events: three steps advance the handled count.
    const before = (await state(page)).handled;
    for (let i = 0; i < 3; i++) await page.click("#step");
    s = await until(page, (x) => x.handled >= before + 3, 10000, "stepped");
    check(s.handled >= before + 3, `${name}: J3 stepping advances one event at a time`, { before, after: s.handled });
    // Inspect a frame: an activation of the frame class with a send, from the timeline.
    await page.click("#run");
    await until(page, (x) => x.instant >= 1200, 60000, "at 1200");
    await page.click("#pause");
    await until(page, (x) => x.state === "paused", 10000, "paused");
    await page.click('input.kind-filter[data-kind="activation"]');
    for (const k of ["fault", "intervention", "change", "event", "report", "notice"]) {
      const checked = await page.isChecked(`input.kind-filter[data-kind="${k}"]`);
      if (checked) await page.click(`input.kind-filter[data-kind="${k}"]`);
    }
    await page.click('input.kind-filter[data-kind="activation"]');
    await sleep(400);
    const rows = page.locator("#timeline li.row");
    const count = await rows.count();
    let decoded = "";
    for (let i = count - 1; i >= 0 && i > count - 40; i--) {
      await rows.nth(i).locator("button").first().click();
      await sleep(300);
      const kind = await page.textContent("#inspector-kind");
      if (/Message|メッセージ/.test(kind)) {
        for (let w = 0; w < 20; w++) {
          decoded = (await page.textContent('dd[data-fact="decoded"]')) || "";
          if (decoded.includes("sender=")) break;
          await sleep(100);
        }
        if (decoded.includes("sender=")) break;
      }
    }
    check(decoded.includes("sender="), `${name}: J3 a frame's bytes decode in the inspector`, { decoded: decoded.slice(0, 80) });
    // Export the run record, previewed first, then replay it.
    const [download] = await Promise.all([
      page.waitForEvent("download", { timeout: 20000 }),
      (async () => {
        await page.click("#export-record");
        await page.waitForSelector("#export-preview", { timeout: 10000 });
        await page.click("#export-confirm");
      })(),
    ]);
    recordPath = join(dir, `${name}-record.florn-run`);
    await download.saveAs(recordPath);
    check((await readFile(recordPath)).length > 100, `${name}: J3 the run record is exported after a preview`, { bytes: (await readFile(recordPath)).length });
    const [chooser] = await Promise.all([page.waitForEvent("filechooser"), page.click("#replay-record")]);
    await chooser.setFiles(recordPath);
    s = await until(page, (x) => x.state === "paused" && x.interventions === 0, 20000, "replay started");
    await page.click("#run");
    // The verdict arrives with the end; the chain the state shows settles a message later.
    s = await until(page, (x) => x.state === "ended" && x.replay, 120000, "replay ended");
    await sleep(500);
    s = await settledState(page);
    check(s.replay === "replay.matched" && s.applied === 1, `${name}: J3 the replay matches at every stored point and applies the intervention`, { replay: s.replay, applied: s.applied });
    // J4 (AC-010): save the scenario; reload it; replay the saved run: the same digest.
    const [save] = await Promise.all([page.waitForEvent("download", { timeout: 20000 }), page.click("#save-scenario")]);
    scenarioPath = join(dir, `${name}-scenario.toml`);
    await save.saveAs(scenarioPath);
    const j3chain = s.chain;
    const [chooser2] = await Promise.all([page.waitForEvent("filechooser"), page.click("#open-scenario")]);
    await chooser2.setFiles(scenarioPath);
    await until(page, (x) => x.state === "ready" && x.nodes === 4, 20000, "scenario reloaded");
    const [chooser3] = await Promise.all([page.waitForEvent("filechooser"), page.click("#replay-record")]);
    await chooser3.setFiles(recordPath);
    await until(page, (x) => x.state === "paused", 20000, "replay of the saved run started");
    await page.click("#run");
    s = await until(page, (x) => x.state === "ended" && x.replay, 120000, "replay ended");
    await sleep(500);
    s = await settledState(page);
    check(s.replay === "replay.matched" && s.chain === j3chain, `${name}: J4 the saved scenario reloads and replays the saved run with its intervention to the same digest`, { chain: s.chain, replay: s.replay, expected: j3chain });
    check(addressClean(page.url()), `${name}: J3/J4 the address holds nothing but the origin and the path (RFC 009 rule 22)`, { url: page.url() });
    await consoleCheck(page, errors, `${name}: J3/J4 no error of the application in the console`);
    await page.close();
  } catch (err) {
    check(false, `${name}: J3/J4`, { error: String(err).split("\n")[0] });
  }

  // J2 (AC-011): the triangle authored from an empty scenario, validation at the field, run.
  try {
    const { page, errors } = await openApp(context);
    await page.click("#authoring-title");
    await page.click("#new-draft");
    // RFC 006 C15: text typed into the scenario is rendered as text, never as markup or script.
    const markup = "<b>bold</b><script>alert(1)</script>";
    await page.fill("#draft-name", markup);
    await page.press("#draft-name", "Tab");
    await page.fill("#draft-end", "3000ns");
    await page.press("#draft-end", "Tab");
    await page.fill("#place-ports", "2");
    await page.click('button.place[data-module="distance-vector"]');
    await page.click("#apply-draft");
    await sleep(400);
    const shownName = await page.textContent("#scenario-name");
    const markupNodes = await page.locator("#scenario-name b, #scenario-name script, header b, header script").count();
    const violationsBefore = (await state(page)).violations;
    check(shownName === markup && markupNodes === 0, `${name}: J2 a scenario named with markup renders as text (RFC 006 C15)`, { shown: shownName, nodes: markupNodes, violations: violationsBefore });
    await page.click("#new-draft");
    await page.fill("#draft-name", "triangle");
    await page.press("#draft-name", "Tab");
    await page.fill("#draft-end", "3000");
    await page.press("#draft-end", "Tab");
    await sleep(300);
    let problems = await page.textContent("#draft-problems");
    const fieldError = await page.locator("#draft-end ~ ul.messages li").count();
    check(fieldError >= 1 && /^[1-9]/.test(problems.trim()), `${name}: J2 a bare number for the end is refused at the field`, { problems: problems.slice(0, 60) });
    await page.fill("#draft-end", "3000ns");
    await page.press("#draft-end", "Tab");
    await page.fill("#place-ports", "2");
    for (let i = 0; i < 3; i++) await page.click('button.place[data-module="distance-vector"]');
    await sleep(200);
    for (const id of [1, 2, 3]) {
      // The options appear as the placed actors reach the draft; WebKit has selected before
      // they did and waited for nothing.
      await page.waitForSelector(`#attr-target option[value="${id}"]`, { state: "attached" });
      await page.selectOption("#attr-target", String(id));
      await page.fill("#attr-key", "period");
      await page.fill("#attr-value", "100ns");
      await page.click("#attr-set");
    }
    const pairs = [["1.0", "2.0"], ["2.1", "3.0"], ["3.1", "1.1"]];
    for (const [a, b] of pairs) {
      await page.waitForSelector(`#connect-from option[value="${a}"]`, { state: "attached" });
      await page.waitForSelector(`#connect-to option[value="${b}"]`, { state: "attached" });
      await page.selectOption("#connect-from", a);
      await page.selectOption("#connect-to", b);
      await page.click("#connect");
    }
    await sleep(200);
    for (const id of [1000, 1001, 1002]) {
      await page.selectOption("#attr-target", String(id));
      await page.fill("#attr-key", "delay");
      await page.fill("#attr-value", "2ns");
      await page.click("#attr-set");
    }
    await page.selectOption("#attr-target", "1000");
    await page.fill("#attr-key", "loss");
    await page.fill("#attr-value", "0.0");
    await page.click("#attr-set");
    // A wrong dimension is refused by the Host, at the field.
    await page.selectOption("#attr-target", "1001");
    await page.fill("#attr-key", "delay");
    await page.fill("#attr-value", "2kg");
    await page.click("#attr-set");
    await page.click("#apply-draft");
    let s = await until(page, (x) => x.draft_errors > 0, 20000, "the Host refused");
    let atField = 0;
    for (let i = 0; i < 30 && atField === 0; i++) {
      atField = await page.locator('li.draft-connection[data-connection="1001"] ul.messages li').count();
      if (atField === 0) await sleep(100);
    }
    check(s.state === "invalid" && atField >= 1, `${name}: J2 the Host's refusal is shown at the field and the scenario cannot run`, { state: s.state, errors: s.draft_errors });
    await page.selectOption("#attr-target", "1001");
    await page.fill("#attr-key", "delay");
    await page.fill("#attr-value", "2ns");
    await page.click("#attr-set");
    for (const [at, value] of [["1000ns", "false"], ["2000ns", "true"]]) {
      await page.fill("#change-at", at);
      await page.selectOption("#change-target", "1000");
      await page.fill("#change-key", "enabled");
      await page.fill("#change-value", value);
      await page.click("#schedule");
    }
    await page.click("#apply-draft");
    s = await until(page, (x) => x.state === "ready" && x.nodes === 3, 20000, "the draft loaded");
    await runToEnd(page);
    s = await settledState(page);
    check(s.chain === triangle.chain, `${name}: J2 the authored scenario runs to the digest the runner recorded`, { chain: s.chain, expected: triangle.chain });
    check(addressClean(page.url()), `${name}: J2 the address holds nothing but the origin and the path (RFC 009 rule 22)`, { url: page.url() });
    await consoleCheck(page, errors, `${name}: J2 no error of the application in the console`);
    await page.close();
  } catch (err) {
    check(false, `${name}: J2`, { error: String(err).split("\n")[0] });
  }

  // J5 (RFC 009 rule 17): a module imported from a file is admitted with both hashes shown,
  // kept in this browser, placed from the palette beside two routers, connected, run to the
  // triangle's recorded digest, replayed; its export is byte for byte the imported file.
  try {
    const { page, errors } = await openApp(context);
    const modulePath = join(root, "scenarios/modules/distance_vector.wasm");
    const moduleBytes = await readFile(modulePath);
    const [chooser] = await Promise.all([page.waitForEvent("filechooser"), page.click("#import-module")]);
    await chooser.setFiles(modulePath);
    let s = await until(page, (x) => x.files.some((f) => f.kind === "module"), 20000, "the module kept");
    const hashes = await page.textContent('#palette li[data-module="distance-vector"] .hash');
    const hex = hashes.match(/[0-9a-f]{64}/g) || [];
    check(hex.length === 2 && hex[0] !== hex[1], `${name}: J5 the imported module shows its source and admitted hashes before it can be placed`, { hashes: hashes.slice(0, 160) });
    const kept = s.files.find((f) => f.kind === "module");
    check(kept && kept.name === "distance_vector.wasm" && kept.bytes === moduleBytes.length && s.storage_bytes >= kept.bytes, `${name}: J5 the module is kept in this browser under Files with its name and size`, { kept, storage_bytes: s.storage_bytes });
    const note = await page.textContent("#storage-note");
    check(/kept in this browser|このブラウザー/.test(note), `${name}: J5 the Files list says the cache's size and that the file is the durable form`, { note });
    // The triangle from the palette: the imported module beside two bundled routers.
    await page.click("#authoring-title");
    await page.click("#new-draft");
    await page.fill("#draft-name", "triangle-j5");
    await page.press("#draft-name", "Tab");
    await page.fill("#draft-end", "3000ns");
    await page.press("#draft-end", "Tab");
    await page.fill("#place-ports", "2");
    for (let i = 0; i < 3; i++) await page.click('button.place[data-module="distance-vector"]');
    await sleep(200);
    for (const id of [1, 2, 3]) {
      await page.waitForSelector(`#attr-target option[value="${id}"]`, { state: "attached" });
      await page.selectOption("#attr-target", String(id));
      await page.fill("#attr-key", "period");
      await page.fill("#attr-value", "100ns");
      await page.click("#attr-set");
    }
    for (const [a, b] of [["1.0", "2.0"], ["2.1", "3.0"], ["3.1", "1.1"]]) {
      await page.waitForSelector(`#connect-from option[value="${a}"]`, { state: "attached" });
      await page.selectOption("#connect-from", a);
      await page.selectOption("#connect-to", b);
      await page.click("#connect");
    }
    await sleep(200);
    for (const id of [1000, 1001, 1002]) {
      await page.selectOption("#attr-target", String(id));
      await page.fill("#attr-key", "delay");
      await page.fill("#attr-value", "2ns");
      await page.click("#attr-set");
    }
    await page.selectOption("#attr-target", "1000");
    await page.fill("#attr-key", "loss");
    await page.fill("#attr-value", "0.0");
    await page.click("#attr-set");
    for (const [at, value] of [["1000ns", "false"], ["2000ns", "true"]]) {
      await page.fill("#change-at", at);
      await page.selectOption("#change-target", "1000");
      await page.fill("#change-key", "enabled");
      await page.fill("#change-value", value);
      await page.click("#schedule");
    }
    await page.click("#apply-draft");
    await until(page, (x) => x.state === "ready" && x.nodes === 3, 20000, "the draft loaded");
    await runToEnd(page);
    s = await settledState(page);
    check(s.chain === triangle.chain, `${name}: J5 the scenario with the imported module runs to the recorded digest`, { chain: s.chain, expected: triangle.chain });
    const [download] = await Promise.all([
      page.waitForEvent("download", { timeout: 20000 }),
      (async () => {
        await page.click("#export-record");
        await page.waitForSelector("#export-preview", { timeout: 10000 });
        await page.click("#export-confirm");
      })(),
    ]);
    const j5record = join(dir, `${name}-j5.florn-run`);
    await download.saveAs(j5record);
    const [chooser2] = await Promise.all([page.waitForEvent("filechooser"), page.click("#replay-record")]);
    await chooser2.setFiles(j5record);
    await until(page, (x) => x.state === "paused", 20000, "replay started");
    await page.click("#run");
    s = await until(page, (x) => x.state === "ended" && x.replay, 120000, "replay ended");
    await sleep(500);
    s = await settledState(page);
    check(s.replay === "replay.matched", `${name}: J5 the replay matches`, { replay: s.replay });
    // The kept module exports byte for byte; the record exported is kept too.
    const [back] = await Promise.all([page.waitForEvent("download", { timeout: 20000 }), page.click('#files li[data-kind="module"] .export-stored')]);
    const exported = await readFile(await back.path());
    check(Buffer.compare(exported, moduleBytes) === 0, `${name}: J5 the exported module's bytes equal the imported file's`, { bytes: exported.length });
    s = await state(page);
    check(s.files.some((f) => f.kind === "run-record"), `${name}: J5 the exported run record is kept under Files too`, { files: s.files.map((f) => f.kind) });
    check(addressClean(page.url()), `${name}: J5 the address holds nothing but the origin and the path (RFC 009 rule 22)`, { url: page.url() });
    await consoleCheck(page, errors, `${name}: J5 no error of the application in the console`);
    await page.close();
  } catch (err) {
    check(false, `${name}: J5`, { error: String(err).split("\n")[0] });
  }

  // P1 (RFC 009 rules 19 and 8): going back past an intervention says what it discards, lists
  // the intervention as undone, and re-applies it on request.
  try {
    const { page, errors } = await openApp(context, `?lab=${LAB}`);
    await until(page, (s) => s.state === "ready" && s.nodes === 4, 30000, "lab ready");
    await runTo(page, 2000);
    check(await selectLink(page, 3, 4), `${name}: P1 the link r3-r4 is selected`);
    await page.click("#link-down");
    await page.click("#step");
    await until(page, (x) => x.applied >= 1, 20000, "intervention applied");
    await runTo(page, 2500);
    let s = await state(page);
    const rowsBefore = s.timeline;
    await page.fill("#goto-tick", "1200");
    await page.click("#goto");
    await page.waitForSelector("#go-back", { timeout: 10000 });
    const dialog = await page.textContent("#go-back");
    s = await state(page);
    check(s.go_back === 1200 && /1,200|1200/.test(dialog) && /link/.test(dialog), `${name}: P1 before going back the application says what it will discard`, { text: dialog.slice(0, 160) });
    await page.click("#go-back-confirm");
    s = await until(page, (x) => x.state === "paused" && x.now !== null && x.now <= 1200 && x.undone === 1, 60000, "went back");
    const undoneText = await page.textContent("#undone");
    check(s.interventions === 0 && s.undone === 1 && s.timeline < rowsBefore && /2,[0-9]{3}/.test(undoneText), `${name}: P1 the timeline ends at the instant and the intervention is listed as undone with its instant`, { now: s.now, timeline: s.timeline, rows_before: rowsBefore, undone: undoneText.slice(0, 120) });
    check(s.links_down === 0, `${name}: P1 the link is up again at the earlier instant`, { links_down: s.links_down });
    // "Step to here" on an early row goes back the same way. The rows re-render a few times a
    // second (rule 39): the row read and the row clicked must be of the same rendering.
    await sleep(600);
    const firstTick = await page.locator("#timeline li.row .tick").first().textContent();
    const target = parseInt(firstTick.replace(/,/g, ""), 10) + 1;
    await page.locator("#timeline li.row .step-to").first().click();
    s = await until(page, (x) => x.state === "paused" && x.now !== null && x.now <= target, 60000, "stepped back");
    check(s.now <= target && s.undone === 1, `${name}: P1 "Step to here" moves back to the row's instant`, { now: s.now, row_tick: firstTick });
    // Nothing re-applied: the lab's digest.
    await runToEnd(page);
    s = await settledState(page);
    check(s.chain === lab.chain && s.undone === 1, `${name}: P1 the run continued to the end gives the lab's digest when nothing is re-applied`, { chain: s.chain, expected: lab.chain });
    // Back again and re-applied: a different digest, the intervention applied.
    await page.fill("#goto-tick", "1000");
    await page.click("#goto");
    await until(page, (x) => x.state === "paused" && x.now !== null && x.now <= 1000, 60000, "went back again");
    await page.click("#undone .reapply");
    await until(page, (x) => x.undone === 0 && x.interventions === 1, 10000, "re-applied");
    await runToEnd(page);
    s = await settledState(page);
    check(s.chain !== lab.chain && s.applied === 1, `${name}: P1 the re-applied intervention applies at its instant and changes the digest`, { chain: s.chain, applied: s.applied });
    check(addressClean(page.url()), `${name}: P1 the address holds the origin, the path and the lab's name only`, { url: page.url() });
    await consoleCheck(page, errors, `${name}: P1 no error of the application in the console`);
    await page.close();
  } catch (err) {
    check(false, `${name}: P1`, { error: String(err).split("\n")[0] });
  }

  // P1b (RFC 009 rules 7 and 8): an intervention applied before the instant moved to is still
  // applied there, listed once, and the run goes on as one that never moved back. The lab's run
  // keeps only its start, so the way back passes the intervention again. One page, and the run
  // compared with itself: where a pause lands, and so the intervention's instant, differs from
  // page to page.
  try {
    const { page, errors } = await openApp(context, `?lab=${LAB}`);
    await until(page, (s) => s.state === "ready" && s.nodes === 4, 30000, "lab ready");
    await runTo(page, 1000);
    await selectLink(page, 3, 4);
    await page.click("#link-down");
    await page.click("#step");
    await until(page, (x) => x.applied >= 1, 20000, "intervention applied");
    await runToEnd(page);
    const expected = (await settledState(page)).chain;
    // Back from the end to an instant after the intervention. Two links are down there: the one
    // taken down here, and the one the lab itself takes down at tick 1500.
    await page.fill("#goto-tick", "2000");
    await page.click("#goto");
    await until(page, (x) => x.state === "paused" && x.now !== null && x.now <= 2000, 60000, "went back");
    await sleep(600);
    let s = await state(page);
    check(s.go_back === null && s.interventions === 1 && s.applied === 1 && s.undone === 0 && s.links_down === 2, `${name}: P1b an intervention before the instant survives a move back: nothing asked, listed once, the link still down`, { go_back: s.go_back, interventions: s.interventions, applied: s.applied, undone: s.undone, links_down: s.links_down });
    await runToEnd(page);
    s = await settledState(page);
    check(s.chain === expected && s.chain !== lab.chain && s.interventions === 1, `${name}: P1b and the run ends as before it moved back`, { chain: s.chain, expected });
    await consoleCheck(page, errors, `${name}: P1b no error of the application in the console`);
    await page.close();
  } catch (err) {
    check(false, `${name}: P1b`, { error: String(err).split("\n")[0] });
  }

  // P2 (RFC 009 rules 10 to 12 and 19): a branch from an instant; the parent named and its
  // record kept; both records replay natively on their own.
  try {
    const { page, errors } = await openApp(context);
    await openLab(page, LAB);
    await runTo(page, 1200);
    let s = await state(page);
    const parentId = s.run_id;
    await page.click("#select-world");
    await sleep(300);
    await page.click("#branch");
    s = await until(page, (x) => x.parent && x.run_id !== parentId && x.files.some((f) => f.kind === "run-record"), 30000, "branched");
    // The panels re-render a few times a second (rule 39): the fact follows the state.
    await sleep(600);
    const parentFact = await page.textContent('dd[data-fact="parent"]');
    check(s.parent.run === parentId && parentFact.includes(parentId), `${name}: P2 the world inspector names the parent and the instant`, { parent: s.parent, fact: parentFact });
    const branchedRow = await page.locator('#timeline li.row[data-code="run.branched"]').count();
    check(branchedRow >= 1 && s.checkpoints.length === 1, `${name}: P2 the timeline marks the branch and the branch begins at its instant`, { rows: branchedRow, checkpoints: s.checkpoints });
    await runTo(page, 1300);
    check(await selectLink(page, 1, 3), `${name}: P2 the chord r1-r3 is selected`);
    await page.click("#link-down");
    await runToEnd(page);
    s = await settledState(page);
    check(s.chain !== lab.chain && s.applied === 1, `${name}: P2 the branch with the chord down ends with another digest`, { chain: s.chain });
    if (existsSync(runner)) {
      const [branchDl] = await Promise.all([
        page.waitForEvent("download", { timeout: 20000 }),
        (async () => {
          await page.click("#export-record");
          await page.waitForSelector("#export-preview", { timeout: 10000 });
          await page.click("#export-confirm");
        })(),
      ]);
      const branchPath = join(dir, `${name}-branch.florn-run`);
      await branchDl.saveAs(branchPath);
      const parentKey = s.files.find((f) => f.kind === "run-record" && f.name.startsWith(parentId)).key;
      const [parentDl] = await Promise.all([page.waitForEvent("download", { timeout: 20000 }), page.click(`#files li[data-key="${parentKey}"] .export-stored`)]);
      const parentPath = join(dir, `${name}-parent.florn-run`);
      await parentDl.saveAs(parentPath);
      for (const [which, file] of [["parent", parentPath], ["branch", branchPath]]) {
        const { stdout } = await run(runner, ["replay", file, join(root, `scenarios/${LAB}.toml`), "--modules", join(root, "scenarios/modules")]);
        check(/^replay = matched$/m.test(stdout), `${name}: P2 the ${which}'s record replays natively to a match on its own`, { tail: stdout.trim().split("\n").slice(-2) });
      }
    } else {
      console.log(JSON.stringify({ notice: `${name}: the runner is not built; P2's native replays are skipped` }));
    }
    check(addressClean(page.url()), `${name}: P2 the address holds nothing but the origin and the path`, { url: page.url() });
    await consoleCheck(page, errors, `${name}: P2 no error of the application in the console`);
    await page.close();
  } catch (err) {
    check(false, `${name}: P2`, { error: String(err).split("\n")[0] });
  }

  // P3 (RFC 009 rules 5 and 6): a checkpoint exported after a preview, the application opened
  // again, the checkpoint loaded, the run to the lab's digest; another scenario's is refused.
  try {
    const { page, errors } = await openApp(context);
    await openLab(page, LAB);
    await runTo(page, 2000);
    await page.click("#select-world");
    await sleep(300);
    await page.click("#take-checkpoint");
    let s = await until(page, (x) => x.checkpoints.length >= 2, 10000, "a checkpoint taken");
    const last = s.checkpoints.length - 1;
    const cpInstant = s.checkpoints[last];
    const [download] = await Promise.all([
      page.waitForEvent("download", { timeout: 20000 }),
      (async () => {
        await page.click(`#checkpoints li[data-index="${last}"] .export-checkpoint`);
        await page.waitForSelector("#export-preview", { timeout: 10000 });
        const preview = await page.textContent("#export-preview");
        check(/checkpoint|チェックポイント/.test(preview), `${name}: P3 the preview says what the file holds`, { preview: preview.slice(0, 120) });
        await page.click("#export-confirm");
      })(),
    ]);
    const cpPath = join(dir, `${name}-2000.florn-checkpoint`);
    await download.saveAs(cpPath);
    await page.close();
    const again = await openApp(context);
    await openLab(again.page, LAB);
    const [chooser] = await Promise.all([again.page.waitForEvent("filechooser"), again.page.click("#load-checkpoint")]);
    await chooser.setFiles(cpPath);
    s = await until(again.page, (x) => x.state === "paused" && x.now !== null && x.now >= 1500, 30000, "the checkpoint loaded");
    // The page stores the file asynchronously: the Files list gets the checkpoint a moment after the
    // run is at its instant (it failed once in Firefox with `now` and `instant` equal), so wait for it
    // and say what the list held.
    s = await until(again.page, (x) => x.files.some((f) => f.kind === "checkpoint"), 15000, "the checkpoint kept under Files").catch(() => state(again.page));
    check(s.now === cpInstant && s.files.some((f) => f.kind === "checkpoint"), `${name}: P3 the checkpoint loads at its instant and is kept under Files`, { now: s.now, instant: cpInstant, files: s.files.map((f) => `${f.kind}:${f.name}`) });
    // PR-77f: the status line stands there too, and a record of this run says that it lacks
    // the records from the start.
    // The shown instant comes with the display stream and the run's `now` with a reply: they can
    // arrive apart, so it is waited for too.
    s = await until(again.page, (x) => x.instant === cpInstant, 15000, "the checkpoint's instant shown").catch(() => state(again.page));
    // The panels re-render a few times a second (rule 39): the line follows the state.
    await sleep(600);
    const line = await again.page.textContent("#status-instant");
    check(s.instant === cpInstant && line.replace(/[^0-9×]/g, "").startsWith(`${cpInstant}×`), `${name}: P3 the status line shows the loaded checkpoint's instant`, { line, instant: cpInstant });
    await again.page.click("#export-record");
    await again.page.waitForSelector("#export-preview", { timeout: 10000 });
    const lacks = await again.page.textContent("#preview-left-out").catch(() => "");
    await again.page.click("#export-cancel");
    check(/from the start are not held|最初からのレコード/.test(lacks), `${name}: P3 the preview of the resumed run's record says it has no trace`, { lacks });
    await runToEnd(again.page);
    s = await settledState(again.page);
    check(s.chain === lab.chain, `${name}: P3 the resumed run ends with the lab's digest`, { chain: s.chain, expected: lab.chain });
    // Another scenario: refused with the field named.
    await openLab(again.page, "dv-triangle", 3);
    const [chooser2] = await Promise.all([again.page.waitForEvent("filechooser"), again.page.click("#load-checkpoint")]);
    await chooser2.setFiles(cpPath);
    await until(again.page, (x) => (x.codes || []).includes("checkpoint.mismatch"), 20000, "the mismatch said");
    await again.page.waitForSelector('li.notice[data-code="checkpoint.mismatch"]', { timeout: 10000 });
    const refusal = await again.page.textContent('li.notice[data-code="checkpoint.mismatch"]');
    check(/scenario/.test(refusal) || /シナリオ/.test(refusal), `${name}: P3 a checkpoint of another scenario is refused with the field named`, { refusal: refusal.slice(0, 120) });
    check(addressClean(again.page.url()), `${name}: P3 the address holds nothing but the origin and the path`, { url: again.page.url() });
    await consoleCheck(again.page, again.errors, `${name}: P3 no error of the application in the console`);
    await again.page.close();
  } catch (err) {
    check(false, `${name}: P3`, { error: String(err).split("\n")[0] });
  }

  // P4 (RFC 009 rules 14 and 21): a scenario of more actors than this browser's capacity is
  // refused resident with the numbers and runs swapping, the status line saying so, to the
  // digest the native runner gives.
  try {
    const { page, errors } = await openApp(context);
    const count = name === "chromium" ? 130 : 1000;
    const echoPath = join(root, "scenarios/modules/echo.wasm");
    const echo = await readFile(echoPath);
    const hash = (await import("node:crypto")).createHash("sha256").update(echo).digest("hex");
    let text = `florn = 1\nname = "many"\ndomains = ["core"]\n\n[time]\ntick = "1ns"\nend = "10ns"\n\n[order]\ntie = "by-identity"\n\n[seed]\nroot = 1\n\n[limits.default]\nmemory = "2MiB"\n\n[modules.echo]\nsha256 = "${hash}"\ncontract = "florn:core/guest@0.1.0"\n`;
    for (let id = 1; id <= count; id++) text += `\n[[actors]]\nid = ${id}\nname = "a${id}"\nkind = "module"\nmodule = "echo"\nports = []\n`;
    const manyPath = join(dir, `${name}-many.toml`);
    await writeFile(manyPath, text);
    const [c1] = await Promise.all([page.waitForEvent("filechooser"), page.click("#import-module")]);
    await c1.setFiles(echoPath);
    await until(page, (x) => x.files.some((f) => f.kind === "module"), 20000, "echo imported");
    const [c2] = await Promise.all([page.waitForEvent("filechooser"), page.click("#open-scenario")]);
    await c2.setFiles(manyPath);
    let s = await until(page, (x) => x.state === "ready" && x.nodes === count, 60000, "the scenario ready");
    await page.selectOption("#speed", "0");
    await page.click("#run");
    await page.waitForSelector('li.notice[data-code="host.capacity-exceeded"]', { timeout: 30000 });
    const refusal = await page.textContent('li.notice[data-code="host.capacity-exceeded"]');
    s = await state(page);
    check(s.state === "ready" && /\d/.test(refusal), `${name}: P4 resident, the scenario is refused with the need and the capacity`, { refusal: refusal.slice(0, 120), state: s.state });
    await page.selectOption("#residency", "swap");
    await page.click("#run");
    s = await until(page, (x) => x.state === "ended", 300000, "the swapping run ended");
    await sleep(600);
    s = await settledState(page);
    const statusSwapping = await page.textContent("#status-swapping");
    check(s.swapping && s.swapping[1] === count && s.swapping[0] < count && /swapping|スワップ/.test(statusSwapping), `${name}: P4 the run swaps and the status line says so with the counts`, { swapping: s.swapping, status: statusSwapping });
    if (existsSync(runner)) {
      const { stdout } = await run(runner, ["run", manyPath, "--module", echoPath, "--seed", "1", "--out", join(dir, `${name}-many.florn-run`)]);
      const native = chainOf(stdout);
      check(native && s.chain === native, `${name}: P4 the swapping run's digest equals the native runner's`, { chain: s.chain, native });
    }
    check(addressClean(page.url()), `${name}: P4 the address holds nothing but the origin and the path`, { url: page.url() });
    await consoleCheck(page, errors, `${name}: P4 no error of the application in the console`);
    await page.close();
  } catch (err) {
    check(false, `${name}: P4`, { error: String(err).split("\n")[0] });
  }

  // PR-52 (RFC 014 rule 15, item 1; replaces PR-33's interim refusal): the draft keeps a built-in
  // actor, its name coming with the actor summary, so a scenario with one is edited, applied and
  // saved like any other. The page says nothing was dropped, the draft applies, the scenario that
  // loads again is the one that ran before (the same digest), and Save gives a file that loads.
  try {
    const { page, errors } = await openApp(context);
    const [m1] = await Promise.all([page.waitForEvent("filechooser"), page.click("#import-module")]);
    await m1.setFiles(join(root, "scenarios/modules/net_echo.wasm"));
    await until(page, (x) => x.files.some((f) => f.kind === "module"), 20000, "net_echo imported");
    const [m2] = await Promise.all([page.waitForEvent("filechooser"), page.click("#open-scenario")]);
    await m2.setFiles(join(root, "scenarios/net-blackhole.toml"));
    await until(page, (x) => x.state === "ready" && x.nodes === 2, 30000, "net-blackhole ready");
    await page.click("#authoring-title");
    await sleep(500);
    check(((await page.textContent("#draft-dropped")) || "") === "" && ((await page.textContent("#save-dropped")) || "") === "", `${name}: PR-52 a draft of a scenario with a built-in drops nothing and says nothing of it`);
    check(!(await page.isDisabled("#apply-draft")) && !(await page.isDisabled("#save-scenario")), `${name}: PR-52 such a draft can be applied and saved`);
    const listed = (await page.textContent("#draft-actors")) || "";
    check(/network\/blackhole/.test(listed), `${name}: PR-52 the draft lists the built-in by its name`, { listed: listed.slice(0, 200) });
    await page.click("#apply-draft");
    await until(page, (x) => x.state === "ready" && x.nodes === 2, 30000, "the draft applied");
    await runToEnd(page);
    const after = await state(page);
    const recorded = digests.runs["net-blackhole"];
    check(after.state === "ended" && after.chain === recorded.chain, `${name}: PR-52 the applied draft runs to the recorded digest of the scenario it was made from`, { chain: after.chain, recorded: recorded.chain });
    const [save] = await Promise.all([page.waitForEvent("download", { timeout: 20000 }), page.click("#save-scenario")]);
    const savedPath = join(dir, `${name}-draft-saved.toml`);
    await save.saveAs(savedPath);
    const saved = await readFile(savedPath, "utf8");
    check(/kind = "builtin"\nbuiltin = "network\/blackhole"/.test(saved) && !/kind = "module"\nmodule = "blackhole"/.test(saved), `${name}: PR-52 the saved manifest writes the built-in as a built-in`, { saved: saved.slice(0, 300) });
    await page.click("#new-draft");
    await sleep(300);
    check(((await page.textContent("#draft-dropped")) || "") === "" && !(await page.isDisabled("#apply-draft")), `${name}: PR-52 a new scenario can be applied`);
    await consoleCheck(page, errors, `${name}: PR-52 no error of the application in the console`);
    await page.close();
  } catch (err) {
    check(false, `${name}: PR-52`, { error: String(err).split("\n")[0] });
  }

  // PR-53 (RFC 014 rules 6 to 10; checklist B-53): the circuit's workspace. `motor-loop` opens to the
  // schematic, whose layout is the digest the native test records; the plots have their panel, a
  // cursor that moves by sample from the keyboard and a table that reads the values; the inspectors
  // say what the domain says; the controller's and the sensor's series are toggled.
  const MOTOR_LAYOUT = "01f95e434b304179";
  const importModule = async (page, file) => {
    const before = (await state(page)).admitted;
    const [chooser] = await Promise.all([page.waitForEvent("filechooser"), page.click("#import-module")]);
    await chooser.setFiles(join(root, "scenarios/modules", file));
    await until(page, (x) => x.admitted > before, 20000, `${file} admitted`);
  };
  const openScenarioFile = async (page, path, nodes) => {
    const [chooser] = await Promise.all([page.waitForEvent("filechooser"), page.click("#open-scenario")]);
    await chooser.setFiles(path);
    await until(page, (x) => x.state === "ready" && x.nodes === nodes, 30000, `${path} ready`);
  };

  // RFC 011 rule 8 (checklist C29): the BGP lab opens from the list with its story, its peer
  // and route reports decode in the inspector, a frame decodes, and the run ends with the
  // recorded digest.
  try {
    const { page, errors } = await openApp(context);
    const bgp = digests.runs["bgp-lab"];
    await openLab(page, "bgp-lab");
    const story = await page.textContent("#lab-story");
    check(/BGP/.test(story) && story.length > 200, `${name}: the BGP lab opens with its story`, { story: story.length });
    // The work area keeps room at a short window (1280 by 720 here): the header, the timeline with the plots
    // and the notices cannot take all of it (WebKit gave the columns 16 pixels in PR-54's first CI runs, and
    // could not scroll a click's target into view).
    const area = await page.evaluate(() => { const r = document.querySelector("main.layout").getBoundingClientRect(); return { height: r.height, window: innerHeight }; });
    check(area.height >= 300, `${name}: the work area keeps its room at a short window`, area);
    await runTo(page, 300);
    await page.click('button.actor[data-actor="1"]');
    await sleep(600);
    const reports = await page.textContent('dd[data-fact="reports"]');
    check(/peer/.test(reports) && /established/.test(reports) && /route/.test(reports) && /10\.4\.0\.0\/16/.test(reports) && /local-pref=200/.test(reports), `${name}: the inspector shows r1's peer and route reports decoded`, { reports: reports.slice(0, 200) });
    let s = await state(page);
    check(s.routes >= 1 && s.timeline > 10, `${name}: the BGP lab's reports reach the timeline`, { routes: s.routes, timeline: s.timeline });
    // A frame of the lab decodes in the message inspector.
    await page.click('input.kind-filter[data-kind="activation"]');
    for (const k of ["fault", "intervention", "change", "event", "report", "notice"]) {
      if (await page.isChecked(`input.kind-filter[data-kind="${k}"]`)) await page.click(`input.kind-filter[data-kind="${k}"]`);
    }
    await page.click('input.kind-filter[data-kind="activation"]');
    await sleep(400);
    const rows = page.locator("#timeline li.row");
    const count = await rows.count();
    let decoded = "";
    for (let i = count - 1; i >= 0 && i > count - 40; i--) {
      await rows.nth(i).locator("button").first().click();
      await sleep(300);
      if (/Message|メッセージ/.test(await page.textContent("#inspector-kind"))) {
        for (let w = 0; w < 20; w++) {
          decoded = (await page.textContent('dd[data-fact="decoded"]')) || "";
          if (/type=/.test(decoded)) break;
          await sleep(100);
        }
        if (/type=/.test(decoded)) break;
      }
    }
    check(/type=(keepalive|update|open)/.test(decoded) && /sender-as=/.test(decoded), `${name}: a BGP frame decodes in the inspector`, { decoded: decoded.slice(0, 120) });
    await runToEnd(page);
    s = await settledState(page);
    check(bgp && s.chain === bgp.chain, `${name}: the BGP lab's run has the recorded digest`, { chain: s.chain, expected: bgp && bgp.chain });
    await consoleCheck(page, errors, `${name}: BGP lab no error of the application in the console`);
    await page.close();
  } catch (err) {
    check(false, `${name}: BGP lab`, { error: String(err).split("\n").slice(0, 8).join(" | ") });
  }

  // RFC 009 rule 20 (WEB-004): the web application manifest and its icons, from the origin.
  try {
    const { page } = await openApp(context);
    const href = await page.getAttribute('link[rel="manifest"]', "href");
    const manifest = await page.evaluate(async (h) => {
      const r = await fetch(h);
      return { ok: r.ok, type: r.headers.get("content-type"), body: await r.json() };
    }, href);
    const iconsOk = await page.evaluate(async (icons) => {
      const out = [];
      for (const i of icons) {
        const r = await fetch(i.src);
        out.push(r.ok && (r.headers.get("content-type") || "").startsWith("image/png"));
      }
      return out.every(Boolean);
    }, manifest.body.icons);
    const sameOrigin = new URL(manifest.body.start_url, page.url()).origin === origin && manifest.body.icons.every((i) => new URL(i.src, page.url()).origin === origin);
    check(manifest.ok && manifest.body.name === "florn" && manifest.body.display === "standalone" && manifest.body.icons.length >= 2 && iconsOk && sameOrigin, `${name}: the application is installable from its own origin: the manifest and its icons`, { type: manifest.type, icons: manifest.body.icons.length, iconsOk, sameOrigin });
    // Rule 41 on the new panels: every new string has its Japanese.
    await page.click("#lang-ja");
    await sleep(300);
    const filesTitle = await page.textContent("#files-title");
    const residency = await page.textContent('#residency option[value="swap"]');
    const loadCp = await page.textContent("#load-checkpoint");
    check(filesTitle === "このブラウザーに保持" && residency === "容量を超えた分はスワップ" && loadCp === "チェックポイントを読み込む…", `${name}: the new panels are in the chosen language`, { filesTitle, residency, loadCp });
    await page.click("#lang-en");
    await page.close();
  } catch (err) {
    check(false, `${name}: installable manifest`, { error: String(err).split("\n")[0] });
  }

  // Rule 41: the language switches mid-run without a reload and keeps the typed text; every
  // control is reached by keyboard within a bound; the frame budget is measured.
  try {
    const { page, errors } = await openApp(context);
    await openLab(page, "dv-triangle", 3);
    await page.selectOption("#speed", "100");
    await page.click("#run");
    await until(page, (x) => x.state === "running", 10000, "running");
    await page.click('button.actor[data-actor="2"]');
    await sleep(400);
    await page.fill("#actor-period", "250n");
    await page.click("#lang-ja");
    await sleep(300);
    const typed = await page.inputValue("#actor-period");
    const title = await page.textContent("#actors-title");
    const htmlLang = await page.getAttribute("html", "lang");
    check(typed === "250n" && title === "アクター" && htmlLang === "ja", `${name}: the language switches mid-run and the typed text stays`, { typed, title, htmlLang });
    const sState = await page.textContent("#status-state");
    check(sState === "実行中", `${name}: the status line is in the chosen language`, { state: sState });
    await page.click("#lang-en");
    await sleep(200);
    check((await page.textContent("#actors-title")) === "Actors" && (await page.inputValue("#actor-period")) === "250n", `${name}: and back, with the text still there`);
    // RFC 006 C12: the status line shows the version and the origin the application was loaded from.
    const about = await page.textContent("#status-about");
    const version = (about.match(/florn (\d+\.\d+\.\d+)/) || [])[1];
    check(version !== undefined && about.includes(new URL(page.url()).host), `${name}: the status line shows the version and the origin (RFC 006 C12)`, { about, version });
    await page.click("#pause");
    await until(page, (x) => x.state === "paused", 10000, "paused");
    await sleep(500);
    // Keyboard: from the first control of the page, every landmark's first control within the
    // bound (WebKit does not wrap the Tab order around the page, so the start is explicit).
    await page.focus("#run");
    const landmarks = ["#run", "#lang-en", "button.lab", "#actors button", "#authoring-title", "#topology", "#inspector-fields input, #select-world", "#timeline button"];
    const reached = { "#run": 0 };
    let presses = 0;
    for (let i = 0; i < 160 && Object.keys(reached).length < landmarks.length; i++) {
      await page.keyboard.press(tabKey);
      presses += 1;
      for (const l of landmarks) {
        if (reached[l] !== undefined) continue;
        const hit = await page.evaluate((sel) => { const a = document.activeElement; return Boolean(a && [...document.querySelectorAll(sel)].includes(a)); }, l);
        if (hit) reached[l] = presses;
      }
    }
    const max = Math.max(...Object.values(reached), 0);
    // The bound grew by the controls 0.3 added before the timeline: the residency choice, the
    // checkpoint loader, and the Files list (one stop, its row's two buttons).
    check(Object.keys(reached).length === landmarks.length && max <= 48, `${name}: every landmark's control is reached by keyboard within 48 presses`, { reached, presses });
    // Arrow keys move inside the actors list without leaving it.
    await page.focus('button.actor[data-actor="1"]');
    await page.keyboard.press("ArrowDown");
    const active = await page.evaluate(() => document.activeElement && document.activeElement.getAttribute("data-actor"));
    check(active === "2", `${name}: arrow keys move inside the list`, { active });
    // The frame budget (rule 40): the draw time the status line measures while running.
    await page.selectOption("#speed", "100");
    await page.click("#run");
    await sleep(2500);
    const f = await state(page);
    console.log(JSON.stringify({ figure: "frame", browser: name, median_ms: f.frame_median_ms, p95_ms: f.frame_p95_ms, frames: f.frames }));
    check(f.frames > 60 && f.frame_p95_ms <= 16, `${name}: the frame loop runs and drawing stays within the budget`, { p95: f.frame_p95_ms, frames: f.frames });
    await consoleCheck(page, errors, `${name}: rule 41 no error of the application in the console`);
    await page.close();
  } catch (err) {
    check(false, `${name}: rule 41`, { error: String(err).split("\n")[0] });
  }

  // Rule 35: the application starts offline from the service worker's cache, isolated, and
  // says it is available offline.
  try {
    await context.setOffline(true);
    const { page } = await openApp(context);
    await openLab(page, LAB);
    const offline = await page.textContent("#status-offline");
    const s = await state(page);
    check(s.nodes === 4 && s.offline === 1 && /offline/i.test(offline), `${name}: the application starts offline and says so`, { offline, nodes: s.nodes });
    const isolated = await page.evaluate(() => self.crossOriginIsolated === true);
    check(isolated, `${name}: the cached application is cross-origin isolated`);
    await page.close();
  } catch (err) {
    check(false, `${name}: offline start`, { error: String(err).split("\n").slice(0, 8).join(" | ") });
  } finally {
    await context.setOffline(false);
  }

  check(foreign.size === 0, `${name}: the network log holds the application's origin only`, { foreign: [...foreign] });
  // The circuit's journeys run after the offline start, in contexts of their own: what they store in this
  // browser (records of four megabytes) is no business of the service worker's cache the offline start reads.
  // A context of its own: the stored files of the journeys before are none of this one's tab order.
  const fresh = await browser.newContext({ acceptDownloads: true });
  try {
    const { page, errors } = await openApp(fresh);
    await importModule(page, "pid.wasm");
    await openScenarioFile(page, join(root, "scenarios/motor-loop.toml"), 5);
    // The page paints what the model holds a moment after the model says it is ready.
    await page.waitForSelector("#plots", { state: "visible", timeout: 10000 });
    await page.waitForFunction(() => /^Schematic/.test(document.querySelector("#topology")?.getAttribute("aria-label") || ""), null, { timeout: 10000 });
    let s = await state(page);
    check(s.scene === "schematic" && s.schematic_digest === MOTOR_LAYOUT, `${name}: PR-53 the circuit opens to the schematic, laid out as the native layout is`, { scene: s.scene, digest: s.schematic_digest });
    check(await page.isVisible("#plots") && await page.isVisible("#plots-canvas"), `${name}: PR-53 the plots panel is there for a circuit scenario`);
    const description = (await page.getAttribute("#topology", "aria-label")) || "";
    check(/Schematic: 5 actors/.test(description), `${name}: PR-53 the canvas describes the schematic in words`, { description });
    // The keyboard reaches the plots within the bound.
    await page.focus("#run");
    let presses = 0;
    for (; presses < 80; presses++) {
      await page.keyboard.press(tabKey);
      if (await page.evaluate(() => document.activeElement && document.activeElement.id === "plots-canvas")) break;
    }
    check(presses < 48, `${name}: PR-53 the plots are reached by keyboard within 48 presses of the run control`, { presses: presses + 1 });
    await runToEnd(page);
    s = await state(page);
    check(s.state === "ended" && s.plots.shown >= 1 && s.plots.rows[0].label === "m1.speed", `${name}: PR-53 the run ends with the motor's speed plotted`, { plots: s.plots && { shown: s.plots.shown, rows: s.plots.rows.map((r) => r.label) } });
    // After a run the timeline has a row for every event, and the plots are still within the bound:
    // a row and its "step to here" button are one Tab stop (PR-53's review).
    // The trace comes to the timeline in windows after the run ends: wait for the rows to be there.
    await until(page, (x) => x.timeline > 1000, 60000, "the timeline holds the run's rows");
    await page.focus("#run");
    let afterRun = 0;
    for (; afterRun < 120; afterRun++) {
      await page.keyboard.press(tabKey);
      if (await page.evaluate(() => document.activeElement && document.activeElement.id === "plots-canvas")) break;
    }
    check(afterRun < 48 && (await state(page)).timeline > 100, `${name}: PR-54 after a run of ${(await state(page)).timeline} timeline rows the plots are still reached within 48 presses`, { presses: afterRun + 1 });
    // PR-58: the list holds the last 300 rows, so after a run of more than that the window has moved
    // under the rows it had. The list still has one Tab stop (the first row), and a row that is
    // clicked is the record it showed: the row built again for its selection says what it said.
    {
      // The page paints the window a moment after the model holds the rows.
      await page.waitForFunction(() => document.querySelectorAll("#timeline li.row").length === 300, null, { timeout: 15000 }).catch(() => {});
      const stops = page.locator('#timeline li.row > button:not(.step-to)[tabindex="0"]');
      const rowsNow = await page.locator("#timeline li.row").count();
      check(rowsNow === 300 && (await stops.count()) === 1, `${name}: PR-58 a window that has filled has one Tab stop in the timeline`, { rows: rowsNow, stops: await stops.count() });
      // The window moves under the rows it has when the filter changes: the rows of the activations
      // that remain are kept, the older ones are added before them. There is one Tab stop, and it is
      // the entry that last had focus while that entry is in the window, else the first row. The last
      // row that is not an activation is given focus: it leaves the window with the filter (the first
      // row is the stop) and comes back with it (the stop is that row again).
      const other = await page.$$eval("#timeline li.row", (lis) => {
        let at = -1;
        lis.forEach((li, i) => { if (!/^activation/.test(li.querySelector(".kind").textContent)) at = i; });
        return at;
      });
      check(other >= 0, `${name}: PR-58 the timeline's window holds a row that is not an activation`, { other });
      await page.locator("#timeline li.row").nth(other).locator("button:not(.step-to)").focus();
      const stopIs = (index) => page.locator("#timeline li.row").nth(index).locator('button:not(.step-to)[tabindex="0"]').count();
      check((await stops.count()) === 1 && (await stopIs(other)) === 1, `${name}: PR-58 the row that had focus is the timeline's Tab stop`, { stops: await stops.count(), other });
      for (const [label, expectFirst] of [["after the filter keeps the activations", true], ["after the filter is lifted", false]]) {
        await page.click('input.kind-filter[data-kind="activation"]');
        await sleep(500);
        const n = await page.locator("#timeline li.row").count();
        const all = await stops.count();
        const where = await page.$$eval("#timeline li.row", (lis) => lis.map((li, i) => [i, li.querySelector('button[tabindex="0"]') !== null, li.querySelector(".kind").textContent + " " + li.querySelector(".tick").textContent]).filter((r) => r[1]));
        const ticks = await page.$$eval("#timeline li.row .tick", (els) => els.map((e) => Number(e.textContent.replace(/,/g, ""))));
        // Lifted, the row that had focus is in the window again, at the place it had.
        const right = expectFirst ? where.length === 1 && where[0][0] === 0 : where.length === 1 && /^(?!activation)/.test(where[0][2]);
        check(n > 0 && all === 1 && right && ticks.every((t, i) => i === 0 || t >= ticks[i - 1]), `${name}: PR-58 the timeline has one Tab stop, ${expectFirst ? "its first row" : "the row that had focus"}, ${label}`, { rows: n, stops: all, where });
      }
      const text = (row) => row.evaluate((li) => [".tick", ".kind", ".who", ".code", ".detail"].map((c) => li.querySelector(c).textContent).join("|"));
      // A row of an activation that sent opens the message in the inspector; one that did not is
      // marked as selected in the list. The first of the last rows that is marked is the one read.
      let shown = null;
      let marked = null;
      for (let k = 0; k < 40 && marked === null; k++) {
        const pick = page.locator("#timeline li.row").nth(299 - k);
        const before = await text(pick);
        await pick.locator("button").first().click();
        await sleep(200);
        const selected = page.locator('#timeline li.row[aria-selected="true"]');
        if ((await selected.count()) === 1) {
          shown = before;
          marked = await text(selected.first());
        }
      }
      check(marked !== null && marked === shown, `${name}: PR-58 the timeline row that is clicked is the record it showed`, { shown, marked });
    }
    // The cursor moves by one sample of the focused series, from the keyboard.
    await page.focus("#plots-canvas");
    await page.keyboard.press("End");
    let a = (await state(page)).plots;
    await page.keyboard.press("ArrowLeft");
    let b = (await state(page)).plots;
    check(a.cursor !== null && b.cursor !== null && a.cursor - b.cursor === 1000000, `${name}: PR-53 the arrow moves the cursor by one sample (1 ms) of the speed`, { end: a.cursor, back: b.cursor });
    await page.keyboard.press("Home");
    const home = (await state(page)).plots;
    check(home.cursor === 0, `${name}: PR-53 Home goes to the first sample`, { cursor: home.cursor });
    await page.keyboard.press("PageDown");
    const paged = (await state(page)).plots;
    check(paged.cursor > 0 && paged.cursor <= paged.from + paged.span, `${name}: PR-53 Page down moves by the window`, { cursor: paged.cursor, from: paged.from, span: paged.span });
    await page.keyboard.press("Escape");
    check((await state(page)).plots.cursor === null, `${name}: PR-53 Escape lets the cursor follow the run again`);
    // The table twin reads the value the model holds at the cursor.
    await page.keyboard.press("End");
    await sleep(400);
    const row = await page.evaluate(() => {
      const tr = document.querySelector("#plots-table tbody tr");
      return tr ? { series: tr.querySelector("th").textContent.trim(), value: tr.querySelector("td.value").textContent, unit: tr.children[2].textContent } : null;
    });
    const model = (await state(page)).plots.rows[0];
    check(row && row.series === "m1.speed" && Math.abs(parseFloat(row.value) - model.value) < 1e-3 && row.unit === "rad/s", `${name}: PR-53 the table beside the plots has the series, its value at the cursor and its unit`, { row, model });
    const live = (await page.textContent("#plots-live")) || "";
    check(/m1\.speed: .* rad\/s at /.test(live), `${name}: PR-53 a live region says the value at the cursor`, { live });
    // The controller's series are off until asked for, and a toggle makes a second lane.
    const before = (await state(page)).plots.shown;
    await page.check("#plots-series li:nth-child(3) input");
    await sleep(300);
    const after = (await state(page)).plots;
    check(after.shown === before + 1, `${name}: PR-53 a controller's series is added by its toggle`, { before, after: after.shown });
    // The inspectors: the motor's speed read at the last accepted step, the world's solver state.
    await page.click('#actors button:has-text("m1")');
    await page.waitForFunction(() => document.querySelector("#inspector-inspection")?.textContent.includes("rad/s"), null, { timeout: 10000 });
    const motor = (await page.textContent("#inspector-inspection")) || "";
    check(/speed/.test(motor) && /va\+/.test(motor), `${name}: PR-53 the built-in's inspector has its pin voltages and speed`, { motor: motor.slice(0, 200) });
    // A controller's inspector has its parameters and its last `control` report, decoded.
    await page.click('#actors button:has-text("pid")');
    await page.waitForFunction(() => /output/.test(document.querySelector('[data-fact="reports"]')?.textContent || ""), null, { timeout: 10000 });
    const controller = (await page.textContent('[data-fact="reports"]')) || "";
    check(/input/.test(controller) && /error/.test(controller), `${name}: PR-53 the controller's inspector has its last control report`, { controller: controller.slice(0, 200) });
    await page.click("#select-world");
    await page.waitForFunction(() => document.querySelector("#inspector-inspection")?.textContent.includes("steps"), null, { timeout: 10000 });
    const solver = (await page.textContent("#inspector-inspection")) || "";
    check(/next step proposed/.test(solver) && /Newton iterations/.test(solver) && /ticks \(\d/.test(solver), `${name}: PR-53 the world's inspector has the solver's state, a step in ticks and in seconds`, { solver: solver.slice(0, 300) });
    const stepText = (await page.textContent("#status-step")) || "";
    check(/^step \d/.test(stepText), `${name}: PR-53 the status line shows the solver's step`, { stepText });
    check(await page.evaluate(() => !document.querySelector("#inspector-nonconvergence")), `${name}: PR-53 a converging plant shows no non-convergence`);
    // The draw budget holds with the schematic and the plots drawing.
    s = await state(page);
    check(s.frame_p95_ms <= 16, `${name}: PR-53 the draw time of the schematic and the plots is within the frame`, { p95: s.frame_p95_ms });
    await consoleCheck(page, errors, `${name}: PR-53 no error of the application in the console`);
    await page.close();
  } catch (err) {
    check(false, `${name}: PR-53 the circuit's workspace`, { error: String(err).split("\n")[0] });
  }

  // PR-53: after `hostile-diverge` the world's inspector names the device and says what to change.
  try {
    const { page, errors } = await openApp(fresh);
    await importModule(page, "bad_device.wasm");
    await openScenarioFile(page, join(root, "scenarios/hostile-diverge.toml"), 4);
    await runToEnd(page);
    const s = await until(page, (x) => x.state === "ended" && x.non_convergence !== null, 20000, "non-convergence");
    await page.click("#select-world");
    await page.waitForFunction(() => document.querySelector("#inspector-nonconvergence"), null, { timeout: 10000 });
    const text = (await page.textContent("#inspector-nonconvergence")) || "";
    check(text.includes(s.non_convergence.actor) && /newton\.max-iterations/.test(text) && /gear2/.test(text) && /hold/.test(text) && /check the device model d/.test(text), `${name}: PR-53 the world's inspector names the device, the guest's model to check and the steps to take`, { text: text.slice(0, 600) });
    await page.click("#lang-ja");
    await sleep(300);
    const ja = (await page.textContent("#inspector-nonconvergence")) || "";
    check(/収束/.test(ja) && ja.includes(s.non_convergence.actor), `${name}: PR-53 the same in Japanese`, { ja: ja.slice(0, 200) });
    await page.click("#lang-en");
    await consoleCheck(page, errors, `${name}: PR-53 no error of the application in the console (hostile-diverge)`);
    await page.close();
  } catch (err) {
    check(false, `${name}: PR-53 hostile-diverge`, { error: String(err).split("\n")[0] });
  }

  // PR-53 (RFC 014 rule 10): a step of one tick makes `limited by: solver` appear, with the step beside it.
  try {
    const { page, errors } = await openApp(fresh);
    await importModule(page, "pid.wasm");
    const text = (await readFile(join(root, "scenarios/motor-loop.toml"), "utf8"))
      .replace('period = "1ms"', 'period = "100us"')
      .concat('\n[circuit]\nstep = "1ns"\ncontrol = "fixed"\n');
    const slow = join(dir, `${name}-one-tick-step.toml`);
    await writeFile(slow, text);
    await openScenarioFile(page, slow, 5);
    await page.selectOption("#speed", "100000");
    await page.click("#run");
    const s = await until(page, (x) => x.limited_by === "solver", 120000, "limited by the solver");
    await page.click("#pause");
    await sleep(500);
    const limited = (await page.textContent("#status-limited")) || "";
    const step = (await page.textContent("#status-step")) || "";
    check(/solver/.test(limited) && /step 1 ns/.test(step), `${name}: PR-53 a step of one tick shows "limited by: solver" with the step beside it`, { limited, step, step_seconds: s.step_seconds });
    await consoleCheck(page, errors, `${name}: PR-53 no error of the application in the console (one-tick step)`);
    await page.close();
  } catch (err) {
    check(false, `${name}: PR-53 limited by the solver`, { error: String(err).split("\n")[0] });
  }
  // J7 (RFC 014 rule 12; checklist B-54): open `motor-lab`, run, watch the speed settle and the
  // controller's samples step along it, see the load step and the recovery, change the set point by
  // the `source` intervention, export the run record with its payloads (the preview says so), replay
  // it to a match in the application and under the native Host; a record without payloads replays by
  // its chain alone.
  try {
    const { page, errors } = await openApp(fresh);
    let s;
    // A lab opens at its own pace (PR-56b): a network lab at the page's 1,000 ticks a second, the
    // motor lab, whose tick is a nanosecond, as fast as possible, with no choice made by a person.
    await openLab(page, "ospf-lab");
    check((await page.inputValue("#speed")) === "1000", `${name}: J7 a network lab opens at 1,000 ticks a second`, { speed: await page.inputValue("#speed") });
    await page.click('button.lab[data-lab="motor-lab"]');
    await until(page, (x) => x.state === "ready" && x.nodes === 5, 30000, "motor-lab ready");
    check((await page.inputValue("#speed")) === "0", `${name}: J7 the motor lab opens as fast as possible`, { speed: await page.inputValue("#speed") });
    // The actors list is the new lab's, not the one opened before it (a list that kept the old names
    // under the same identities would leave the learner unable to find the set point).
    const actorNames = await page.$$eval("#actors .actor .name", (els) => els.map((e) => e.textContent));
    check(actorNames.includes("sp") && actorNames.includes("pid") && actorNames.length === 5, `${name}: J7 the actors list is the motor lab's after a network lab`, { actorNames });
    await page.waitForSelector("#plots", { state: "visible", timeout: 10000 });
    const title = (await page.textContent("#lab-title")) || "";
    check(/Motor control/.test(title) && /PID/.test((await page.textContent("#lab-story")) || ""), `${name}: J7 the lab opens with its story`, { title });
    // "Go to" runs to the tick at the pace the lab opened with. It takes a number of ticks or a time
    // with its unit; a time that is not whole ticks is refused at the field and nothing moves.
    const goTo = async (text, tick) => {
      await page.fill("#goto-tick", String(text));
      await page.click("#goto");
      return until(page, (x) => x.instant >= tick - 1000000 && x.state !== "running", 120000, `at ${text}`);
    };
    await page.fill("#goto-tick", "1.5ns");
    await page.click("#goto");
    const refused = ((await page.textContent("#goto-problem")) || "").trim();
    check(refused.length > 0 && (await state(page)).state === "ready", `${name}: J7 a time that is not whole ticks is refused at the field`, { refused });
    await page.fill("#goto-tick", "1.5");
    await page.click("#goto");
    check(/unit|単位/.test(((await page.textContent("#goto-problem")) || "")), `${name}: J7 a time without a unit is refused and says so`, {});
    const speedNow = async () => (await state(page)).plots.rows.find((r) => r.label === "m1.speed").value;
    await goTo(900000000, 900000000);
    const settled = await speedNow();
    check(Math.abs(settled - 100) < 3, `${name}: J7 the speed has settled on the set point before the load step`, { settled });
    // The controller's series is off until asked for; its samples are steps held to the next.
    await page.check("#plots-series li:nth-child(3) input");
    await sleep(300);
    const before = (await state(page)).plots.rows.find((r) => r.label === "pid.output");
    check(before && before.value > 0.3 && before.value < 0.6, `${name}: J7 the controller's output is plotted beside the speed`, { before });
    await goTo("1.9s", 1900000000);
    const recovered = await speedNow();
    const after = (await state(page)).plots.rows.find((r) => r.label === "pid.output");
    check(Math.abs(recovered - 100) < 3 && after.value > before.value + 0.005, `${name}: J7 after the load step at 1 s the controller drives harder and the speed is back`, { recovered, before: before.value, after: after.value });
    // The set point is changed by an intervention on the first constant.
    await page.click('#actors button:has-text("sp")');
    await page.waitForSelector("#source-value", { timeout: 10000 });
    await page.fill("#source-value", "150rad/s");
    await page.click("#source-set");
    s = await until(page, (x) => x.interventions === 1, 10000, "the intervention is listed");
    await page.click("#run");
    s = await until(page, (x) => x.state === "ended", 120000, "motor-lab ended");
    await sleep(500);
    s = await settledState(page);
    // The run ended while the plots followed it: the window is the whole run, not its last instant.
    check(s.plots.follow && s.plots.from <= 1000000 && s.plots.from + s.plots.span >= 3000000000 && s.plots.span >= 2990000000, `${name}: J7 a run that ends shows the whole run in the plots (from its first sample, as Fit does)`, { follow: s.plots.follow, from: s.plots.from, span: s.plots.span });
    const final = await speedNow();
    check(s.applied === 1 && Math.abs(final - 150) < 4.5, `${name}: J7 the intervention is applied at an instant and the speed follows the new set point`, { applied: s.applied, final });
    // Export with the payloads, previewed first: the preview says the payload bytes are in.
    await page.check("#export-payloads");
    const [download] = await Promise.all([
      page.waitForEvent("download", { timeout: 20000 }),
      (async () => {
        await page.click("#export-record");
        await page.waitForSelector("#export-preview", { timeout: 10000 });
        const preview = (await page.textContent("#export-preview")) || "";
        check(/payload bytes included: yes/.test(preview), `${name}: J7 the preview says the payload bytes are included`, { preview: preview.slice(0, 160) });
        await page.click("#export-confirm");
      })(),
    ]);
    const labRecord = join(dir, `${name}-motor-lab.florn-run`);
    await download.saveAs(labRecord);
    const labChain = s.chain;
    // Replayed in the application: a match, with the intervention applied again.
    const [chooser] = await Promise.all([page.waitForEvent("filechooser"), page.click("#replay-record")]);
    await chooser.setFiles(labRecord);
    await until(page, (x) => x.state === "paused" && x.interventions === 0, 20000, "replay started");
    await page.click("#run");
    s = await until(page, (x) => x.state === "ended" && x.replay, 120000, "replay ended");
    await sleep(500);
    s = await settledState(page);
    check((s.replay === "replay.matched" || s.replay === "replay.within-tolerance") && s.applied === 1 && s.chain === labChain, `${name}: J7 the replay in the application reads matched, with the intervention applied again`, { replay: s.replay, applied: s.applied });
    // Replayed by the native Host: matched or within the tolerance, never diverged.
    if (existsSync(runner)) {
      const { stdout } = await run(runner, ["replay", labRecord, join(root, "scenarios/motor-lab.toml"), "--modules", join(root, "scenarios/modules")]);
      check(/^replay = (matched|within-tolerance)$/m.test(stdout), `${name}: J7 the browser's record replays under the native Host to matched or within-tolerance`, { tail: stdout.trim().split("\n").slice(-2) });
    } else {
      console.log(JSON.stringify({ notice: `${name}: the runner is not built; J7's native replay is skipped` }));
    }
    await consoleCheck(page, errors, `${name}: J7 no error of the application in the console`);
    await page.close();
  } catch (err) {
    check(false, `${name}: J7`, { error: String(err).split("\n")[0] });
  }

  // J8 (RFC 017 rule 10; checklist B-73): open `market-lab`, run, watch the price form, the ladder and
  // the two followers' profit rows, halt trading by intervention at 151 s, at which the lab's story names
  // an order on its way (the slow follower's), see it refused `halted` in the timeline, go back to 140 s,
  // re-apply both interventions at their instants, keep them as scheduled changes with no warning, save the
  // scenario, export the run with its trace and replay it, in the application and under the native Host.
  try {
    const { page, errors } = await openApp(fresh);
    let s;
    const cellText = async (sel) => ((await page.textContent(sel)) || "").replace(/\s+/g, " ").trim();
    await page.click('button.lab[data-lab="market-lab"]');
    s = await until(page, (x) => x.state === "ready" && x.market !== null, 30000, "lab market-lab ready");
    const names = await page.$$eval("#actors .actor .name", (els) => els.map((e) => e.textContent));
    check(["venue", "flow", "maker", "fast", "slow"].every((n) => names.includes(n)) && names.length === 5, `${name}: J8 the actors list is the market lab's`, { names });
    check((await page.inputValue("#speed")) === "0", `${name}: J8 the market lab opens as fast as possible`, { speed: await page.inputValue("#speed") });
    const story = (await page.textContent("#lab-story")) || "";
    const statement = /seeded model|シード付きのモデル/.test(story.split("\n")[0] || story);
    check(/A market|市場/.test((await page.textContent("#lab-title")) || "") && statement, `${name}: J8 the lab opens with its story, the first paragraph saying that the market is a model`, { story: story.slice(0, 120) });
    const goTo = async (text, tick) => {
      await page.fill("#goto-tick", String(text));
      await page.click("#goto");
      return until(page, (x) => x.instant >= tick - 1000000 && x.state !== "running", 120000, `at ${text}`);
    };
    // The lab runs at the seed its manifest declares, so that its story's numbers are the run's.
    // The price forms from the orders: the shock at 60 s moves it from about 100 CR to about 110.
    await goTo("59s", 59000000000);
    s = await state(page);
    const before = s.market.last_price;
    await goTo("65s", 65000000000);
    s = await state(page);
    check(before > 9800 && before < 10200 && s.market.last_price >= 11000 && s.market.last_price < 11200, `${name}: J8 the price forms near 100 CR and follows the shock at 60 s to about 110`, { before, after: s.market.last_price });
    check(s.market.bars >= 60 && s.market.sells > 0 && s.market.buys > 0 && s.market.agents === 3, `${name}: J8 the chart holds its bars, the ladder both sides, the profit table the three agents`, { bars: s.market.bars, sells: s.market.sells, buys: s.market.buys, agents: s.market.agents });
    // The run to its end, nothing done by hand: the recorded digest and the profit rows the story states.
    // While it advances the chart holds its latest bars (RFC 017 rule 1): the bars drawn are read
    // as it runs.
    await page.evaluate(() => {
      window.__bars = [];
      window.__sampler = setInterval(() => {
        const s = window.florn.state();
        if (s.state === "running" && s.market) window.__bars.push(s.market.shown);
      }, 20);
    });
    await runToEnd(page);
    const during = await page.evaluate(() => {
      clearInterval(window.__sampler);
      return window.__bars;
    });
    check(during.length > 0 && Math.min(...during) >= 30, `${name}: J8 while the run advances the chart draws its latest bars`, { samples: during.length, least: during.length ? Math.min(...during) : null });
    s = await settledState(page);
    const profitRows = async () => (await page.locator("#market-profit-table tr").allTextContents()).map((t) => t.replace(/\s+/g, " "));
    // The panels follow the model a moment after it is final (a frame of 250 ms).
    let rows = "";
    for (let k = 0; k < 40; k++) {
      rows = (await profitRows()).join(" | ");
      if (/629\.53 CR/.test(rows)) break;
      await sleep(100);
    }
    check(s.chain === digests.runs["market-lab"].chain && /fast.*629\.53 CR \(loss\)/.test(rows) && /slow.*667\.73 CR \(loss\)/.test(rows), `${name}: J8 the run to its end is the lab's recorded digest, the two followers 629.53 and 667.73 CR short, the faster ahead of the slower`, { chain: s.chain, expected: digests.runs["market-lab"].chain, rows: rows.slice(0, 300) });
    // Every inspector of the market says positions and profit and loss with sign and word, and
    // quantities with "lots" (RFC 017 rule 4).
    const inspected = async (actor, ready) => {
      await page.click(`#actors button:has-text("${actor}")`);
      let text = "";
      for (let k = 0; k < 40 && !ready.test(text); k++) {
        await sleep(100);
        text = ((await page.textContent("#inspector-inspection")) || "").replace(/\s+/g, " ");
      }
      return text;
    };
    // A session is selected by its line in the sessions view.
    await page.click("#market-view");
    await sleep(700);
    const chartBox = await page.locator("#topology").boundingBox();
    let found = false;
    for (let y = 0.15; y < 0.9 && !found; y += 0.05) for (let x = 0.15; x < 0.9 && !found; x += 0.02) {
      await page.mouse.click(chartBox.x + chartBox.width * x, chartBox.y + chartBox.height * y);
      found = ((await page.textContent("#inspector-kind")) || "").trim() === "Connection";
    }
    let session = "";
    for (let k = 0; k < 40 && !/profit and loss/.test(session); k++) {
      await sleep(100);
      session = ((await page.textContent("#inspector-inspection")) || "").replace(/\s+/g, " ");
    }
    check(found && /position ?[-+]?\d+ lots? \((long|short|flat)\)/.test(session) && /profit and loss ?[-+]?\d+\.\d\d CR \((gain|loss|even)\)/.test(session) && /largest order ?\d+ lots?/.test(session) && /largest position ?\d+ lots?/.test(session), `${name}: J8 a session's inspector says its position and profit and loss with sign and word, its limits in lots`, { found, text: session.slice(0, 400) });
    await page.click("#market-view");
    await sleep(300);
    const venue = await inspected("venue", /sessions/);
    check(/228 lots \(short\)/.test(venue) && /-667\.73 CR \(loss\)/.test(venue) && /last trade quantity ?\d+ lots?/.test(venue), `${name}: J8 the venue's inspector says each session's position and profit and loss with sign and word`, { text: venue.slice(0, 600) });
    const flow = await inspected("flow", /mean gap between orders/);
    const flowFields = ((await page.textContent("#inspector-fields")) || "").replace(/\s+/g, " ");
    check(/largest order size ?\d+ lots?/.test(flow) && !/mean-gap|max-offset|max-size|max-walk|market-orders-per-thousand/.test(flow + flowFields) && /mean gap between orders/.test(flowFields), `${name}: J8 the flow's inspector and its fields are labelled in words, its sizes in lots`, { text: flow.slice(0, 400), fields: flowFields.slice(0, 200) });
    // What is drawn and laid out (RFC 017 rules 6 and 7, section 3; WCAG 1.4.3 and 2.4.7).
    // The actor selected in the list is read: not white on a pale ground.
    const pressed = await page.$eval('#actors button[aria-pressed="true"]', (b) => ({ name: b.textContent.trim(), color: getComputedStyle(b).color, ground: getComputedStyle(b).backgroundColor }));
    check(pressed.color === "rgb(30, 33, 38)", `${name}: J8 the selected actor's name is in the page's ink on its pale ground`, pressed);
    // The focus ring is drawn over the chart, not beneath its drawing. The chart is reached from
    // the keyboard: Firefox draws no ring for a script's focus that follows a click.
    const keyTab = name === "webkit" ? "Alt+Tab" : "Tab";
    await page.focus("#topology");
    await page.keyboard.press(`Shift+${keyTab}`);
    await page.keyboard.press(keyTab);
    await page.keyboard.press("ArrowLeft");
    const ring = await page.$eval("#topology", (c) => ({ visible: c.matches(":focus-visible"), style: getComputedStyle(c).outlineStyle, width: getComputedStyle(c).outlineWidth, offset: getComputedStyle(c).outlineOffset }));
    check(ring.visible && ring.style === "solid" && ring.width === "3px" && ring.offset === "-3px", `${name}: J8 the chart's focus ring is drawn inside its edge`, ring);
    await page.keyboard.press("Escape");
    // At 1500 by 1000 the ladder's ten levels are all in view.
    await page.setViewportSize({ width: 1500, height: 1000 });
    await sleep(600);
    const ladder = await page.$eval("#market-ladder .market-scroll", (e) => ({ inner: e.clientHeight, whole: e.scrollHeight, rows: e.querySelectorAll("tbody tr").length }));
    check(ladder.rows >= 10 && ladder.whole <= ladder.inner, `${name}: J8 the ladder's levels are all in view at 1500 by 1000`, ladder);
    await page.setViewportSize({ width: 1400, height: 900 });
    await sleep(300);
    const refusedNow = async (pg = page) => pg.$$eval("#timeline li.row", (lis) => lis.filter((li) => li.dataset.code === "market.order-rejected").map((li) => ({ tick: Number((li.querySelector(".tick")?.textContent || "").replace(/,/g, "")), text: li.textContent.replace(/\s+/g, " ") })));
    // The rows are painted a few times a second (rule 39): read until two reads, 300 ms apart, agree.
    const refusedRows = async (pg = page) => {
      // The run's end is the last row: when it is there the rows of the whole run are.
      await pg.waitForFunction(() => document.querySelector('#timeline li.row[data-code="run.ended"]') !== null, null, { timeout: 15000 });
      let last = JSON.stringify(await refusedNow(pg));
      for (let k = 0; k < 20; k++) {
        await sleep(300);
        const next = JSON.stringify(await refusedNow(pg));
        if (next === last) break;
        last = next;
      }
      return JSON.parse(last);
    };
    let refused = await refusedRows();
    check(refused.length === 0, `${name}: J8 the lab's own halt at 120 s refuses no order at its seed, and the timeline's default holds no cancel a fill overtook`, { refused });
    // Back to the start of the halt's time, then halt by hand at 151 s, at which the slow follower's order is on its way.
    // A move back asks first when it would undo an intervention (none yet); it moves on its own otherwise.
    const goBack = async (text, tick) => {
      await page.fill("#goto-tick", String(text));
      await page.click("#goto");
      const dialog = await page.waitForSelector("#go-back", { timeout: 3000 }).catch(() => null);
      if (dialog) await page.click("#go-back-confirm");
      return until(page, (x) => x.state === "paused" && x.now !== null && x.now <= tick, 60000, `back at ${text}`);
    };
    // At 170 s the chart follows: its latest bars, at the size a person first sees them.
    await goBack("170s", 170000000000);
    await sleep(700);
    // A hollow body shows its inside and a filled one has none, by the canvas's own pixels.
    const drawn = await page.$eval("#topology", (c) => {
      const { width, height } = c;
      const data = c.getContext("2d").getImageData(0, 0, width, height).data;
      const ink = (x, y) => { const i = 4 * (y * width + x); return data[i + 3] > 200 && data[i] < 60 && data[i + 1] < 60 && data[i + 2] < 60; };
      const runs = (y) => { const out = []; for (let x = 72; x < width; x++) if (ink(x, y)) { let e = x; while (e + 1 < width && ink(e + 1, y)) e++; out.push([x, e]); x = e; } return out; };
      const hollow = new Set();
      const filled = new Set();
      for (let y = 16; y + 3 < height; y++) {
        for (const [a, b] of runs(y)) {
          if (b - a < 4 || b - a > 40) continue;
          // Filled: the same run of ink over three rows.
          if ([1, 2].every((d) => Array.from({ length: b - a + 1 }, (_, k) => ink(a + k, y + d)).every(Boolean))) filled.add(a);
          // Hollow: below a top edge, ink at both sides and at least 3 pixels of none between.
          else if ([1, 2].every((d) => ink(a, y + d) && ink(b, y + d) && Array.from({ length: b - a - 1 }, (_, k) => ink(a + 1 + k, y + d)).every((x) => !x))) hollow.add(a);
        }
      }
      // The price axis's unit is whole: nothing on the canvas's two top rows, and ink below them.
      let top = 0;
      let unit = 0;
      for (let x = 0; x < 100; x++) for (let y = 0; y < 16; y++) if (data[4 * (y * width + x) + 3] > 0 && data[4 * (y * width + x)] < 160) { if (y < 2) top++; else unit++; }
      return { hollow: hollow.size, filled: filled.size, top, unit, width, height };
    });
    check(drawn.hollow >= 3 && drawn.filled >= 3, `${name}: J8 at the default zoom a rise is hollow and a fall filled, by the pixels`, drawn);
    check(drawn.top === 0 && drawn.unit > 0, `${name}: J8 the price axis's unit is not clipped`, drawn);
    await goBack("140s", 140000000000);
    // Back at 140 s the window holds the latest bars; F fits the whole run and Escape follows
    // the run again, by the keys and by the two buttons. The panel's width may change by a few
    // pixels as the page's lists do, and the window holds a bar more or less with it.
    const windowNow = async () => {
      const x = await state(page);
      return { from: x.plots.from, follow: x.plots.follow, shown: x.market.shown };
    };
    const latest = await windowNow();
    await page.focus("#topology");
    await page.keyboard.press("f");
    const fitted = await windowNow();
    await page.keyboard.press("Escape");
    const followed = await windowNow();
    await page.click("#market-fit");
    const byButton = await windowNow();
    await page.click("#market-follow");
    const back = await windowNow();
    check(latest.follow && latest.from > 20e9 && latest.shown >= 30 && fitted.from < 2e9 && fitted.shown > latest.shown && Math.abs(followed.from - latest.from) <= 2e9 && byButton.from === fitted.from && back.from === followed.from, `${name}: J8 after the go-back the chart draws the latest bars; Fit (F) shows the whole run and Follow (Escape) returns`, { latest, fitted, followed, byButton, back });
    await goTo("151s", 151000000000);
    await page.click("#market-halt");
    await goTo("161s", 161000000000);
    await page.click("#market-resume");
    await runToEnd(page);
    s = await settledState(page);
    refused = await refusedRows();
    check(refused.length === 1 && /halted/.test(refused[0].text) && refused[0].tick >= 151000000000 && refused[0].tick < 151050000000, `${name}: J8 the halt at 151 s refuses exactly one order, saying halted, in the timeline and not the cancels a fill overtook`, { refused });
    // Go back to 140 s; both interventions are listed as undone; re-apply both at their instants.
    await page.fill("#goto-tick", "140s");
    await page.click("#goto");
    await page.waitForSelector("#go-back", { timeout: 10000 });
    const discards = ((await page.textContent("#go-back")) || "").replace(/\s+/g, " ");
    check(/trading halted/.test(discards) && /trading resumed/.test(discards) && !/state=|trading \d|40265/.test(discards), `${name}: J8 the go-back dialog says in words what it discards`, { text: discards.slice(0, 300) });
    await page.click("#go-back-confirm");
    s = await until(page, (x) => x.state === "paused" && x.now !== null && x.now <= 140000000000 && x.undone === 2, 60000, "went back to 140 s");
    await page.click("#undone .reapply");
    await until(page, (x) => x.undone === 1 && x.interventions === 1, 10000, "first re-applied");
    await page.click("#undone .reapply");
    await until(page, (x) => x.undone === 0 && x.interventions === 2, 10000, "second re-applied");
    await runToEnd(page);
    s = await settledState(page);
    refused = await refusedRows();
    check(s.applied === 2 && refused.length === 1 && /halted/.test(refused[0].text), `${name}: J8 re-applied at their instants the two interventions are applied again and the same order is refused`, { applied: s.applied, refused });
    // No identifier in the default timeline, in either language (RFC 015 rule 16): a halt, a
    // resume, the shock, the checkpoints and the run's end are sentences.
    const rowTexts = () => page.$$eval("#timeline li.row", (lis) => lis.map((li) => [".kind", ".who", ".code", ".detail"].map((c) => li.querySelector(c).textContent).join(" | ")));
    const identifier = /[a-z]+[-_=][a-z]|[a-z]\.[a-z]|\b(control|halted|seq|len|state|trading\b.*=|model-price)\b/;
    const englishRows = await rowTexts();
    check(englishRows.some((t) => /trading halted/.test(t)) && englishRows.some((t) => /trading resumed/.test(t)) && englishRows.some((t) => /model price moved to 110\.00 CR/.test(t)) && englishRows.some((t) => /The run ended/.test(t)) && !englishRows.some((t) => /state=|seq=|trading [0-9]|market\.|checkpoint\.|run\.ended/.test(t)), `${name}: J8 the timeline says a halt, a resume, the shock and the run's end in words`, { rows: englishRows.filter((t) => /trading|price|ended/.test(t)).slice(0, 8) });
    await page.click("#lang-ja");
    await sleep(600);
    const japaneseRows = await rowTexts();
    const listed = ((await page.textContent("#interventions")) || "").replace(/\s+/g, " ");
    const named = japaneseRows.filter((t) => identifier.test(t));
    check(japaneseRows.some((t) => /取引停止/.test(t)) && japaneseRows.some((t) => /取引再開/.test(t)) && japaneseRows.some((t) => /モデル価格を 110\.00 CR に変更/.test(t)) && named.length === 0 && /取引停止/.test(listed) && !identifier.test(listed), `${name}: J8 in Japanese the timeline and the interventions list hold no identifier`, { named: named.slice(0, 8), listed: listed.slice(0, 200) });
    await page.click("#lang-en");
    await sleep(300);
    // The run record with its trace, exported before anything else is done with the run.
    const labChain = s.chain;
    await page.check("#export-payloads");
    const [download] = await Promise.all([
      page.waitForEvent("download", { timeout: 20000 }),
      (async () => {
        await page.click("#export-record");
        await page.waitForSelector("#export-preview", { timeout: 10000 });
        const preview = (await page.textContent("#export-preview")) || "";
        check(/payload bytes included: yes/.test(preview), `${name}: J8 the preview says the payload bytes are included`, { preview: preview.slice(0, 160) });
        await page.click("#export-confirm");
      })(),
    ]);
    const labRecord = join(dir, `${name}-market-lab.florn-run`);
    await download.saveAs(labRecord);
    // A new run (Reset) gives the ended run's interventions to the list to keep; asked for their own
    // instants, they carry no warning that they would move.
    await page.click("#reset");
    await page.waitForSelector("#keep-as-changes", { timeout: 15000 });
    const kept = await page.locator("#kept li.kept-item").count();
    const warned = await page.locator("#kept .keep-moves").count();
    check(kept === 2 && warned === 0, `${name}: J8 the two interventions are listed to keep, none warning that it would move`, { kept, warned });
    await page.click("#keep-as-changes");
    await sleep(300);
    const [save] = await Promise.all([page.waitForEvent("download", { timeout: 20000 }), page.click("#save-scenario")]);
    const savedPath = join(dir, `${name}-market-lab-saved.toml`);
    await save.saveAs(savedPath);
    const saved = await readFile(savedPath, "utf8");
    check((saved.match(/kind = "trading"/g) || []).length === 4 && /halted/.test(saved) && /open/.test(saved), `${name}: J8 the saved scenario holds the two kept changes beside the lab's own two`, { changes: (saved.match(/kind = "trading"/g) || []).length });
    // What was saved does what was seen: the saved scenario, opened and run, refuses the same order.
    // The run that Reset started is let end first: a scenario is opened between runs.
    await runToEnd(page);
    const [chooser2] = await Promise.all([page.waitForEvent("filechooser"), page.click("#open-scenario")]);
    await chooser2.setFiles(savedPath);
    await until(page, (x) => x.state === "ready" && x.market !== null, 20000, "saved scenario reopened");
    await runToEnd(page);
    s = await settledState(page);
    const again = await refusedRows();
    check(again.length === 1 && again[0].tick === refused[0].tick && /halted/.test(again[0].text) && s.applied === 0, `${name}: J8 the saved scenario run does what was seen: the same order refused at the same instant, with nothing done by hand`, { again, expected: refused });
    // The same file in a page that has opened no lab (a reload): the application runs it at the seed it declares,
    // so it is the same run, whatever was opened before it in a session.
    {
      const { page: p2, errors: e2 } = await openApp(fresh);
      // The file names its two modules by hash: this page has the lab's modules from nowhere, so they are imported.
      await importModule(p2, "market_maker.wasm");
      await importModule(p2, "trend_follower.wasm");
      const [chooser3] = await Promise.all([p2.waitForEvent("filechooser"), p2.click("#open-scenario")]);
      await chooser3.setFiles(savedPath);
      await until(p2, (x) => x.state === "ready" && x.market !== null, 20000, "saved scenario opened in a page with no lab");
      await runToEnd(p2);
      const s2 = await settledState(p2);
      const third = await refusedRows(p2);
      check(third.length === 1 && third[0].tick === refused[0].tick && /halted/.test(third[0].text) && s2.applied === 0 && s2.chain === s.chain, `${name}: J8 the saved file opened in a page with no lab opened before runs as it did (the same order refused at the same instant, the same digest)`, { third, expected: refused, chain: s2.chain, was: s.chain });
      await consoleCheck(p2, e2, `${name}: J8 no error of the application in the console (the page with no lab)`);
      await p2.close();
    }
    // The lab again, and the record replayed in the application: a match, with the interventions applied again; and by the native Host.
    await page.click('button.lab[data-lab="market-lab"]');
    await until(page, (x) => x.state === "ready" && x.market !== null, 30000, "lab market-lab ready again");
    const [chooser] = await Promise.all([page.waitForEvent("filechooser"), page.click("#replay-record")]);
    await chooser.setFiles(labRecord);
    await until(page, (x) => x.state === "paused" && x.interventions === 0, 20000, "replay started");
    await page.click("#run");
    s = await until(page, (x) => x.state === "ended" && x.replay, 120000, "replay ended");
    await sleep(500);
    s = await settledState(page);
    check(s.replay === "replay.matched" && s.chain === labChain, `${name}: J8 the replay in the application reads matched, with the interventions applied again`, { replay: s.replay, applied: s.applied });
    if (existsSync(runner)) {
      const { stdout } = await run(runner, ["replay", labRecord, join(root, "scenarios/market-lab.toml"), "--modules", join(root, "scenarios/modules")]);
      check(/^replay = matched$/m.test(stdout), `${name}: J8 the browser's record replays under the native Host to matched`, { tail: stdout.trim().split("\n").slice(-2) });
    } else {
      console.log(JSON.stringify({ notice: `${name}: the runner is not built; J8's native replay is skipped` }));
    }
    check(addressClean(page.url()), `${name}: J8 the address holds the origin, the path and the lab's name only`, { url: page.url() });
    await consoleCheck(page, errors, `${name}: J8 no error of the application in the console`);
    await page.close();
  } catch (err) {
    check(false, `${name}: J8`, { error: String(err).split("\n")[0] });
  }

  await engineStops(browser, name);
  await engineStops(browser, name, "guest");

  // J7, the other half: a record exported without the payloads is compared by its chain alone, and
  // the chains agree.
  try {
    const { page, errors } = await openApp(fresh);
    await page.click('button.lab[data-lab="motor-lab"]');
    await until(page, (x) => x.state === "ready" && x.nodes === 5, 30000, "motor-lab ready");
    await runToEnd(page);
    await sleep(500);
    const ended = await settledState(page);
    const [download] = await Promise.all([
      page.waitForEvent("download", { timeout: 20000 }),
      (async () => {
        await page.click("#export-record");
        await page.waitForSelector("#export-preview", { timeout: 10000 });
        const preview = (await page.textContent("#export-preview")) || "";
        check(/payload bytes included: no/.test(preview), `${name}: J7 without the box ticked the preview says the payload bytes are not included`, { preview: preview.slice(0, 160) });
        await page.click("#export-confirm");
      })(),
    ]);
    const bare = join(dir, `${name}-motor-lab-bare.florn-run`);
    await download.saveAs(bare);
    if (existsSync(runner)) {
      const { stdout } = await run(runner, ["replay", bare, join(root, "scenarios/motor-lab.toml"), "--modules", join(root, "scenarios/modules")]);
      check(/^replay = matched$/m.test(stdout), `${name}: J7 a record without payloads replays natively by its chain: matched when the chains agree`, { tail: stdout.trim().split("\n").slice(-2) });
    }
    check(ended.chain === digests.runs["motor-lab"].chain, `${name}: J7 the lab runs to the digest recorded for it`, { chain: ended.chain });
    // The language switches and the typed text stays; the story is in Japanese.
    await page.click('#actors button:has-text("sp")');
    await page.waitForSelector("#source-value", { timeout: 10000 });
    await page.fill("#source-value", "１５０rad/s");
    await page.click("#lang-ja");
    await sleep(300);
    const typed = await page.inputValue("#source-value");
    const titleJa = (await page.textContent("#lab-title")) || "";
    check(typed === "１５０rad/s" && /モーター制御/.test(titleJa), `${name}: J7 the lab's story is in Japanese and the text typed in the form stays across the switch`, { typed, titleJa });
    await page.click("#lang-en");
    await sleep(200);
    check((await page.inputValue("#source-value")) === "１５０rad/s" && /Motor control/.test((await page.textContent("#lab-title")) || ""), `${name}: J7 and back, with the text still there`);
    await consoleCheck(page, errors, `${name}: J7 no error of the application in the console (without payloads)`);
    await page.close();
  } catch (err) {
    check(false, `${name}: J7 without payloads`, { error: String(err).split("\n")[0] });
  }

  await fresh.close();

  // The draw budget runs last and in a context of its own: a scenario of 500 actors and a hundred guests
  // is a load for a browser, and what comes after it should not depend on how the browser took it.
  const heavy = await browser.newContext({ acceptDownloads: true });
  // The draw budget (RFC 005 rule 40; external design 3.13; RFC 014 rule 15, item 6): 95th percentile
  // of the draw at most 8 ms with 500 nodes and 200 moving messages, with the schematic of 500
  // actors, and with 100 series running in the plots.
  try {
    const modulePath = join(root, "scenarios/modules/net_echo.wasm");
    const hash = (await import("node:crypto")).createHash("sha256").update(await readFile(modulePath)).digest("hex");
    // 50 senders each with a receiver (100 guests, the chromium capacity is 120), a link of 20 ticks and a
    // frame every 5: four in flight on each of the 50 links, 200 in all; and 400 blackholes that are nodes too.
    let text = `florn = 1\nname = "budget"\ndomains = ["core", "network"]\n\n[time]\ntick = "1ns"\nend = "100000ns"\n\n[order]\ntie = "by-identity"\n\n[seed]\nroot = 1\n\n[limits.default]\nmemory = "2MiB"\n\n[modules.net_echo]\nsha256 = "${hash}"\ncontract = "florn:network/router@0.1.0"\n`;
    for (let k = 0; k < 50; k++) {
      text += `\n[[actors]]\nid = ${2 * k + 1}\nname = "s${k}"\nkind = "module"\nmodule = "net_echo"\nports = [{ id = 0, name = "p0", type = "network/interface" }]\n[actors.config]\nperiod = 5\necho = false\n`;
      text += `\n[[actors]]\nid = ${2 * k + 2}\nname = "r${k}"\nkind = "module"\nmodule = "net_echo"\nports = [{ id = 0, name = "p0", type = "network/interface" }]\n[actors.config]\necho = false\n`;
      text += `\n[[connections]]\nid = ${1000 + k}\nname = "l${k}"\ntype = "network/link"\nports = ["s${k}.p0", "r${k}.p0"]\n[connections.attrs]\ndelay = "20ns"\n`;
    }
    for (let k = 0; k < 400; k++) text += `\n[[actors]]\nid = ${101 + k}\nname = "h${k}"\nkind = "builtin"\nbuiltin = "network/blackhole"\nports = [{ id = 0, name = "p0", type = "network/interface" }]\n`;
    const budgetPath = join(dir, `${name}-budget-network.toml`);
    await writeFile(budgetPath, text);
    const { page, errors } = await openApp(heavy);
    await openScenarioFile(page, budgetPath, 500);
    await page.selectOption("#speed", "1000");
    await page.click("#run");
    await until(page, (x) => x.flights >= 180, 60000, "the messages are in flight");
    await sleep(3500);
    const b = await state(page);
    check(b.flights >= 150 && b.nodes === 500 && b.frame_p95_ms <= 8, `${name}: budget the draw of 500 nodes and about 200 moving messages is within 8 ms at the 95th percentile`, { nodes: b.nodes, flights: b.flights, p95: b.frame_p95_ms, median: b.frame_median_ms });
    await page.click("#pause");
    await consoleCheck(page, errors, `${name}: budget no error of the application in the console (network)`);
    await page.close();
  } catch (err) {
    check(false, `${name}: budget (network)`, { error: String(err).split("\n")[0] });
  }
  try {
    // 500 actors of the circuit (a source, 498 resistors in a ladder and a voltmeter, which a scenario
    // needs to be observed), for the schematic.
    let text = `florn = 1\nname = "ladder"\ndomains = ["core", "circuit"]\n\n[time]\ntick = "1ns"\nend = "1000000ns"\n\n[order]\ntie = "by-identity"\n\n[seed]\nroot = 1\n\n[limits.default]\nmemory = "2MiB"\n\n[circuit]\nmax-unknowns = 512\n`;
    const pins = '[{ id = 0, name = "a", type = "circuit/pin" }, { id = 1, name = "b", type = "circuit/pin" }]';
    text += `\n[[actors]]\nid = 1\nname = "vs"\nkind = "builtin"\nbuiltin = "circuit/voltage-source"\nports = [{ id = 0, name = "p", type = "circuit/pin" }, { id = 1, name = "n", type = "circuit/pin" }]\n[actors.config]\nv = "1V"\n`;
    for (let k = 1; k <= 498; k++) text += `\n[[actors]]\nid = ${k + 1}\nname = "r${k}"\nkind = "builtin"\nbuiltin = "circuit/resistor"\nports = ${pins}\n[actors.config]\nr = "1ohm"\n`;
    text += `\n[[actors]]\nid = 500\nname = "vm"\nkind = "builtin"\nbuiltin = "circuit/voltmeter"\nports = [{ id = 0, name = "p", type = "circuit/pin" }, { id = 1, name = "n", type = "circuit/pin" }, { id = 2, name = "v", type = "circuit/signal-out" }]\n[actors.config]\nperiod = "1ms"\n`;
    text += `\n[[connections]]\nid = 1000\nname = "top"\ntype = "circuit/net"\nports = ["vs.p", "r1.a", "vm.p"]\n`;
    for (let k = 1; k < 498; k++) text += `\n[[connections]]\nid = ${1000 + k}\nname = "n${k}"\ntype = "circuit/net"\nports = ["r${k}.b", "r${k + 1}.a"]\n`;
    text += `\n[[connections]]\nid = 1498\nname = "gnd"\ntype = "circuit/net"\nports = ["r498.b", "vs.n", "vm.n"]\n[connections.attrs]\nground = true\n`;
    const ladder = join(dir, `${name}-budget-ladder.toml`);
    await writeFile(ladder, text);
    const { page, errors } = await openApp(heavy);
    await openScenarioFile(page, ladder, 500);
    await sleep(4500);
    const b = await state(page);
    check(b.scene === "schematic" && b.nodes === 500 && b.frame_p95_ms <= 8, `${name}: budget the draw of the schematic of 500 actors is within 8 ms at the 95th percentile`, { nodes: b.nodes, p95: b.frame_p95_ms, median: b.frame_median_ms });
    await consoleCheck(page, errors, `${name}: budget no error of the application in the console (schematic)`);
    await page.close();
  } catch (err) {
    check(false, `${name}: budget (schematic)`, { error: String(err).split("\n")[0] });
  }
  try {
    // 100 sensors on a ladder of 20 resistors, each sampling every millisecond: 100 series running in the plots.
    let text = `florn = 1\nname = "sensors"\ndomains = ["core", "circuit"]\n\n[time]\ntick = "1ns"\nend = "50000000ns"\n\n[order]\ntie = "by-identity"\n\n[seed]\nroot = 1\n\n[limits.default]\nmemory = "2MiB"\n`;
    const pins = '[{ id = 0, name = "a", type = "circuit/pin" }, { id = 1, name = "b", type = "circuit/pin" }]';
    text += `\n[[actors]]\nid = 1\nname = "vs"\nkind = "builtin"\nbuiltin = "circuit/voltage-source"\nports = [{ id = 0, name = "p", type = "circuit/pin" }, { id = 1, name = "n", type = "circuit/pin" }]\n[actors.config]\nv = "5V"\n`;
    for (let k = 1; k <= 20; k++) text += `\n[[actors]]\nid = ${k + 1}\nname = "r${k}"\nkind = "builtin"\nbuiltin = "circuit/resistor"\nports = ${pins}\n[actors.config]\nr = "100ohm"\n`;
    for (let k = 1; k <= 100; k++) text += `\n[[actors]]\nid = ${100 + k}\nname = "m${k}"\nkind = "builtin"\nbuiltin = "circuit/voltmeter"\nports = [{ id = 0, name = "p", type = "circuit/pin" }, { id = 1, name = "n", type = "circuit/pin" }, { id = 2, name = "v", type = "circuit/signal-out" }]\n[actors.config]\nperiod = "1ms"\n`;
    const pinsOf = (k) => `"r${k}.b"`;
    text += `\n[[connections]]\nid = 1000\nname = "top"\ntype = "circuit/net"\nports = ["vs.p", "r1.a", "m1.p"]\n`;
    for (let k = 1; k < 20; k++) text += `\n[[connections]]\nid = ${1000 + k}\nname = "n${k}"\ntype = "circuit/net"\nports = [${pinsOf(k)}, "r${k + 1}.a", "m${k + 1}.p"]\n`;
    const gnd = ['"r20.b"', '"vs.n"'];
    for (let k = 1; k <= 100; k++) gnd.push(`"m${k}.n"`);
    for (let k = 21; k <= 100; k++) gnd.push(`"m${k}.p"`);
    text += `\n[[connections]]\nid = 1020\nname = "gnd"\ntype = "circuit/net"\nports = [${gnd.join(", ")}]\n[connections.attrs]\nground = true\n`;
    const sensors = join(dir, `${name}-budget-sensors.toml`);
    await writeFile(sensors, text);
    const { page, errors } = await openApp(heavy);
    await openScenarioFile(page, sensors, 121);
    await page.selectOption("#speed", "0");
    await page.click("#run");
    await until(page, (x) => x.state === "ended", 120000, "the sensors' run ended");
    await sleep(3500);
    const b = await state(page);
    check(b.plots.series === 100 && b.plots.shown === 100 && b.frame_p95_ms <= 8, `${name}: budget the draw with 100 series running in the plots is within 8 ms at the 95th percentile`, { series: b.plots.series, shown: b.plots.shown, p95: b.frame_p95_ms, median: b.frame_median_ms });
    await consoleCheck(page, errors, `${name}: budget no error of the application in the console (plots)`);
    await page.close();
  } catch (err) {
    check(false, `${name}: budget (plots)`, { error: String(err).split("\n")[0] });
  }
  await heavy.close();

  await offlineAfterRecords(browser, name);
  await browser.close();
}
server.close();
console.log(JSON.stringify({ failures }));
process.exit(failures ? 1 : 0);
