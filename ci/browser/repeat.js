// The kit's pages again and again, to count how often one fails (PR-74c). A WebAssembly trap in the
// Host's module, `RuntimeError: Out of bounds memory access`, has ended two checks of the WebKit run on
// the macOS runner (a checkpoint of `motor-loop` being written, a checkpoint of `cps-link` resumed) and
// not the same checks in the next run. The Host's module is deterministic: the same bytes given the same
// inputs do the same, so a trap that comes and goes is the engine's or the machine's, unless a count says
// otherwise. This script is the count: one browser, the way the kit's run goes through its scenarios, and
// for each shipped scenario, in every pass,
//
//   start   the page runs the scenario from its start,
//   resume  the page resumes the checkpoint the native runner wrote at the half of the scenario,
//   write   the page runs the scenario and writes a checkpoint at its half,
//
// each compared with the recorded digest. At the end it prints, for each kind and for each distinct
// error, how many of how many pages failed, and the first failing pass; it exits 1 if any did. Every
// error carries the Host's memory when it was raised (worker.js, `errorText`).
//
// Usage: node repeat.js --browsers webkit [--passes N] [--skip a,b] [--only a,b] [--kinds start,resume,write]
//                       [--jsc "useBBQJIT=false,useOMGJIT=false"] [--port N]
//   --jsc  options of the browser's JavaScriptCore, set through the environment of the browser (`JSC_name=value`)
//          for a run that asks whether the tiers of the engine matter; the run says so.
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { mkdir, readFile } from "node:fs/promises";
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { existsSync } from "node:fs";
import { chromium, firefox, webkit } from "playwright";
import { startServer } from "./serve.js";
import { makeOpener } from "./open.js";

const arg = (k, d) => {
  const i = process.argv.indexOf(k);
  return i >= 0 ? process.argv[i + 1] : d;
};
const list = (k, d) => (arg(k, d) ? arg(k, d).split(",").filter(Boolean) : []);
const engines = { chromium, firefox, webkit };
const root = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const browsers = list("--browsers", "webkit");
const passes = parseInt(arg("--passes", "5"), 10);
const skip = new Set(list("--skip", ""));
const only = list("--only", "");
const kinds = list("--kinds", "start,resume,write");
const jsc = list("--jsc", "");

