// A tab behind another is not drawn, while the run goes on in its worker (PR-77d; RFC 017 rule 3,
// RFC 005 rule 14): what the display lost meanwhile is known by the batches' numbers and filled
// from the trace at the stop, on both transports. Chromium only, and headed: Playwright keeps
// every page it drives "visible", so this starts the browser itself and attaches without those
// overrides. On a machine with no display: `xvfb-run -a node hidden.js`.
import { spawn } from "node:child_process";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright";
import { startServer } from "./serve.js";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let failures = 0;
function check(ok, what, detail) {
  if (!ok) failures += 1;
  console.log(JSON.stringify({ check: what, ok: Boolean(ok), ...(detail || {}) }));
}
const state = (page) => page.evaluate(() => window.florn.state());
async function until(page, pred, what, timeout = 180000) {
  const t0 = Date.now();
  for (;;) {
    const s = await state(page);
    if (s && pred(s)) return s;
    if (Date.now() - t0 > timeout) throw new Error(`${what}: not within ${timeout} ms`);
    await sleep(100);
  }
}
// The page's facts once they have stood still for a second.
async function settled(page) {
  let last = "";
  for (let same = 0; same < 4; ) {
    await sleep(250);
    const s = await state(page);
    const now = JSON.stringify([s.instant, s.records, s.market, s.dropped]);
    same = now === last ? same + 1 : 0;
    last = now;
  }
  return state(page);
}
async function open(context, origin, scenario) {
  const page = await context.newPage();
  await page.setViewportSize({ width: 1400, height: 900 });
  // Without the service worker: it adds the isolation headers to the pages after the first.
  await page.goto(`${origin}/index.html?sw=0`);
  await page.waitForFunction(() => window.florn && window.florn.state().admitted >= 2, null, { timeout: 90000 });
  for (const m of ["market_maker.wasm", "trend_follower.wasm"]) {
    const before = (await state(page)).admitted;
    const [file] = await Promise.all([page.waitForEvent("filechooser"), page.click("#import-module")]);
    await file.setFiles(join(root, "scenarios/modules", m));
    await until(page, (x) => x.admitted > before, `${m} admitted`, 30000);
  }
  const [chooser] = await Promise.all([page.waitForEvent("filechooser"), page.click("#open-scenario")]);
  await chooser.setFiles(scenario);
  await until(page, (x) => x.state === "ready" && x.market, "the scenario is ready", 60000);
  return page;
}
// The whole run on the chart, and its figures.
async function whole(page) {
  await page.focus("#topology");
  await page.keyboard.press("f");
  return settled(page);
}

const dir = await mkdtemp(join(tmpdir(), "florn-hidden-"));
// The market's lab for half an hour: at the unlimited speed it runs for several seconds.
const scenario = join(dir, "long.toml");
const lab = await readFile(join(root, "scenarios/market-lab.toml"), "utf8");
await writeFile(scenario, lab.replace(/^end = .*$/m, 'end = "1800000000000ns"'));
const profile = join(dir, "profile");
const child = spawn(chromium.executablePath(), ["--remote-debugging-port=0", `--user-data-dir=${profile}`, "--no-first-run", "--no-default-browser-check", "--no-sandbox", "about:blank"], { stdio: "ignore" });
let browser = null;
try {
  for (let i = 0; browser === null; i++) {
    await sleep(200);
    try {
      const [port] = (await readFile(join(profile, "DevToolsActivePort"), "utf8")).split("\n");
      browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`, { noDefaults: true });
    } catch (err) {
      if (i > 100) throw err;
    }
  }
  const context = browser.contexts()[0];
  for (const [transport, isolated] of [["shared", true], ["messages", false]]) {
    const { server, origin } = await startServer({ www: join(root, "crates/florn-ui-web/www"), scenarios: join(root, "scenarios"), isolated });
    try {
      const page = await open(context, origin, scenario);
      await page.selectOption("#speed", "0");
      await page.click("#run");
      await sleep(2000);
      const other = await context.newPage();
      await other.goto("about:blank");
      await other.bringToFront();
      const hidden = await page.evaluate(() => document.visibilityState);
      await sleep(3000);
      await page.bringToFront();
      await other.close();
      await sleep(500);
      if ((await state(page)).state === "running") await page.click("#pause");
      await until(page, (x) => x.state !== "running", "stopped");
      const got = await whole(page);
      // The same instant in a page that was never behind another: what the chart should hold.
      const fresh = await open(context, origin, scenario);
      await fresh.selectOption("#speed", "0");
      await fresh.fill("#goto-tick", `${got.instant}ns`);
      await fresh.click("#goto");
      await until(fresh, (x) => x.instant === got.instant && x.state !== "running", "Go to");
      const want = await whole(fresh);
      const figures = (s) => ({ transport: s.transport, closed: s.market.closed, trades: s.market.trades, incomplete: s.market.incomplete, dropped: s.dropped });
      check(hidden === "hidden" && got.transport === transport && got.dropped > 0, `${transport}: the tab behind another was not drawn, and the display lost records`, { hidden, got: figures(got) });
      check(got.market.closed === want.market.closed && got.market.trades === want.market.trades && !got.market.incomplete, `${transport}: after it the chart holds every bar of the run`, { got: figures(got), want: figures(want) });
      await page.close();
      await fresh.close();
    } finally {
      server.close();
    }
  }
} catch (err) {
  check(false, "the hidden tab", { error: String(err).split("\n").slice(0, 6).join(" | ") });
} finally {
  if (browser) await browser.close().catch(() => {});
  child.kill();
  await sleep(500);
  await rm(dir, { recursive: true, force: true }).catch(() => {});
}
console.log(JSON.stringify({ failures }));
process.exit(failures ? 1 : 0);
