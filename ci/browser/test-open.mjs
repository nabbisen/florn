// The rule of open.js, with fake pages and no browser: a navigation timeout or a crash is
// retried once in a fresh context and counted; a second failure, a failure of the work and a
// call that asked for no retry are not retried. Usage: node test-open.mjs
import { makeOpener, isTransient } from "./open.js";

let failures = 0;
const check = (ok, what) => {
  if (!ok) failures += 1;
  console.log(JSON.stringify({ check: what, ok: Boolean(ok) }));
};

class Timeout extends Error {
  constructor(m) {
    super(m);
    this.name = "TimeoutError";
  }
}

// A context whose pages behave as `script` says, one entry per page opened in it.
function context(script, opened) {
  let n = 0;
  return {
    closed: false,
    async newPage() {
      const step = script[n++] || "ok";
      opened.push(step);
      const handlers = {};
      return {
        on: (e, f) => (handlers[e] = f),
        async goto() {
          if (step === "goto-timeout") throw new Timeout("page.goto: Timeout 120000ms exceeded.");
          if (step === "crash") {
            handlers.crash && handlers.crash();
            throw new Error("page.goto: Page crashed");
          }
        },
        async waitForSelector() {
          handlers.console && handlers.console({ type: () => "log", text: () => `said at ${step}` });
          if (step === "work-timeout") throw new Timeout("page.waitForSelector: Timeout 900000ms exceeded.");
        },
        async textContent() {
          if (step === "no-run") return JSON.stringify({ chain: null, records: 0 });
          if (step === "error") return JSON.stringify({ error: "boom" });
          if (step === "trap") return JSON.stringify({ error: "RuntimeError: Out of bounds memory access (evaluating 'host.exports.florn_advance(tlo, thi)')\nframes\n[the Host's memory: 50 pages of 64 KiB]" });
          return JSON.stringify({ chain: "abc" });
        },
        async close() {},
      };
    },
    async close() {
      this.closed = true;
    },
  };
}

async function scenario(first, second, engine = "webkit") {
  const opened = [];
  const logs = [];
  const fresh = [];
  const firstContext = context(first, opened);
  const { open, stats, missing } = makeOpener({
    firstContext,
    newContext: async () => {
      const c = context(second, opened);
      fresh.push(c);
      return c;
    },
    origin: "http://x",
    engine,
    log: (o) => logs.push(o),
  });
  return { open, stats, missing, opened, logs, fresh };
}

{
  const s = await scenario(["goto-timeout"], ["ok"]);
  const r = await s.open("q").catch(() => ({}));
  check(r.chain === "abc" && s.stats.retries === 1 && s.opened.length === 2, "a navigation timeout is retried once and succeeds");
  check(s.logs.length === 1 && s.logs[0] && s.logs[0].reason === "navigation timed out", "the retry is printed with its reason");
  check(s.fresh.length === 1 && s.fresh[0].closed, "the retry runs in a fresh context that is closed after");
}
{
  const s = await scenario(["crash"], ["ok"]);
  await s.open("q").catch(() => {});
  check(s.stats.retries === 1 && s.logs[0] && s.logs[0].reason === "page crashed", "a crashed page is retried once");
}
{
  const s = await scenario(["goto-timeout"], ["goto-timeout"]);
  let thrown = null;
  await s.open("q").catch((e) => (thrown = e));
  check(thrown && s.stats.retries === 1 && s.opened.length === 2, "a second failure is thrown, not retried again");
}
{
  const s = await scenario(["work-timeout"], ["ok"]);
  let thrown = null;
  await s.open("q").catch((e) => (thrown = e));
  check(thrown && s.stats.retries === 0 && s.opened.length === 1, "a page that loads and does not finish is not retried");
}
{
  const s = await scenario(["goto-timeout"], ["ok"]);
  let thrown = null;
  await s.open("q", 1000, "http://x", { retry: false }).catch((e) => (thrown = e));
  check(thrown && s.stats.retries === 0 && s.opened.length === 1, "retry: false is honoured");
}
{
  const s = await scenario(["no-run", "ok"], []);
  await s.open("scenario=x&seed=1");
  const m = s.missing();
  check(m && m.query === "scenario=x&seed=1" && m.result.includes('"records":0') && m.said[0] === "log: said at no-run", "a scenario without a chain leaves what the page gave and said");
  await s.open("scenario=x&seed=1");
  check(s.missing() === null, "the next open forgets it");
}
{
  const s = await scenario(["error", "no-run", "work-timeout"], []);
  await s.open("bench=hash");
  check(s.missing() && s.missing().result.includes("boom"), "a page's error is kept whatever was asked");
  await s.open("bench=hash");
  check(s.missing() === null, "a benchmark has no chain to miss");
  await s.open("scenario=x").catch(() => {});
  check(s.missing() && s.missing().said[0] === "log: said at work-timeout", "so is what a page that did not finish said");
}
check(!isTransient(new Error("some other failure")), "an unrelated error is not transient");

