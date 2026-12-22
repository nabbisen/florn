// The guard of the Host's module (guard.js; RFC 005 rule 32, PR-74c), with a fake module and no
// browser: the first export that throws marks the instance failed, the failure is said once, the
// pump that calls into the instance is stopped, and no export is entered again. Usage: node test-guard.mjs
import { guard, guestCall, reporter } from "../../crates/florn-ui-web/www/guard.js";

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

// A call from the Host into a guest (guestCall): the guest's own trap is the guest's; a trap in the Host's own
// function that the guest called, told by the mark staying raised, is the Host's and goes on up.
{
  let mark = 0;
  const told = [];
  const trap = new Error("RuntimeError: unreachable");
  const depth = () => mark;
  // A guest that traps in its own code.
  let r = guestCall(depth, () => { throw trap; }, (e) => told.push(e));
  check(r.ok === false && r.error === trap && told.length === 0, "a guest's own trap is the guest's and the Host goes on");
  // A guest that calls the Host's function, which returns: the mark is raised and lowered.
  r = guestCall(depth, () => { mark += 1; mark -= 1; }, (e) => told.push(e));
  check(r.ok === true && told.length === 0, "a call that returns is not a failure");
  // A guest that calls the Host's function, which refuses (lowers the mark first, then traps).
  r = guestCall(depth, () => { mark += 1; mark -= 1; throw trap; }, (e) => told.push(e));
  check(r.ok === false && told.length === 0, "a refusal is the guest's fault, as it was");
  // A guest that calls the Host's function, which traps or panics in its own code: the mark stays raised.
  let thrown = null;
  try {
    guestCall(depth, () => { mark += 1; throw trap; }, (e) => told.push(e));
  } catch (e) {
    thrown = e;
  }
  check(thrown === trap && told.length === 1 && told[0] === trap, "a trap inside the Host's function the guest called fails the instance and goes on up");
  // Nested: a Host function that is running (the mark already 1) calls a guest that traps in its own code.
  mark = 1;
  r = guestCall(depth, () => { throw trap; }, (e) => told.push(e));
  check(r.ok === false && told.length === 1, "the mark raised before the call is not the call's: a guest's trap under a running Host function is the guest's");
}
console.log(JSON.stringify({ failures }));
process.exit(failures ? 1 : 0);