/// The digests file: one `[runs."name"]` table per scenario.
function parseDigests(text) {
  const d = { runs: {} };
  let table = null;
  for (const raw of text.split("\n")) {
    const line = raw.trim();
    if (!line || line.startsWith("#")) continue;
    let m;
    if ((m = /^\[runs\."([^"]+)"\]$/.exec(line))) table = d.runs[m[1]] = {};
    else if (/^\[/.test(line)) table = null;
    else if ((m = /^([\w-]+) = (.*)$/.exec(line)) && table) table[m[1]] = m[2].startsWith('"') ? m[2].slice(1, -1) : Number(m[2]);
  }
  return d;
}

const digests = parseDigests(await readFile(join(root, "scenarios/digests.toml"), "utf8"));
// The order of the kit's checkpoint family (run.js), then the other shipped scenarios in the file's order.
const family = ["ospf-lab", "net-lan", "rc-step", "motor-loop", "cps-loop", "cps-link", "comparator-latch", "guest-diode", "hostile-stamp"];
const market = [];
for (const s of Object.keys(digests.runs)) {
  if (/^\[market\]/m.test(await readFile(join(root, `scenarios/${s}.toml`), "utf8"))) market.push(s);
}
const scenarios = [...family, ...market].filter((s) => digests.runs[s] && !skip.has(s) && (only.length === 0 || only.includes(s)));
const earlyHalf = { "agent-fault-stop": 75000000 };

const runner = join(root, "target/release/florn");
if (!existsSync(runner)) {
  console.log(JSON.stringify({ check: "repeat: the runner is built", ok: false }));
  process.exit(1);
}
const run = promisify(execFile);
const checkpoints = join(root, "crates/florn-ui-web/www/checkpoints");
await mkdir(checkpoints, { recursive: true });
const { server, origin } = await startServer({ www: join(root, "crates/florn-ui-web/www"), scenarios: join(root, "scenarios"), port: parseInt(arg("--port", "0"), 10) });

// The half of each scenario and the checkpoint the runner writes there, once.
const half = {};
const file = {};
for (const s of scenarios) {
  const rec = digests.runs[s];
  const text = await readFile(join(root, `scenarios/${s}.toml`), "utf8");
  const end = parseInt((/^end = "(\d+)/m.exec(text) || [])[1] || "0", 10);
  half[s] = earlyHalf[s] ?? Math.floor(end / 2);
  file[s] = `${s}-${half[s]}-repeat-native.florn-checkpoint`;
  try {
    await run(runner, ["run", join(root, `scenarios/${s}.toml`), "--modules", join(root, "scenarios/modules"), "--seed", String(rec.seed), "--checkpoint-at", String(half[s]), "--checkpoint-out", join(checkpoints, file[s]), "--out", join(checkpoints, `${s}-repeat.florn-run`)], { maxBuffer: 64 * 1024 * 1024 });
  } catch (err) {
    // A run that ends with a fault the policy `stop-run` names exits 3; its checkpoint is written all the same.
    if (err.code !== 3) throw err;
  }
}

let exit = 0;
for (const name of browsers) {
  const env = jsc.length ? Object.fromEntries(jsc.map((o) => [`JSC_${o.split("=")[0]}`, o.split("=")[1] ?? "true"])) : undefined;
  console.log(JSON.stringify({ browser: name, passes, scenarios: scenarios.length, kinds, ...(env ? { jsc: env } : {}) }));
  const browser = await engines[name].launch(env ? { env: { ...process.env, ...env } } : {});
  const context = await browser.newContext();
  const { open, stats } = makeOpener({ firstContext: context, newContext: () => browser.newContext(), origin });
  console.log(JSON.stringify({ user_agent: await (async () => { const p = await context.newPage(); const ua = await p.evaluate(() => navigator.userAgent); await p.close(); return ua; })() }));
  // tally[kind] = { total, failed, errors: { text: { n, first: "pass/scenario" } } }
  const tally = Object.fromEntries(kinds.map((k) => [k, { total: 0, failed: 0, errors: {} }]));
  const wrong = (kind, s, pass, text) => {
    const t = tally[kind];
    t.failed += 1;
    const key = String(text).split("\n").slice(0, 3).join(" | ").replace(/@https?:\/\/[^ ]*/g, "").slice(0, 400);
    const e = (t.errors[key] ||= { n: 0, first: `pass ${pass} ${s}`, example: String(text).slice(0, 1500) });
    e.n += 1;
    console.log(JSON.stringify({ failed: kind, scenario: s, pass, error: String(text).slice(0, 1500) }));
  };
  for (let pass = 1; pass <= passes; pass++) {
    const started = Date.now();
    for (const s of scenarios) {
      const rec = digests.runs[s];
      const same = (r) => r.chain === rec.chain && r.records === rec.records && r.ended === rec.ended;
      for (const kind of kinds) {
        const query = { start: `scenario=${s}&seed=${rec.seed}`, resume: `scenario=${s}&seed=${rec.seed}&resume=checkpoints/${file[s]}`, write: `scenario=${s}&seed=${rec.seed}&checkpoint-at=${half[s]}` }[kind];
        tally[kind].total += 1;
        try {
          const r = await open(query, 900000, origin, { retry: false });
          if (r.error) wrong(kind, s, pass, r.error);
          else if (!same(r)) wrong(kind, s, pass, `another digest: chain ${r.chain} records ${r.records} ended ${r.ended}`);
          else if (kind === "write" && !(r.checkpoint && r.checkpoint.bytes > 0)) wrong(kind, s, pass, "no checkpoint was written");
        } catch (err) {
          wrong(kind, s, pass, `page: ${String(err && err.message ? err.message : err)}`);
        }
      }
    }
    console.log(JSON.stringify({ pass, seconds: Math.round((Date.now() - started) / 1000), failed: Object.fromEntries(kinds.map((k) => [k, tally[k].failed])) }));
  }
  const total = kinds.reduce((n, k) => n + tally[k].total, 0);
  const failed = kinds.reduce((n, k) => n + tally[k].failed, 0);
  console.log(JSON.stringify({ summary: name, pages: total, failed, opens: stats.opens, tally }));
  if (failed > 0) exit = 1;
  await browser.close();
}
server.close();
process.exit(exit);
