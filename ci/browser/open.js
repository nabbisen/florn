// The kit's page opener, with its one retry. A page that takes longer than a navigation should
// (WebKit on the shared macOS runner has failed documentation-only commits this way) or that
// crashes is opened again, once, in a fresh browser context; the retry is counted and printed,
// so that a flake is told from a regression and its rate is visible in the log. A page that
// loads and then does not finish its work is not retried: that is a failing check.
//
// A page that gives no run (an error, or a scenario without a chain), or none at all, leaves
// what it said in `missing()` until the next open, for the failing check to print.
//
// WebKit's own failures (PR-74c): on the macOS runner WebKit 27.2 sometimes crashes the page's process or
// stops the Host's module with `RuntimeError: Out of bounds memory access`, about one page in two
// thousand, in the engine (the count and the system's crash report are in the PR-74c review request).
// A page of a WebKit run that ends so is opened again once in a fresh context, printed with the whole error,
// and counted; **at most one such retry in one browser's run**: a second is a failure, so that a rise of
// the rate, or a fault of ours that only looks intermittent (it would trap again), is not absorbed. Chromium
// and Firefox are never retried for either (`engine` is the browser's name, given by the caller).
//
// The module holds no browser: `firstContext` and `newContext` are whatever has a `newPage`
// and a `close`, so that `test-open.mjs` exercises the rule with fakes.

/// Whether an error is the kind a fresh context may cure: the navigation timed out, or the page
/// crashed (`crashed` is set from the page's own `crash` event).
export function isTransient(err, crashed = false) {
  if (crashed) return true;
  const message = String((err && err.message) || err);
  if (err && err.name === "TimeoutError" && /page\.goto/.test(message)) return true;
  return /Page crashed|Target crashed/.test(message);
}

/// Whether the page's result lacks the run its query asked for.
function runMissing(query, result) {
  return Boolean(result.error) || (/(^|&)scenario=/.test(query) && !result.chain);
}

/// Whether a page's result is the Host's module stopped by WebKit's engine (the error says so first).
export function isEngineTrap(result) {
  return Boolean(result) && typeof result.error === "string" && result.error.startsWith("RuntimeError: Out of bounds memory access");
}

export function makeOpener({ firstContext, newContext, origin, engine = null, attachPage, attachContext, log = (o) => console.log(JSON.stringify(o)) }) {
  const stats = { opens: 0, retries: 0, engineRetries: 0 };
  const webkit = engine === "webkit";
  let missing = null;

  async function once(context, query, timeout, at, navTimeout) {
    const page = await context.newPage();
    let crashed = false;
    page.on("crash", () => {
      crashed = true;
    });
    const said = [];
    page.on("console", (m) => said.push(`${m.type()}: ${m.text()}`.slice(0, 300)));
    page.on("pageerror", (e) => said.push(`pageerror: ${e}`.slice(0, 300)));
    if (attachPage) attachPage(page);
    try {
      // Navigation under a loaded runner gets `navTimeout`; the work has `timeout`.
      await page.goto(`${at}/kit.html?${query}`, { timeout: navTimeout });
      await page.waitForSelector("#out[data-done='1']", { timeout });
      const result = JSON.parse(await page.textContent("#out"));
      if (runMissing(query, result)) {
        missing = { query, result: JSON.stringify(result).slice(0, 2000), said: said.slice(-40) };
      }
      return result;
    } catch (err) {
      missing = { query, said: said.slice(-40) };
      err.pageCrashed = crashed;
      throw err;
    } finally {
      await page.close().catch(() => {});
    }
  }

  /// Open the kit's page with `query`. `retry: false` is for a check whose point is the
  /// context it runs in (the offline start needs the context that holds the cache).
  async function open(query, timeout = 900000, at = origin, { retry = true, navTimeout = 120000 } = {}) {
    stats.opens += 1;
    missing = null;
    // A retry in a fresh context, printed with its reason and the whole error, and counted.
    const again = async (reason, error, engineEvent) => {
      stats.retries += 1;
      if (engineEvent) stats.engineRetries += 1;
      missing = null;
      log({ retry: stats.retries, query, reason, ...(engineEvent ? { engine: engine, engine_retries: stats.engineRetries } : {}), error });
      const fresh = await newContext();
      if (attachContext) attachContext(fresh);
      try {
        return await once(fresh, query, timeout, at, navTimeout);
      } finally {
        await fresh.close().catch(() => {});
      }
    };
    let result;
    try {
      result = await once(firstContext, query, timeout, at, navTimeout);
    } catch (err) {
      if (!retry || !isTransient(err, err.pageCrashed)) throw err;
      const crash = Boolean(err.pageCrashed) || /Page crashed|Target crashed/.test(String((err && err.message) || err));
      // A crashed page is WebKit's to retry, once in a run; a navigation that timed out is any browser's.
      if (crash && (!webkit || stats.engineRetries >= 1)) throw err;
      return again(crash ? "page crashed" : "navigation timed out", String(err.message || err).split("\n")[0], crash);
    }
    if (retry && webkit && isEngineTrap(result) && stats.engineRetries < 1) {
      return again("engine trap", result.error, true);
    }
    return result;
  }

  return { open, stats, missing: () => missing };
}
