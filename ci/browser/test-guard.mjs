// The guard of the Host's module (guard.js; RFC 005 rule 32, PR-74c), with a fake module and no
// browser: the first export that throws marks the instance failed, the failure is said once, the
// pump that calls into the instance is stopped, and no export is entered again. Usage: node test-guard.mjs
import { guard, reporter } from "../../crates/florn-ui-web/www/guard.js";

let failures = 0;
const check = (ok, what) => {
  if (!ok) failures += 1;
  console.log(JSON.stringify({ check: what, ok: Boolean(ok) }));
};

// A module whose `pump` traps on its third call; `handle` and the memory are as they are.
function fake() {
  const calls = { pump: 0, handle: 0 };
  const trap = new Error("RuntimeError: Out of bounds memory access (test)");
  return {
    calls,
    trap,
    exports: {
      memory: { pages: 50 },
      pump() {
        calls.pump += 1;
        if (calls.pump === 3) throw trap;
        return 1;
      },
      handle() {
        calls.handle += 1;
        return 0;
      },
    },
  };
}

// The pump of the shell, as worker.js has it: an interval whose callback calls the guarded export.
function shell(fakeModule) {
  const posted = [];
  let stopped = 0;
  let ticking = true;
  const report = reporter({
    stop: () => {
      stopped += 1;
      ticking = false;
    },
    post: (m) => posted.push(m),
    text: (err) => `${String(err)}\nframe\n[memory]`,
  });
  const host = guard(fakeModule.exports, report);
  // Sixty ticks of the interval: a callback that throws is not cancelled by the throw, only by `stop`.
  const thrown = [];
  for (let i = 0; i < 60 && ticking; i++) {
    try {
      host.exports.pump();
    } catch (err) {
      thrown.push(err);
    }
  }
  return { posted, stopped: () => stopped, thrown, host, report };
}

{
  const m = fake();
  const s = shell(m);
  check(s.posted.length === 1, "one message goes to the page for a trap");
  check(s.posted[0].type === "host-failed" && s.posted[0].text.startsWith("Error: RuntimeError: Out of bounds"), "the message carries the first line of the error");
  check(s.posted[0].error.includes("frame") && s.posted[0].error.includes("[memory]"), "and the whole of it for the console");
  check(s.stopped() === 1, "the pump is stopped once");
  check(m.calls.pump === 3, "the module is not entered after the trap by the pump");
}
{
  const m = fake();
  const s = shell(m);
  let again = null;
  try {
    s.host.exports.handle();
  } catch (err) {
    again = err;
  }
  check(m.calls.handle === 0 && again === m.trap, "a control after the trap does not enter the module and gets the first error");
  check(s.host.failed() === m.trap, "the guard says what failed first");
  check(s.host.exports.memory === m.exports.memory, "what is not a function is passed as it is");
}
{
  const m = fake();
  const s = shell(m);
  s.report(new Error("an error event of the worker"));
  s.report(new Error("an unhandled rejection"));
  check(s.posted.length === 1 && s.stopped() === 1, "an error event or a rejection after the trap says nothing more");
}
{
  // An error the guard never saw (the worker's error event) takes the same path, and a guard that
  // meets a working module changes nothing.
  const m = fake();
  const posted = [];
  const report = reporter({ stop() {}, post: (x) => posted.push(x), text: String });
  const host = guard(m.exports, report);
  check(host.exports.pump() === 1 && host.exports.handle() === 0 && posted.length === 0, "a module that does not trap is called through and nothing is said");
  report(new Error("uncaught"));
  check(report.done() && posted.length === 1, "an uncaught error of the worker is told once");
}
console.log(JSON.stringify({ failures }));
process.exit(failures ? 1 : 0);
