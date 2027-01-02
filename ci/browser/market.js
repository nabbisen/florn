// The market's journeys in the browser (PR-72; RFC 017 rules 6, 7, 11 and 14, RFC 016 rule 14;
// checklists B-72 and the export row of the plan): the workspace of the market and the measurements
// the plan moved here from PR-69, in each browser, through the application's own controls.
//
//   M1  The chart's keyboard cursor by bar and the table that reads it; the ladder and the
//       profit and loss table; rise and fall told in words as well as by shape; the sessions as
//       the second view; the session's market data delay in its inspector; the model's statement.
//   M2  Halt, resume and move the model price; a message's decoding shows prices as amounts.
//   M3  The label sets equal in both languages (the market's words).
//   M4  The export of a run record never crashes the page: `flood`'s record is refused before it
//       is assembled, with its size, and the record without its trace is offered and written.
//   M5  The draw budget with 50 agents (p95 at most 8 ms), the peak of a go-back with 50 agents,
//       and the venue's inspection with 20,000 resting orders, measured in the page.
//   M6  The filter's first change replaces the timeline's default whole, and a name a scenario
//       declares is shown as written in Japanese (PR-77c).
//   M7  A stop right after a drop: the page knows of the drop and the chart is filled (PR-77c).
//   M8  On both transports: a page that does not draw for a while loses nothing from its chart,
//       Reset leaves nothing of the old run in the new, a refused open changes nothing, and a
//       Fit before the run is kept; a circuit's run that ends meanwhile is filled (PR-77d; a
//       tab that is really hidden is hidden.js's). Step, "Step to here" and "Branch from here"
//       while the lost part is read back leave no lost span "no trade", and Step leaves the
//       plots whole (PR-77e).
//
// Usage: node market.js --browsers chromium,firefox[,webkit] [--port N]
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { readFile, mkdtemp, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { createHash } from "node:crypto";
import { chromium, firefox, webkit } from "playwright";
import { startServer } from "./serve.js";

const arg = (k, d) => {
  const i = process.argv.indexOf(k);
  return i >= 0 ? process.argv[i + 1] : d;
};
const browsers = arg("--browsers", "chromium").split(",");
const engines = { chromium, firefox, webkit };
const root = resolve(dirname(fileURLToPath(import.meta.url)), "../..");

const { server, origin } = await startServer({ www: join(root, "crates/florn-ui-web/www"), scenarios: join(root, "scenarios"), port: parseInt(arg("--port", "0"), 10) });
// Without the isolation headers the page has no shared memory: the display comes as messages.
const plain = await startServer({ www: join(root, "crates/florn-ui-web/www"), scenarios: join(root, "scenarios"), isolated: false });
let failures = 0;
function check(ok, what, detail) {
  if (!ok) failures += 1;
  console.log(JSON.stringify({ check: what, ok: Boolean(ok), ...(detail || {}) }));
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const state = (page) => page.evaluate(() => window.florn && window.florn.state());
async function until(page, pred, timeout = 60000, what = "condition") {
  const t0 = Date.now();
  for (;;) {
    const s = await state(page);
    if (s && pred(s)) return s;
    if (Date.now() - t0 > timeout) {
      const brief = s && { state: s.state, instant: s.instant, records: s.records, notices: s.notices, codes: (s.codes || []).slice(-8) };
      throw new Error(`${what}: not within ${timeout} ms: ${JSON.stringify(brief)}`);
    }
    await sleep(100);
  }
}
// WebKit tabs through form fields only unless the person presses Option with Tab.
const tabKey = "Tab";
// A page whose animation frames can be held: it draws nothing and reads no display, and its
// messages are still handled, as in a tab behind another.
const holdFrames = () => {
  const frame = window.requestAnimationFrame.bind(window);
  let held = null;
  window.requestAnimationFrame = (f) => frame((ts) => (held ? held.push(f) : f(ts)));
  window.holdFrames = () => {
    held = [];
  };
  window.releaseFrames = () => {
    const waiting = held || [];
    held = null;
    for (const f of waiting) window.requestAnimationFrame(f);
  };
};
async function openApp(context, query = "", { at = origin, init = null } = {}) {
  const page = await context.newPage({ viewport: { width: 1400, height: 900 } });
  if (init) await page.addInitScript(init);
  const errors = [];
  page.on("console", (m) => {
    if (m.type() === "error" && !/Refused to apply a stylesheet because its hash, its nonce, or 'unsafe-inline'/.test(m.text())) errors.push(m.text());
  });
  page.on("pageerror", (e) => errors.push(String(e)));
  await page.goto(`${at}/index.html${query}`);
  await page.waitForFunction(() => window.florn && window.florn.state().admitted >= 2, null, { timeout: 60000 });
  return { page, errors };
}
const openLab = async (page, name, nodes) => {
  await page.evaluate((n) => window.florn.loadLab(n), name);
  await until(page, (s) => s.state === "ready" && (nodes === undefined || s.nodes === nodes), 30000, `lab ${name} ready`);
};
async function runToEnd(page, speed = "0") {
  await page.selectOption("#speed", speed);
  await page.click("#run");
  await until(page, (s) => s.state === "ended", 180000, "run ended");
}
async function importModule(page, file) {
  const before = (await state(page)).admitted;
  const [chooser] = await Promise.all([page.waitForEvent("filechooser"), page.click("#import-module")]);
  await chooser.setFiles(join(root, "scenarios/modules", file));
  await until(page, (x) => x.admitted > before, 20000, `${file} admitted`);
}
// Open a scenario file and wait until the page shows its market with this many agents and flows.
async function openScenarioFile(page, path, actors) {
  const [chooser] = await Promise.all([page.waitForEvent("filechooser"), page.click("#open-scenario")]);
  await chooser.setFiles(path);
  // Its actors are listed (the market's chart has no data before the run).
  await page.waitForFunction((n) => document.querySelectorAll("button.actor").length === n, actors, { timeout: 60000 });
  await until(page, (x) => x.state === "ready", 30000, `${path} ready`);
}
// Select a connection by clicking its middle on the canvas (between its two actors).
async function selectLink(page, a, b) {
  const box = await page.locator("#topology").boundingBox();
  const pos = (await state(page)).positions;
  const [x1, y1] = pos[String(a)], [x2, y2] = pos[String(b)];
  await page.mouse.click(box.x + (x1 + x2) / 2, box.y + (y1 + y2) / 2);
}
const cell = async (page, sel) => ((await page.textContent(sel)) || "").trim();
// The catalogue's three words for the way a bar moved (`label.market.direction.*`), read from the
// catalogue and not retyped, so that a word it adds or changes is the check's too.
const catalogue = JSON.parse(await readFile(join(root, "crates/florn-ui-web/catalogue/en.json"), "utf8"));
const directionWords = ["rise", "fall", "unchanged"].map((k) => {
  const w = catalogue[`label.market.direction.${k}`];
  if (!w) throw new Error(`the catalogue has no label.market.direction.${k}`);
  return w;
});
const sha = async (file) => createHash("sha256").update(await readFile(join(root, "scenarios/modules", file))).digest("hex");


// A market of `agents` takers around one venue and one flow, every session at 1 ms (the plan's
// budget case, PR-72): a taker sends an order every `period`, and the flow one every ~1 ms.
async function agentsScenario(agents, end) {
  const hash = await sha("taker.wasm");
  let text = `florn = 1\nname = "budget-market"\ndomains = ["core", "market"]\n\n[time]\ntick = "1ns"\nend = "${end}ns"\n\n[order]\ntie = "by-seed"\nevents-per-instant = 1000000\n\n[seed]\nroot = 1\n\n[limits.default]\nmemory = "2MiB"\n\n[market]\nbar-span = "2000000ns"\n\n[[market.instruments]]\nid = 1\nname = "ACME"\ncurrency = "CR"\nprice-step = "0.01CR"\nmin-price = "0.01CR"\nmax-price = "1000.00CR"\nmodel-price = "100.00CR"\n\n[modules.taker]\nsha256 = "${hash}"\ncontract = "florn:market/agent@0.1.0"\n`;
  const ports = [];
  for (let k = 0; k <= agents; k++) ports.push(`{ id = ${k}, name = "s${k}", type = "market/session" }`);
  text += `\n[[actors]]\nid = 1\nname = "venue"\nkind = "builtin"\nbuiltin = "market/venue"\nports = [${ports.join(", ")}]\n`;
  text += `\n[[actors]]\nid = 2\nname = "flow"\nkind = "builtin"\nbuiltin = "market/flow"\nports = [{ id = 0, name = "venue", type = "market/session" }]\n[actors.config]\nmean-gap = "1000000ns"\nmax-offset = 10\nmax-size = 10\nmarket-orders-per-thousand = 100\nmax-walk = 2\n`;
  text += `\n[[connections]]\nid = 100\nname = "flow"\ntype = "market/session"\nports = ["venue.s0", "flow.venue"]\n[connections.attrs]\nlatency = "1000000ns"\n`;
  for (let k = 0; k < agents; k++) {
    text += `\n[[actors]]\nid = ${3 + k}\nname = "t${k}"\nkind = "module"\nmodule = "taker"\nports = [{ id = 0, name = "venue", type = "market/session" }]\n[actors.config]\nperiod = "${(1 + (k % 5)) * 1000000}ns"\nsize = 1\n`;
    text += `\n[[connections]]\nid = ${101 + k}\nname = "t${k}"\ntype = "market/session"\nports = ["venue.s${k + 1}", "t${k}.venue"]\n[connections.attrs]\nlatency = "1000000ns"\n`;
  }
  return text;
}
// 20 flows with 1,000 resting orders each: the sums' maximum of 20,000 (RFC 015 rule 3), none crossing.
function restingScenario() {
  let text = `florn = 1\nname = "budget-book"\ndomains = ["core", "market"]\n\n[time]\ntick = "1ns"\nend = "300000000ns"\n\n[order]\ntie = "by-seed"\nevents-per-instant = 1000000\n\n[seed]\nroot = 1\n\n[limits.default]\nmemory = "2MiB"\n\n[market]\nbar-span = "100000000ns"\n\n[[market.instruments]]\nid = 1\nname = "ACME"\ncurrency = "CR"\nprice-step = "0.01CR"\nmin-price = "0.01CR"\nmax-price = "1000.00CR"\nmodel-price = "100.00CR"\n`;
  const ports = [];
  for (let k = 0; k < 20; k++) ports.push(`{ id = ${k}, name = "s${k}", type = "market/session" }`);
  text += `\n[[actors]]\nid = 1\nname = "venue"\nkind = "builtin"\nbuiltin = "market/venue"\nports = [${ports.join(", ")}]\n`;
  for (let k = 0; k < 20; k++) {
    text += `\n[[actors]]\nid = ${2 + k}\nname = "f${k}"\nkind = "builtin"\nbuiltin = "market/flow"\nports = [{ id = 0, name = "venue", type = "market/session" }]\n[actors.config]\nmean-gap = "50000ns"\nmax-offset = 1000\nmax-size = 1\nmarket-orders-per-thousand = 0\nmax-walk = 0\n`;
    text += `\n[[connections]]\nid = ${100 + k}\nname = "f${k}"\ntype = "market/session"\nports = ["venue.s${k}", "f${k}.venue"]\n[connections.attrs]\nlatency = "1000000ns"\nmax-resting = 1000\nmax-in-flight = 50\n`;
  }
  return text;
}

for (const name of browsers) {
  const browser = await engines[name].launch();
  const dir = await mkdtemp(join(tmpdir(), "florn-market-"));
  const context = await browser.newContext({ acceptDownloads: true });
  console.log(`\n== ${name} ==`);

  // M1
  try {
    const { page, errors } = await openApp(context);
    await openLab(page, "market-latency");
    await runToEnd(page);
    let s = await state(page);
    check(s.scene === "market" && s.market.bars >= 4 && s.market.agents === 2 && s.market.flows === 1, `${name}: M1 the market opens to its chart with its bars, agents and flow`, { scene: s.scene, market: s.market });
    // The chart is one Tab stop, reached within the bound from the run control (RFC 017 rule 6).
    await page.focus("#run");
    let presses = 0;
    for (; presses < 80; presses++) {
      await page.keyboard.press(tabKey);
      if (await page.evaluate(() => document.activeElement && document.activeElement.id === "topology")) break;
    }
    check(presses < 48, `${name}: M1 the chart is reached by keyboard within 48 presses of the run control`, { presses: presses + 1 });
    // The cursor moves by one bar and the twin table reads the bar at it.
    await page.keyboard.press("Home");
    await sleep(300);
    const first = await cell(page, '#market-twin [data-cell="from"]');
    const way = await cell(page, '#market-twin [data-cell="way"]');
    await page.keyboard.press("ArrowRight");
    await sleep(300);
    const second = await cell(page, '#market-twin [data-cell="from"]');
    check(first !== second && directionWords.some((w) => way.includes(w)), `${name}: M1 the arrow moves the cursor by one bar and the table reads it with the direction in words`, { first, second, way });
    await page.keyboard.press("End");
    await sleep(300);
    s = await state(page);
    check(s.market.cursor !== null, `${name}: M1 End puts the cursor on the last bar`, { cursor: s.market.cursor });
    const live = await cell(page, "#market-live");
    check(/open .* CR/.test(live) && /close/.test(live), `${name}: M1 the cursor's bar is said in the live region`, { live });
    // The ladder and the profit table are document tables with their words; both regions are reachable.
    const ladder = await page.locator('#market-ladder-table [data-cell="side"]').allTextContents();
    check(ladder.some((w) => /^sell/.test(w)) && ladder.some((w) => /^buy/.test(w)), `${name}: M1 the ladder's sides are told in words`, { ladder });
    const pnl = await page.locator('#market-profit-table [data-cell="pnl"]').allTextContents();
    check(pnl.length >= 3 && pnl.every((t) => /\((gain|loss|even)\)/.test(t)), `${name}: M1 a profit and loss is told as gain, loss or even in words`, { pnl });
    // The sessions as the second view, one key away; the venue stands in the middle.
    await page.focus("#topology");
    await page.keyboard.press("t");
    await sleep(500);
    s = await state(page);
    const pos = Object.values(s.positions);
    const venue = s.positions["1"];
    const others = Object.entries(s.positions).filter(([k]) => k !== "1").map(([, p]) => p);
    const mid = [others.reduce((a, p) => a + p[0], 0) / others.length, others.reduce((a, p) => a + p[1], 0) / others.length];
    check(s.scene === "topology" && pos.length === 4 && Math.hypot(venue[0] - mid[0], venue[1] - mid[1]) < 40, `${name}: M1 T shows the sessions' topology with the venue in the middle`, { scene: s.scene, venue, mid });
    await page.keyboard.press("t");
    await sleep(300);
    check((await state(page)).scene === "market", `${name}: M1 T again returns to the chart`, {});
    // The inspectors: the venue and the flow say the model is a model; a session shows the market
    // data's delay, which is its latency and one tick (RFC 016 rule 14).
    await page.click('button.actor[data-actor="1"]');
    await sleep(500);
    check(await page.isVisible("#inspector-statement"), `${name}: M1 the venue's inspector states that the market is a model`, {});
    await page.click('button.actor[data-actor="2"]');
    await sleep(500);
    check(await page.isVisible("#inspector-statement"), `${name}: M1 the flow's inspector states that the market is a model`, {});
    await page.focus("#topology");
    await page.keyboard.press("t");
    await sleep(500);
    await selectLink(page, 1, 4);
    await sleep(500);
    const delay = await cell(page, 'dd[data-inspect="market data delay"]');
    const latency = await cell(page, 'dd[data-inspect="latency"]');
    check(/20 ms/.test(latency) && /20 ms/.test(delay) && delay !== latency, `${name}: M1 a session's inspector shows the market data's delay, its latency and one tick`, { latency, delay });
    check(!(await page.isVisible("#inspector-statement")), `${name}: M1 a session's inspector does not repeat the statement`, {});
    check(errors.length === 0, `${name}: M1 no error of the application in the console`, { errors: errors.slice(0, 3) });
    await page.close();
  } catch (err) {
    check(false, `${name}: M1`, { error: String(err).split("\n").slice(0, 6).join(" | ") });
  }

  // M2: halt, resume and move the model price are interventions of the market's own kinds, applied
  // at the next instant; a price in a message's decoding is an amount, never a count of steps.
  try {
    const { page, errors } = await openApp(context);
    await openLab(page, "market-latency");
    const goTo = async (text, tick) => {
      await page.fill("#goto-tick", String(text));
      await page.click("#goto");
      return until(page, (x) => x.instant >= tick - 1000000 && x.state !== "running", 120000, `at ${text}`);
    };
    await goTo("1s", 1000000000);
    await page.click("#market-halt");
    await goTo("2s", 2000000000);
    let s = await state(page);
    check(s.market.halted && s.interventions === 1 && s.applied === 1, `${name}: M2 Halt trading is applied at the next instant and the ladder says so`, { halted: s.market.halted, interventions: s.interventions, applied: s.applied });
    // The panels follow the model on a tick of 250 ms (`shell_frame`); the word must be there within
    // a second of the model saying so, and how long it took is told.
    const t0 = Date.now();
    let lag = -1;
    while (Date.now() - t0 < 5000) {
      if (/halted/i.test(await cell(page, "#market-ladder"))) {
        lag = Date.now() - t0;
        break;
      }
      await sleep(25);
    }
    const word = await cell(page, "#market-ladder");
    check(lag >= 0 && lag <= 1000, `${name}: M2 the ladder says that trading is halted in words within a second of the model's saying so`, { lag_ms: lag, word: word.slice(-120) });
    await page.click("#market-resume");
    await goTo("3s", 3000000000);
    s = await state(page);
    check(!s.market.halted && s.applied === 2, `${name}: M2 Resume trading opens it again`, { halted: s.market.halted, applied: s.applied });
    const before = s.market.last_price;
    await page.fill("#market-price", "110");
    await page.click("#market-price-go");
    await goTo("4s", 4000000000);
    s = await state(page);
    check(s.applied === 3 && Math.abs(s.market.last_price - before) > 0, `${name}: M2 moving the model price is applied and the flow follows it`, { applied: s.applied, before, after: s.market.last_price });
    await page.fill("#market-price", "5000");
    await page.click("#market-price-go");
    await sleep(500);
    s = await state(page);
    check(s.codes.some((c) => c === "market.price-bounds") && s.interventions === 3, `${name}: M2 a model price outside the instrument's bounds is refused with its code`, { codes: s.codes.slice(-3), interventions: s.interventions });
    // A message to or from the venue decodes with prices as amounts (OBS-006).
    await page.click('input.kind-filter[data-kind="activation"]');
    await sleep(500);
    const rows = page.locator("#timeline li.row");
    const count = await rows.count();
    let decoded = "";
    for (let i = 0; i < Math.min(count, 200) && !/price=\d+\.\d\d CR/.test(decoded); i++) {
      await rows.nth(i).locator("button").first().click();
      await sleep(150);
      if (/Message|メッセージ/.test(await page.textContent("#inspector-kind"))) {
        await sleep(300);
        decoded = (await page.textContent('dd[data-fact="decoded"]')) || "";
      }
    }
    check(/price=\d+\.\d\d CR/.test(decoded) && !/price=\d+ /.test(decoded.replace(/price=\d+\.\d\d CR/g, "")), `${name}: M2 a market message's decoding shows its price as an amount`, { decoded: decoded.slice(0, 160) });
    check(errors.length === 0, `${name}: M2 no error of the application in the console`, { errors: errors.slice(0, 3) });
    await page.close();
  } catch (err) {
    check(false, `${name}: M2`, { error: String(err).split("\n").slice(0, 6).join(" | ") });
  }

  // M3: the market's words are in both languages, and the page switches without a reload.
  try {
    const { page } = await openApp(context);
    await openLab(page, "market-latency");
    await runToEnd(page);
    const en = { view: await cell(page, "#market-view"), halt: await cell(page, "#market-halt"), ladder: await cell(page, "#market-ladder-title") };
    await page.click("#lang-ja");
    await sleep(500);
    const ja = { view: await cell(page, "#market-view"), halt: await cell(page, "#market-halt"), ladder: await cell(page, "#market-ladder-title") };
    check(Object.keys(en).every((k) => en[k] && ja[k] && en[k] !== ja[k] && /[぀-ヿ一-鿿]/.test(ja[k])), `${name}: M3 the market's words change language without a reload`, { en, ja });
    const pnl = await page.locator('#market-profit-table [data-cell="pnl"]').allTextContents();
    check(pnl.length >= 3 && pnl.every((t) => /（(利益|損失|損益なし)）|\((利益|損失|損益なし)\)/.test(t)), `${name}: M3 gain, loss and even are told in Japanese too`, { pnl });
    await page.click("#lang-en");
    await page.close();
  } catch (err) {
    check(false, `${name}: M3`, { error: String(err).split("\n").slice(0, 6).join(" | ") });
  }

  // M4: the export of a run record never crashes the page. `flood`'s record is far beyond what the
  // page assembles; it is refused before any of it is, with its size, and the record without its
  // trace and payloads is offered and written.
  try {
    const { page, errors } = await openApp(context);
    await openLab(page, "flood");
    await runToEnd(page);
    await page.click("#export-record");
    await until(page, (x) => x.codes.includes("export.too-large"), 60000, "the refusal");
    // A wait that times out fails the journey (the catch below says so), not a read at once.
    await page.waitForSelector("#export-lean", { timeout: 10000 });
    const previewShown = await page.isVisible("#export-preview");
    const offered = await page.isVisible("#export-lean");
    const notices = (await page.locator("#notices").textContent()) || "";
    check(!previewShown && offered && /MiB|GiB/.test(notices) && /128/.test(notices), `${name}: M4 flood's record is refused before it is assembled, with its size and the most the page assembles, and the lean one is offered`, { previewShown, offered, notice: notices.slice(0, 220) });
    await page.click("#export-lean");
    await page.waitForSelector("#export-preview", { timeout: 20000 });
    const [download] = await Promise.all([page.waitForEvent("download", { timeout: 30000 }), page.click("#export-confirm")]);
    const file = join(dir, "flood-lean.florn-run");
    await download.saveAs(file);
    const bytes = (await readFile(file)).length;
    check(bytes > 0 && bytes < 1024 * 1024, `${name}: M4 the record without its trace is written, small`, { bytes });
    const alive = await state(page);
    check(alive.state === "ended" && errors.length === 0, `${name}: M4 the page is alive and quiet after the refusal`, { state: alive.state, errors: errors.slice(0, 3) });
    await page.close();
  } catch (err) {
    check(false, `${name}: M4`, { error: String(err).split("\n").slice(0, 6).join(" | ") });
  }

  // M6: what the person asks of the filter replaces the default whole, and a name is not a word.
  try {
    const { page, errors } = await openApp(context);
    await openLab(page, "market-lab");
    // The lab refuses a cancel `order-unknown` shortly before this instant.
    await page.selectOption("#speed", "0");
    await page.fill("#goto-tick", "2044700000");
    await page.click("#goto");
    await until(page, (x) => x.instant >= 2000000000 && x.state === "paused", 120000, "at 2.04 s");
    await sleep(600);
    const refused = async () => (await page.locator("#timeline li.row").allTextContents()).filter((t) => /order-unknown|cancel/i.test(t));
    const before = await refused();
    await page.click('input.kind-filter[data-kind="notice"]');
    await sleep(300);
    await page.click('input.kind-filter[data-kind="notice"]');
    await sleep(600);
    const after = await refused();
    check(before.length === 0 && after.length > 0, `${name}: M6 the filter's first change shows the refused cancels the default hides`, { before: before.length, after: after.slice(-2) });
    check(errors.length === 0, `${name}: M6 no error of the application in the console (filter)`, { errors: errors.slice(0, 3) });
    await page.close();

    // Agents named as words of the market's fixed sets are.
    const named = (await agentsScenario(2, 20000000)).replace(/\bt0\b/g, "open").replace(/\bt1\b/g, "none");
    await writeFile(join(dir, "names.toml"), named);
    const two = await openApp(context);
    await importModule(two.page, "taker.wasm");
    await openScenarioFile(two.page, join(dir, "names.toml"), 4);
    await runToEnd(two.page);
    await two.page.click("#lang-ja");
    // In Japanese the inspector's fields are named in Japanese: the catalogue's words for them.
    const ja = JSON.parse(await readFile(join(root, "crates/florn-ui-web/catalogue/ja.json"), "utf8"));
    const label = (k) => {
      const w = ja[`label.inspect.market.${k}`] || ja[`label.inspect.${k}`];
      if (!w) throw new Error(`the catalogue has no label for ${k}`);
      return w;
    };
    const field = (k) => two.page.locator(`#inspector-inspection dd[data-inspect="${label(k)}"]`);
    await two.page.click('button.actor[data-actor="1"]');
    await field("sessions").locator("td").first().waitFor({ timeout: 30000 });
    await sleep(600);
    const cells = (await field("sessions").locator("td").allTextContents()).map((t) => t.trim());
    check(["open", "none", "flow"].every((n) => cells.includes(n)), `${name}: M6 names a scenario declares are shown as written in Japanese`, { cells: cells.slice(0, 12) });
    await two.page.click('button.actor[data-actor="2"]');
    await field("max-offset").waitFor({ timeout: 30000 });
    await sleep(600);
    const offset = ((await field("max-offset").textContent()) || "").trim();
    const walk = ((await field("max-walk").textContent()) || "").trim();
    check(offset === "0.10 CR" && walk === "0.02 CR", `${name}: M6 the flow's largest offset and step are amounts`, { offset, walk });
    check(two.errors.length === 0, `${name}: M6 no error of the application in the console (names)`, { errors: two.errors.slice(0, 3) });
    await two.page.close();
  } catch (err) {
    check(false, `${name}: M6`, { error: String(err).split("\n").slice(0, 6).join(" | ") });
  }

  // M7: a drop found on the last turn before a stop is told by that turn, for the run's log and
  // the page's count, and the chart is filled. "Go to 1s" drops display samples only, at its
  // end. (Each turn's own sending is held by test-worker.mjs, since here a later turn sends what
  // an earlier one left; the chart's fill no longer waits for the notice, PR-77d.)
  try {
    await writeFile(join(dir, "dense.toml"), await agentsScenario(50, 20000000000));
    const { page, errors } = await openApp(context);
    await importModule(page, "taker.wasm");
    await openScenarioFile(page, join(dir, "dense.toml"), 52);
    await page.selectOption("#speed", "0");
    await page.fill("#goto-tick", "1s");
    await page.click("#goto");
    await until(page, (x) => x.instant >= 990000000 && x.state === "paused", 300000, "Go to 1 s");
    // Nothing is asked of the page after the stop. 500 spans of 2 ms; nearly all have a trade.
    let waited = null;
    try {
      await until(page, (x) => x.dropped > 0 && x.market && x.market.incomplete === false && x.market.closed >= 450, 60000, "the drop told and the chart filled");
    } catch (err) {
      waited = String(err).split("\n")[0].slice(0, 80);
    }
    const s = await state(page);
    check(waited === null, `${name}: M7 after a stop the page knows of the last turn's drop and the chart holds the bars of the run`, { dropped: s.dropped, closed: s.market && s.market.closed, trades: s.market && s.market.trades, incomplete: s.market && s.market.incomplete, records: s.records });
    check(errors.length === 0, `${name}: M7 no error of the application in the console`, { errors: errors.slice(0, 3) });
    await page.close();
  } catch (err) {
    check(false, `${name}: M7`, { error: String(err).split("\n").slice(0, 6).join(" | ") });
  }

  // M8: the stream says its own continuity (RFC 005 rule 14, version 3).
  const settled = async (page) => {
    let last = "";
    for (let same = 0; same < 4; ) {
      await sleep(250);
      const s = await state(page);
      const now = JSON.stringify([s.instant, s.records, s.market, s.dropped]);
      same = now === last ? same + 1 : 0;
      last = now;
    }
    return state(page);
  };
  const whole = async (page) => {
    await page.focus("#topology");
    await page.keyboard.press("f");
    return settled(page);
  };
  // What a run that does not arrive is waiting for: whether it still moves, whether the worker
  // answers and its timer still fires (`slices` grows), and whether the page still draws.
  const liveness = (page) =>
    page.evaluate(async () => {
      const within = (promise, otherwise) => Promise.race([promise, new Promise((r) => setTimeout(() => r(otherwise), 5000))]);
      const worker = async () => {
        const p = await within(window.florn.profile(), null);
        return p && { slices: p.slices, longest_slice_ms: p.longest_slice_ms, controls: p.controls };
      };
      const seen = async () => ({ instant: window.florn.state().instant, replies: window.florn.state().replies, worker: await worker() });
      const before = await seen();
      await new Promise((r) => setTimeout(r, 5000));
      const after = await seen();
      const frames = await within(new Promise((r) => requestAnimationFrame(() => r(true))), false);
      return { before, after, frames, visibility: document.visibilityState };
    });
  const goTo = async (page, ns, who = "the page") => {
    await page.selectOption("#speed", "0");
    await page.fill("#goto-tick", `${ns}ns`);
    await page.click("#goto");
    try {
      await until(page, (x) => x.instant === ns && x.state !== "running", 300000, `${who}: Go to ${ns} ns`);
    } catch (err) {
      throw new Error(`${err.message} ${JSON.stringify(await liveness(page))}`);
    }
  };
  // Every stop of the chart's cursor as its table reads it, from the first to the last.
  const chartRows = (page) =>
    page.evaluate(async () => {
      const canvas = document.querySelector("#topology");
      canvas.focus();
      const frame = () => new Promise((r) => requestAnimationFrame(() => r()));
      const key = async (k) => {
        canvas.dispatchEvent(new KeyboardEvent("keydown", { key: k, bubbles: true }));
        await new Promise((r) => setTimeout(r, 0));
      };
      const read = () => {
        const tr = document.querySelector("#market-twin tbody tr");
        return tr && { kind: tr.dataset.bar, cells: [...tr.querySelectorAll("td")].map((t) => t.textContent.trim()) };
      };
      const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
      await key("Home");
      await frame();
      const rows = [read()];
      for (let i = 0; i < 20000; i++) {
        await key("ArrowRight");
        if (same(read(), rows[rows.length - 1])) {
          await frame();
          if (same(read(), rows[rows.length - 1])) break;
        }
        rows.push(read());
      }
      return rows.filter(Boolean);
    });
  const text = async (page, sel) => ((await page.textContent(sel).catch(() => "")) || "").trim();
  // The preview of "Export run record": what it says is left out, if anything.
  const previewOfRecord = async (page) => {
    await page.click("#export-record");
    await page.waitForSelector("#export-preview", { timeout: 30000 });
    return { said: await text(page, "#preview-left-out") };
  };
  // Confirm the preview on show and read what is written.
  const confirmed = async (page) => {
    const [download] = await Promise.all([page.waitForEvent("download", { timeout: 60000 }), page.click("#export-confirm")]);
    return readFile(await download.path());
  };
  // What a row's time says, in seconds.
  const seconds = (text) => parseFloat(text.replace(/[^0-9.]/g, "")) * ({ ns: 1e-9, "µs": 1e-6, us: 1e-6, ms: 1e-3, s: 1 }[text.trim().split(/\s+/).pop()] ?? 1);
  // The rows that say "no trade" over a bar the other chart has, and the bars it has otherwise.
  const against = (got, want) => {
    const bars = new Map(want.filter((r) => r.kind === "yes").map((r) => [r.cells[0], JSON.stringify(r.cells)]));
    const starts = [...bars.keys()].map(seconds);
    return {
      falseNone: got.filter((r) => r.kind === "no" && starts.some((t) => t >= seconds(r.cells[0]) && t < seconds(r.cells[1]))).map((r) => r.cells.slice(0, 3)),
      wrongBars: got.filter((r) => r.kind === "yes" && bars.get(r.cells[0]) !== JSON.stringify(r.cells)).length,
      notHeld: got.filter((r) => r.kind === "not-held").length,
      bars: got.filter((r) => r.kind === "yes").length,
      want: bars.size,
    };
  };
  // A run not drawn for three seconds, drawn again and paused; then `act`, at once, while the
  // lost part is being read back from the trace.
  const lostThen = async (page, act) => {
    await page.selectOption("#speed", "0");
    await page.click("#run");
    await sleep(800);
    await page.evaluate(() => window.holdFrames());
    await sleep(3000);
    // Paused before it draws again: what the ring lost is then the run's latest part.
    await page.evaluate(() => document.querySelector("#pause").click());
    await sleep(300);
    await page.evaluate(() => window.releaseFrames());
    await sleep(30);
    if (act.startsWith("Step ×")) {
      // Events one by one, which stops within an instant, then to the instant's end.
      for (let i = 0; i < Number(act.slice("Step ×".length)); i++) {
        await page.click("#step");
        await sleep(40);
      }
      await page.selectOption("#step-unit", "instant");
      await page.click("#step");
    } else if (act === "Step to here") {
      await page.locator("#timeline button.step-to").last().click();
    } else {
      await page.click("#branch");
    }
    await sleep(1000);
  };
  // On to a tick just past where `act` left the run. "Go to" handles what is before its tick, so
  // the run compared with it holds the same events; and it ends on an instant boundary, where
  // the act may not have (a step of one instant from a boundary handles one event of the next).
  const past = async (page) => goTo(page, (await state(page)).instant + 1000000, "the page after the act");
  // A square wave that moves every 0.7 s, read by two voltmeters each 1 ms, so that an instant
  // has two events and one of them can be stepped alone.
  const squareWave = async (end) => {
    const diode = (await readFile(join(root, "scenarios/diode-clip.toml"), "utf8")).split("[[changes]]")[0];
    const meter = '[[actors]]\nid = 5\nname = "vm2"\nkind = "builtin"\nbuiltin = "circuit/voltmeter"\nports = [{ id = 0, name = "p", type = "circuit/pin" }, { id = 1, name = "n", type = "circuit/pin" }]\n[actors.config]\nperiod = "1ms"\n\n';
    let text = diode
      .replace(/^end = .*$/m, `end = "${end}ns"`)
      .replace('period = "10us"', 'period = "1ms"')
      .replace("[[connections]]\nid = 100", `${meter}[[connections]]\nid = 100`)
      .replace('"d.a", "vm.p"]', '"d.a", "vm.p", "vm2.p"]')
      .replace('"d.k", "vm.n"]', '"d.k", "vm.n", "vm2.n"]');
    for (let k = 1; k * 700000000 < end; k++) text += `[[changes]]\nat = "${k * 700000000}ns"\ntarget = "world:circuit"\n[changes.payload]\nactor = 1\nv = "${k % 2 ? "-5V" : "5V"}"\n\n`;
    return text;
  };
  const square = join(dir, "square.toml");
  await writeFile(square, await squareWave(600000000000));
  // The motor lab for three minutes: a circuit, whose view asks the Host for nothing by itself.
  const circuit = join(dir, "circuit.toml");
  await writeFile(circuit, (await readFile(join(root, "scenarios/motor-lab.toml"), "utf8")).replace(/^end = .*$/m, 'end = "180000000000ns"'));
  const long = join(dir, "long.toml");
  await writeFile(long, (await readFile(join(root, "scenarios/market-lab.toml"), "utf8")).replace(/^end = .*$/m, 'end = "1800000000000ns"'));
  // A run that stops inside an instant (PR-77h): `agent-fault-stop` with a second faulting agent on
  // the same timers, its stop at 30 s and its orders twenty times as often, so that a page that does
  // not draw loses samples before the stop.
  const stopped = join(dir, "stopped.toml");
  {
    const swap = (text, was, is) => {
      if (!text.includes(was)) throw new Error(`agent-fault-stop.toml has no ${was}`);
      return text.replace(was, is);
    };
    let t = await readFile(join(root, "scenarios/agent-fault-stop.toml"), "utf8");
    t = swap(t, 'end = "1000000000ns"', 'end = "60000000000ns"');
    t = swap(t, 'mean-gap = "5000000ns"', 'mean-gap = "250000ns"');
    t = swap(t, 'after = "100000000ns"', 'after = "30000000000ns"');
    t = swap(t, '{ id = 1, name = "s1", type = "market/session" }]', '{ id = 1, name = "s1", type = "market/session" }, { id = 2, name = "s2", type = "market/session" }]');
    const faulter = t.slice(t.indexOf("[[actors]]\nid = 3"), t.indexOf("[[connections]]\nid = 100"));
    t = swap(t, faulter, faulter + swap(faulter, 'id = 3\nname = "faulter"', 'id = 4\nname = "second"'));
    t += '\n[[connections]]\nid = 102\nname = "second"\ntype = "market/session"\nports = ["venue.s2", "second.venue"]\n[connections.attrs]\nlatency = "1000000ns"\n';
    await writeFile(stopped, t);
  }
  for (const [kind, at] of [["shared", origin], ["messages", plain.origin]]) {
    const under = `${name}: M8 (${kind})`;
    // Every advice of a run ended inside an instant can be followed (PR-77h; RFC 009, RFC 017
    // rule 3): neither Step, which begins a new run, nor a later stop, which does not come.
    try {
      const faulted = async () => {
        const app = await openApp(context, "?sw=0", { at, init: holdFrames });
        // The words are read in both languages: an earlier check's choice is not relied on.
        await app.page.click("#lang-en");
        await importModule(app.page, "agent_fault.wasm");
        await openScenarioFile(app.page, stopped, 4);
        await app.page.selectOption("#speed", "0");
        return app;
      };
      const inJapanese = async (page, sel) => {
        await page.click("#lang-ja");
        await sleep(300);
        const said = await text(page, sel);
        await page.click("#lang-en");
        await sleep(300);
        return said;
      };
      const drawn = await faulted();
      await drawn.page.click("#run");
      await until(drawn.page, (x) => x.state === "ended", 180000, "the run stopped");
      await settled(drawn.page);
      const first = await previewOfRecord(drawn.page);
      const ja = await inJapanese(drawn.page, "#preview-left-out");
      check(/ended inside an instant/.test(first.said) && /Write the file/.test(first.said) && /Go to…/.test(first.said) && !/Step/.test(first.said), `${under} a run ended inside an instant: the export's advice does not say to press Step`, { said: first.said });
      check(/時点の途中で終了/.test(ja) && /ファイルを書き出す/.test(ja) && /時刻へ移動…/.test(ja) && !/ステップ/.test(ja), `${under} a run ended inside an instant: the export's advice in Japanese`, { said: ja });
      // Both acts the advice names: the file as it is, and an earlier time with its trace.
      const lean = await confirmed(drawn.page);
      await goTo(drawn.page, 20000000000, "the stopped run, moved back");
      const earlier = await previewOfRecord(drawn.page);
      const full = await confirmed(drawn.page);
      check(!lean.includes("trace/0.bin") && earlier.said === "" && full.includes("trace/0.bin"), `${under} a run ended inside an instant: both acts of the advice keep what it says`, { lean: lean.length, said: earlier.said, full: full.length });
      // A preview left open while the run comes to its stop: opened inside an instant of the
      // paused run, which has the other advice.
      let paused = { said: "" };
      for (let i = 0; i < 40 && !paused.said; i++) {
        await drawn.page.click("#step");
        await settled(drawn.page);
        paused = await previewOfRecord(drawn.page);
        if (!paused.said) await drawn.page.click("#export-cancel");
      }
      await drawn.page.click("#run");
      await until(drawn.page, (x) => x.state === "ended", 180000, "the run stopped again");
      await settled(drawn.page);
      const open_ = await text(drawn.page, "#preview-left-out");
      check(/one instant/.test(paused.said) && /ended inside an instant/.test(open_) && !/Step/.test(open_), `${under} a run ended inside an instant: a preview open as it stops changes its advice`, { paused: paused.said, stopped: open_ });
      await drawn.page.click("#export-cancel");
      check(drawn.errors.length === 0, `${under} no error of the application in the console (a stopped run's export)`, { errors: drawn.errors.slice(0, 3) });
      await drawn.page.close();

      const { page, errors } = await faulted();
      await page.click("#run");
      await sleep(100);
      await page.evaluate(() => window.holdFrames());
      await until(page, (x) => x.state === "ended", 180000, "the run stopped, not drawn");
      await page.evaluate(() => window.releaseFrames());
      const lost = await settled(page);
      const note = await text(page, "#market-incomplete");
      const noteJa = await inJapanese(page, "#market-incomplete");
      check(lost.dropped > 0 && lost.market.incomplete && /ended inside an instant/.test(note) && /Go to…/.test(note) && !/when the run stops/.test(note), `${under} a run ended inside an instant: the chart's note promises no fill at a stop`, { dropped: lost.dropped, incomplete: lost.market.incomplete, note });
      check(/時点の途中で終了/.test(noteJa) && /時刻へ移動…/.test(noteJa) && !/止まると/.test(noteJa), `${under} a run ended inside an instant: the chart's note in Japanese`, { note: noteJa });
      await goTo(page, 20000000000, "the run lost in, moved back");
      await until(page, (x) => x.state !== "running" && !x.market.filling && !x.market.incomplete, 120000, "the lost part is read");
      const got = await whole(page);
      const rows = await chartRows(page);
      const fresh = await faulted();
      await goTo(fresh.page, 20000000000, "the run compared with");
      await whole(fresh.page);
      const seen = against(rows, await chartRows(fresh.page));
      check(seen.falseNone.length === 0 && seen.wrongBars === 0 && seen.notHeld === 0 && seen.bars === seen.want && (await text(page, "#market-incomplete")) === "", `${under} a run ended inside an instant: going to an earlier time fills what was lost, as the note says`, { ...seen, falseNone: seen.falseNone.slice(0, 3), instant: got.instant, dropped: got.dropped });
      check(errors.length === 0, `${under} no error of the application in the console (a stopped run's note)`, { errors: errors.slice(0, 3) });
      await page.close();
      await fresh.page.close();
    } catch (err) {
      check(false, `${under} a run ended inside an instant`, { error: String(err).split("\n").slice(0, 6).join(" | ") });
    }
    // Without the service worker: it adds the isolation headers to the pages after the first.
    const opened = async () => {
      const app = await openApp(context, "?sw=0", { at, init: holdFrames });
      for (const m of ["market_maker.wasm", "trend_follower.wasm"]) await importModule(app.page, m);
      await openScenarioFile(app.page, long, 5);
      return app;
    };
    const figures = (s) => ({ state: s.state, instant: s.instant, bars: s.market.bars, closed: s.market.closed, trades: s.market.trades, incomplete: s.market.incomplete, dropped: s.dropped, transport: s.transport });
    // Not drawn for three seconds of a run, then paused.
    try {
      const { page, errors } = await opened();
      await page.selectOption("#speed", "0");
      await page.click("#run");
      await sleep(1500);
      await page.evaluate(() => window.holdFrames());
      await sleep(3000);
      await page.evaluate(() => window.releaseFrames());
      await sleep(500);
      if ((await state(page)).state === "running") await page.click("#pause");
      await until(page, (x) => x.state !== "running", 60000, "stopped");
      const got = await whole(page);
      const fresh = await opened();
      await goTo(fresh.page, got.instant, "the run compared with");
      const want = await whole(fresh.page);
      check(got.transport === kind && got.dropped > 0 && got.market.closed === want.market.closed && got.market.trades === want.market.trades && !got.market.incomplete, `${under} a page that did not draw for a while holds every bar of the run after the stop`, { got: figures(got), want: figures(want) });
      check(errors.length === 0, `${under} no error of the application in the console (not drawn)`, { errors: errors.slice(0, 3) });
      await page.close();
      await fresh.page.close();
    } catch (err) {
      check(false, `${under} not drawn`, { error: String(err).split("\n").slice(0, 6).join(" | ") });
    }
    // A run that ends while the page does not draw, in a view that asks for nothing by itself:
    // the loss is seen in what is read at last, and the fill's questions must go out from there.
    try {
      const { page, errors } = await openApp(context, "?sw=0", { at, init: holdFrames });
      await importModule(page, "pid.wasm");
      const [chooser] = await Promise.all([page.waitForEvent("filechooser"), page.click("#open-scenario")]);
      await chooser.setFiles(circuit);
      await until(page, (x) => x.state === "ready" && x.scene === "schematic", 30000, "the circuit ready");
      await page.evaluate(() => window.holdFrames());
      await page.selectOption("#speed", "0");
      await page.click("#run");
      await until(page, (x) => x.state === "ended", 300000, "the circuit's run ended");
      // The timeline has read the trace, and nothing more is on its way.
      let read = -1;
      for (let same = 0; same < 4; ) {
        await sleep(500);
        const now = (await state(page)).timeline;
        same = now === read ? same + 1 : 0;
        read = now;
      }
      await page.evaluate(() => window.releaseFrames());
      const full = (x) => x.plots && x.plots.rows.length > 0 && x.plots.rows.every((r) => r.at >= 179000000000);
      let waited = null;
      try {
        await until(page, (x) => x.dropped > 0 && full(x), 60000, "the plots filled");
      } catch (err) {
        waited = String(err).split("\n")[0].slice(0, 80);
      }
      const s = await state(page);
      check(s.transport === kind && waited === null, `${under} a circuit's run that ended while the page did not draw is filled to its end`, { dropped: s.dropped, at: s.plots && s.plots.rows.map((r) => r.at), transport: s.transport });
      check(errors.length === 0, `${under} no error of the application in the console (circuit)`, { errors: errors.slice(0, 3) });
      await page.close();
    } catch (err) {
      check(false, `${under} circuit`, { error: String(err).split("\n").slice(0, 6).join(" | ") });
    }
    // Reset while what the display wrote of the old run is still unread.
    try {
      const { page, errors } = await opened();
      await page.selectOption("#speed", "0");
      await page.click("#run");
      await sleep(500);
      await page.evaluate(() => window.holdFrames());
      await sleep(1000);
      await page.click("#reset");
      await until(page, (x) => x.instant === 0 && x.state === "paused", 60000, "the new run");
      await page.evaluate(() => window.releaseFrames());
      const s = await settled(page);
      check(s.market.bars === 0 && s.dropped === 0, `${under} after Reset the new run holds nothing of the old one, nor its drops`, figures(s));
      await goTo(page, 30000000000);
      const later = await settled(page);
      // At 30 s exactly the thirtieth span is still the one in progress.
      check(later.transport === kind && later.market.bars === 30 && later.market.closed === 29 && !later.market.incomplete, `${under} and it goes on whole`, figures(later));
      // Opening a scenario over the paused run is refused: the page stays as it is.
      const [chooser] = await Promise.all([page.waitForEvent("filechooser"), page.click("#open-scenario")]);
      // The code is the load's own: no window of the trace was refused before it.
      check(!(later.codes || []).includes("control.not-now"), `${under} nothing was refused before the open`, { codes: later.codes });
      await chooser.setFiles(join(root, "scenarios/market-lab.toml"));
      await until(page, (x) => (x.codes || []).includes("control.not-now"), 30000, "the load is refused");
      const after = await settled(page);
      check(after.market.bars === later.market.bars && after.market.closed === later.market.closed && after.timeline >= later.timeline, `${under} a refused open changes neither the chart nor the timeline`, { before: figures(later), after: figures(after), timeline: [later.timeline, after.timeline] });
      check(errors.length === 0, `${under} no error of the application in the console (Reset and open)`, { errors: errors.slice(0, 3) });
      await page.close();
    } catch (err) {
      check(false, `${under} Reset and open`, { error: String(err).split("\n").slice(0, 6).join(" | ") });
    }
    // Fit before the run.
    try {
      const { page } = await opened();
      await page.focus("#topology");
      await page.keyboard.press("f");
      await page.selectOption("#speed", "0");
      await page.click("#run");
      await until(page, (x) => x.instant > 200000000000, 120000, "200 s of the run");
      if ((await state(page)).state === "running") await page.click("#pause");
      await until(page, (x) => x.state !== "running", 60000, "stopped");
      const s = await settled(page);
      check(s.plots.from === 0 && s.market.shown === s.market.bars, `${under} a Fit before the run is kept: the window holds the whole run`, { from: s.plots.from, shown: s.market.shown, bars: s.market.bars });
      await page.close();
    } catch (err) {
      check(false, `${under} Fit`, { error: String(err).split("\n").slice(0, 6).join(" | ") });
    }
    // A fill ends only when it has read what was lost (PR-77e; RFC 017 rule 3): the person steps,
    // steps back to a row, or branches while the lost part is being read back.
    for (const act of ["Step ×5", "Step ×12", "Step to here", "Branch from here"]) {
      try {
        const { page, errors } = await opened();
        if (act === "Branch from here") await page.click("#select-world");
        await lostThen(page, act);
        await past(page);
        await until(page, (x) => x.state !== "running" && !x.market.filling && !x.market.incomplete, 120000, "the lost part is read");
        const got = await whole(page);
        const rows = await chartRows(page);
        const fresh = await opened();
        await goTo(fresh.page, got.instant, "the run compared with");
        await whole(fresh.page);
        const seen = against(rows, await chartRows(fresh.page));
        const truthful = got.dropped > 0 && seen.falseNone.length === 0 && seen.wrongBars === 0;
        // After a branch the parent's lost spans can never be read again: not held, and said so.
        const whole_ = act === "Branch from here" ? seen.notHeld > 0 && seen.bars < seen.want : seen.notHeld === 0 && seen.bars === seen.want;
        check(truthful && whole_, `${under} ${act} during the fill leaves no lost span as "no trade"`, { ...seen, falseNone: seen.falseNone.slice(0, 3), got: figures(got) });
        if (act === "Branch from here") {
          // The parent's record is kept unasked, and the Host no longer held its first records.
          const kept = await text(page, "#parent-left-out");
          const preview = await previewOfRecord(page);
          await page.click("#export-cancel");
          check(/without its trace|トレースなし/.test(kept) && /from the start are not held|最初からのレコード/.test(preview.said), `${under} after a branch the parent's record and the branch's preview say they have no trace`, { kept, said: preview.said });
        }
        check(errors.length === 0, `${under} no error of the application in the console (${act})`, { errors: errors.slice(0, 3) });
        await page.close();
        await fresh.page.close();
      } catch (err) {
        check(false, `${under} ${act} during the fill`, { error: String(err).split("\n").slice(0, 6).join(" | ") });
      }
    }
    // What an export leaves out is said before it is written (PR-77f; RFC 009): inside an
    // instant, and how to keep it.
    try {
      const { page, errors } = await opened();
      await goTo(page, 60000000000);
      await page.click("#step");
      await settled(page);
      const inside = await previewOfRecord(page);
      const lean = await confirmed(page);
      check(/inside an instant|時点の途中/.test(inside.said) && /one instant|時点1つ/.test(inside.said) && !lean.includes("trace/0.bin"), `${under} an export inside an instant says it has no trace, and why`, { said: inside.said, bytes: lean.length });
      await page.selectOption("#step-unit", "instant");
      await page.click("#step");
      await settled(page);
      const after = await previewOfRecord(page);
      const full = await confirmed(page);
      check(after.said === "" && full.includes("trace/0.bin"), `${under} with the instant completed the record has its trace`, { said: after.said, bytes: full.length });
      check(errors.length === 0, `${under} no error of the application in the console (export)`, { errors: errors.slice(0, 3) });
      await page.close();
    } catch (err) {
      check(false, `${under} export inside an instant`, { error: String(err).split("\n").slice(0, 6).join(" | ") });
    }
    // A run continued from a checkpoint file reads its own records back (PR-77f). Resumed before
    // the 10,000th event, so that the Host's own first checkpoint comes later, and not drawn from
    // the start, so that what is lost begins at the resume point.
    try {
      const first = await opened();
      await goTo(first.page, 100000000);
      await first.page.click("#select-world");
      const had = (await state(first.page)).checkpoints.length;
      await first.page.click("#take-checkpoint");
      const taken = await until(first.page, (x) => x.checkpoints.length > had, 20000, "a checkpoint");
      const [download] = await Promise.all([
        first.page.waitForEvent("download", { timeout: 30000 }),
        (async () => {
          await first.page.click(`#checkpoints li[data-index="${taken.checkpoints.length - 1}"] .export-checkpoint`);
          await first.page.waitForSelector("#export-preview", { timeout: 10000 });
          await first.page.click("#export-confirm");
        })(),
      ]);
      const file = join(dir, `${name}-${kind}-100ms.florn-checkpoint`);
      await download.saveAs(file);
      await first.page.close();
      const { page, errors } = await opened();
      const [chooser] = await Promise.all([page.waitForEvent("filechooser"), page.click("#load-checkpoint")]);
      await chooser.setFiles(file);
      const loaded = await until(page, (x) => x.state === "paused" && x.now >= 90000000, 60000, "loaded");
      await settled(page);
      const line = await text(page, "#status-instant");
      check((await state(page)).instant === loaded.now && line.replace(/[^0-9]/g, "").startsWith(`${loaded.now}`), `${under} a loaded checkpoint stands at its instant in the status line`, { line, now: loaded.now });
      await page.selectOption("#speed", "0");
      await page.evaluate(() => window.holdFrames());
      await page.click("#run");
      await sleep(3000);
      await page.evaluate(() => document.querySelector("#pause").click());
      await sleep(300);
      await page.evaluate(() => window.releaseFrames());
      await past(page);
      await until(page, (x) => x.state !== "running" && !x.market.filling && !x.market.incomplete, 120000, "the lost part is read");
      const got = await whole(page);
      const rows = await chartRows(page);
      const fresh = await opened();
      await goTo(fresh.page, got.instant, "the run compared with");
      await whole(fresh.page);
      const want = await chartRows(fresh.page);
      // What was before the resume point the chart never had; everything from it on it reads.
      const from = (list) => list.filter((r) => seconds(r.cells[0]) >= 1);
      const seen = against(from(rows), from(want));
      check(got.dropped > 0 && seen.falseNone.length === 0 && seen.wrongBars === 0 && seen.notHeld === 0 && seen.bars === seen.want, `${under} after a loaded checkpoint a lost part is read back from the resume point`, { ...seen, falseNone: seen.falseNone.slice(0, 3), got: figures(got) });
      check(errors.length === 0, `${under} no error of the application in the console (resumed)`, { errors: errors.slice(0, 3) });
      await page.close();
      await fresh.page.close();
    } catch (err) {
      check(false, `${under} a resumed run`, { error: String(err).split("\n").slice(0, 6).join(" | ") });
    }
    // The plots share the fill. Shared memory only: a ring that is full loses the latest, which
    // is what the plots hold; a message queue loses the oldest, which they let go anyway.
    if (kind === "shared") {
      try {
        const opened_ = async () => {
          const app = await openApp(context, "?sw=0", { at, init: holdFrames });
          const [chooser] = await Promise.all([app.page.waitForEvent("filechooser"), app.page.click("#open-scenario")]);
          await chooser.setFiles(square);
          await until(app.page, (x) => x.state === "ready" && x.scene === "schematic", 60000, "the circuit ready");
          return app;
        };
        const stood = async (page) => {
          let last = "";
          for (let same = 0; same < 4; ) {
            await sleep(500);
            const s = await state(page);
            const now = JSON.stringify([s.instant, s.records, s.dropped, s.plots.held]);
            same = now === last ? same + 1 : 0;
            last = now;
          }
          return state(page);
        };
        const { page, errors } = await opened_();
        await lostThen(page, "Step ×12");
        await past(page);
        const got = await stood(page);
        const fresh = await opened_();
        await goTo(fresh.page, got.instant, "the run compared with");
        const want = await stood(fresh.page);
        check(got.dropped > 0 && want.plots.held.some((h) => h[0] === 4096) && JSON.stringify(got.plots.held) === JSON.stringify(want.plots.held), `${under} Step during the fill leaves the plots with every sample of the signal`, { dropped: got.dropped, got: got.plots.held, want: want.plots.held });
        check(errors.length === 0, `${under} no error of the application in the console (plots)`, { errors: errors.slice(0, 3) });
        await page.close();
        await fresh.page.close();
      } catch (err) {
        check(false, `${under} the plots`, { error: String(err).split("\n").slice(0, 6).join(" | ") });
      }
    }
  }

  // M5: the budgets, in a context of their own after the rest (a market of 50 agents is a load).
  const heavy = await browser.newContext({ acceptDownloads: true });
  try {
    await writeFile(join(dir, "agents.toml"), await agentsScenario(50, 6000000000));
    const { page, errors } = await openApp(heavy);
    await importModule(page, "taker.wasm");
    await openScenarioFile(page, join(dir, "agents.toml"), 52);
    let s = await state(page);
    check(s.state === "ready", `${name}: M5 the market of 50 agents opens`, { state: s.state });
    // The draw budget (RFC 017 rule 14, item 7): the chart while the run goes, then the sessions' star.
    await page.evaluate(() => window.florn.profile(true));
    const runStarted = Date.now();
    // At 100,000 ticks a second (the speed this run had in CI) a bar of 10 ms took 100 s of the clock
    // and WebKit had not reached its second at 120 s: the pace, not slowness (the worker used 6 ms of
    // 5 s). The unlimited speed is the harder case for the draw: the display's samples come as fast
    // as the worker makes them. The draw's 95th percentile is read while the run goes, and its largest
    // value stands.
    await page.selectOption("#speed", "0");
    await page.click("#run");
    let duringP95 = 0;
    let polls = 0;
    for (;;) {
      const x = await state(page);
      if (x.state === "running") {
        polls += 1;
        duringP95 = Math.max(duringP95, x.frame_p95_ms);
      }
      if (x.state === "ended") break;
      if (Date.now() - runStarted > 600000) throw new Error(`the 50 agents' run did not end within 600 s: ${JSON.stringify({ instant: x.instant, records: x.records })}`);
      await sleep(500);
    }
    const prof = await page.evaluate(() => window.florn.profile(true));
    // The run has stopped: the chart is filled from the run's trace, and the Host's memory for it
    // stays within what the go-back is bound to (the fill reads windows; it holds no second copy).
    await page.evaluate(() => window.florn.memory(true));
    const levelFill = await page.evaluate(() => window.florn.memory());
    const filledFrom = Date.now();
    await until(page, (x) => x.market && x.market.incomplete === false, 300000, "the chart is filled once the run has stopped");
    const filledIn = Date.now() - filledFrom;
    const peakFill = await page.evaluate(() => window.florn.memory());
    s = await state(page);
    console.log(JSON.stringify({ observation: `${name}: M5 the 50 agents' run to its end`, ok: true, seconds: Math.round((Date.now() - runStarted) / 100) / 10, instant: s.instant, records: s.records, bars_the_chart_holds: s.market && s.market.bars, dropped: s.dropped, polls_while_running: polls, filled_in_ms: filledIn, worker_ms: Object.fromEntries(Object.entries(prof).map(([k, v]) => [k, Math.round(v * 10) / 10])) }));
    // 6 s of a market with bars of 2 ms: 3,000 spans, fewer than the ring holds, and nearly all have
    // a trade among 50 agents; a chart emptier than the run (it held 0 or 1) is the defect.
    check(s.market.closed >= 2700 && s.market.trades > 0, `${name}: M5 the chart of a stopped run holds the bars of the whole run, not those the display kept`, { closed: s.market.closed, trades: s.market.trades, dropped: s.dropped });
    check(peakFill.peak <= 1.5 * levelFill.total, `${name}: M5 the fill's peak is within 1.5 times what the run holds`, { level_mib: Math.round(levelFill.total / 1048576), peak_mib: Math.round(peakFill.peak / 1048576) });
    check(polls >= 3 && duringP95 <= 8, `${name}: M5 the draw while the 50 agents run at the unlimited speed is within 8 ms at the 95th percentile, read at least three times`, { p95_largest: duringP95, polls });
    await sleep(3500);
    s = await state(page);
    check(s.scene === "market" && s.frame_p95_ms <= 8, `${name}: M5 the draw of the chart with 50 agents is within 8 ms at the 95th percentile`, { p95: s.frame_p95_ms, median: s.frame_median_ms, agents: s.market.agents });
    await page.focus("#topology");
    await page.keyboard.press("t");
    await sleep(3500);
    s = await state(page);
    check(s.scene === "topology" && s.frame_p95_ms <= 8, `${name}: M5 the draw of the sessions' star of 52 actors is within 8 ms at the 95th percentile`, { p95: s.frame_p95_ms, median: s.frame_median_ms, nodes: s.nodes });
    await page.keyboard.press("t");
    // The peak of a go-back (RFC 015 rule 14): the Host holds the run twice for a moment.
    await page.evaluate(() => window.florn.memory(true));
    const level = await page.evaluate(() => window.florn.memory());
    await page.fill("#goto-tick", "100ms");
    await page.click("#goto");
    await until(page, (x) => x.instant >= 99000000 && x.instant <= 101000000 && x.state !== "running", 600000, "the go-back to 100 ms");
    const peak = await page.evaluate(() => window.florn.memory());
    const ratio = peak.peak / level.total;
    check(peak.peak <= 1.5 * level.total && peak.peak < 1024 * 1024 * 1024, `${name}: M5 the peak of a go-back with 50 agents is within 1.5 times what the run holds`, { level_mib: Math.round(level.total / 1048576), peak_mib: Math.round(peak.peak / 1048576), ratio: Math.round(ratio * 100) / 100, host_mib: Math.round(peak.host / 1048576), guests_mib: Math.round(peak.guests / 1048576) });
    check(errors.length === 0, `${name}: M5 no error of the application in the console (50 agents)`, { errors: errors.slice(0, 3) });
    await page.close();
  } catch (err) {
    check(false, `${name}: M5 (50 agents)`, { error: String(err).split("\n").slice(0, 6).join(" | ") });
  }
  try {
    await writeFile(join(dir, "book.toml"), restingScenario());
    const { page, errors } = await openApp(heavy);
    await openScenarioFile(page, join(dir, "book.toml"), 21);
    await runToEnd(page);
    await page.click('button.actor[data-actor="1"]');
    // The sessions' resting orders, summed from the inspector's table.
    const sumResting = () => {
      const t = document.querySelector('#inspector-inspection dd[data-inspect="sessions"] table');
      if (!t) return -1;
      const head = [...t.querySelectorAll("th")].map((h) => h.textContent.trim().toLowerCase());
      const col = head.findIndex((h) => h.includes("resting"));
      let sum = 0;
      for (const tr of t.querySelectorAll("tbody tr")) {
        const cells = [...tr.children];
        sum += parseInt((cells[col] ? cells[col].textContent : "0").replace(/[^0-9]/g, ""), 10) || 0;
      }
      return sum;
    };
    // The inspector may show the answer it had before the run's last state for a tick of the
    // panels (250 ms), as the ladder does (M2): the time is taken until the book holds the sums'
    // maximum, and says how long that was.
    const t0 = Date.now();
    // The predicate is a function Playwright serialises, not source text run with `eval`: the page's
    // policy refuses that. A wait that times out fails the check and says how long it waited.
    let waited = null;
    try {
      await page.waitForFunction(() => {
        const t = document.querySelector('#inspector-inspection dd[data-inspect="sessions"] table');
        if (!t) return false;
        const col = [...t.querySelectorAll("th")].findIndex((h) => h.textContent.trim().toLowerCase().includes("resting"));
        let sum = 0;
        for (const tr of t.querySelectorAll("tbody tr")) {
          const c = tr.children[col];
          sum += parseInt((c ? c.textContent : "0").replace(/[^0-9]/g, ""), 10) || 0;
        }
        return sum >= 19000;
      }, null, { timeout: 60000 });
    } catch (err) {
      waited = `${String(err).split("\n")[0]} after ${Date.now() - t0} ms`;
    }
    check(waited === null, `${name}: M5 the inspector's table holds the book's sums' maximum within 60 s`, { waited });
    const took = Date.now() - t0;
    const facts = (await page.locator("#inspector-inspection").textContent()) || "";
    const s = await state(page);
    // The book holds the sums' maximum: the sessions' resting orders, summed from the table.
    const resting = await page.evaluate(sumResting);
    check(resting >= 19000 && took <= 5000 && s.frame_p95_ms <= 8, `${name}: M5 the venue's inspection with ${resting} resting orders is shown within 5 s and the draw stays within 8 ms`, { resting, took_ms: took, p95: s.frame_p95_ms, facts: facts.length });
    check(errors.length === 0, `${name}: M5 no error of the application in the console (the full book)`, { errors: errors.slice(0, 3) });
    await page.close();
  } catch (err) {
    check(false, `${name}: M5 (the full book)`, { error: String(err).split("\n").slice(0, 6).join(" | ") });
  }
  await heavy.close();

  await context.close();
  await browser.close();
}
server.close();
plain.server.close();
console.log(JSON.stringify({ failures }));
process.exit(failures ? 1 : 0);