// WebKit's own failures (PR-74c): a trap of the Host's module or a crashed page is retried once in a fresh
// context, printed whole and counted; one such retry in a browser's run at most; never in another browser.
{
  const s = await scenario(["trap"], ["ok"]);
  const r = await s.open("scenario=x&seed=1");
  check(r.chain === "abc" && s.stats.retries === 1 && s.stats.engineRetries === 1 && s.opened.length === 2, "WebKit's trap of the Host's module is retried once and passes");
  check(s.logs.length === 1 && s.logs[0].reason === "engine trap" && s.logs[0].engine === "webkit" && s.logs[0].error.includes("frames") && s.logs[0].error.includes("50 pages"), "the retry is printed with the whole error: the frames and the memory");
  check(s.missing() === null, "and the retry that passes leaves nothing missing");
}
{
  const s = await scenario(["trap"], ["trap"]);
  const r = await s.open("scenario=x&seed=1");
  check(r.error && r.error.startsWith("RuntimeError: Out of bounds") && s.stats.engineRetries === 1 && s.opened.length === 2, "a trap again on the retry is the result: a failure, not retried again");
  check(s.missing() && s.missing().result.includes("Out of bounds"), "and what the page gave is kept for the failing check");
}
{
  const s = await scenario(["trap"], ["ok"], "chromium");
  const r = await s.open("scenario=x&seed=1");
  check(r.error && s.stats.retries === 0 && s.opened.length === 1, "Chromium's trap is never retried");
  const f = await scenario(["trap"], ["ok"], "firefox");
  const r2 = await f.open("scenario=x&seed=1");
  check(r2.error && f.stats.retries === 0, "nor is Firefox's");
}
{
  const s = await scenario(["crash"], ["ok"], "chromium");
  let thrown = null;
  await s.open("q").catch((e) => (thrown = e));
  check(thrown && s.stats.retries === 0 && s.opened.length === 1, "a crashed page of Chromium is thrown, not retried");
  const t = await scenario(["goto-timeout"], ["ok"], "chromium");
  const r = await t.open("q").catch(() => ({}));
  check(r.chain === "abc" && t.stats.retries === 1 && t.stats.engineRetries === 0, "a navigation timeout is still any browser's to retry, and is not an engine event");
}
{
  // The ceiling: one engine retry in a browser's run. The second trap is the result, the second crash is thrown.
  const s = await scenario(["trap", "trap", "crash"], ["ok"]);
  await s.open("scenario=a&seed=1");
  const second = await s.open("scenario=b&seed=1");
  check(second.error && s.stats.engineRetries === 1 && s.stats.retries === 1, "a second trap in the same run is not retried: it fails the run");
  let thrown = null;
  await s.open("scenario=c&seed=1").catch((e) => (thrown = e));
  check(thrown && s.stats.engineRetries === 1, "nor is a crash after a retry");
}
{
  const s = await scenario(["trap"], ["ok"]);
  const r = await s.open("scenario=x&seed=1", 1000, "http://x", { retry: false });
  check(r.error && s.stats.retries === 0, "retry: false is honoured for a trap");
}
{
  const s = await scenario(["crash"], ["ok"]);
  await s.open("q").catch(() => {});
  check(s.stats.engineRetries === 1 && s.logs[0].engine === "webkit", "a crashed page of WebKit counts as an engine retry");
}

console.log(JSON.stringify({ failures }));
process.exit(failures ? 1 : 0);
