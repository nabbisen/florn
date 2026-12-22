// The guard of the Host's module (RFC 005 rule 32; PR-74c). A trap in a call into the module's
// WebAssembly leaves the instance halfway through whatever it was doing (a commit half applied,
// the allocator's book half written), and WebAssembly lets it be called again all the same. So the
// first exception out of any export marks the instance failed, says so once through `onFail`, and
// from then on no call is made into it: every export throws what the first one did. The functions
// are wrapped by name; what is not a function (the memory, the table) is passed as it is.
export function guard(exports, onFail) {
  let failure = null;
  const wrapped = {};
  for (const [name, value] of Object.entries(exports)) {
    wrapped[name] =
      typeof value === "function"
        ? (...args) => {
            if (failure !== null) throw failure;
            try {
              return value(...args);
            } catch (err) {
              failure = err;
              onFail(err);
              throw err;
            }
          }
        : value;
  }
  return { exports: wrapped, failed: () => failure };
}

// What is done once when the Host's module has failed (rule 32): the pump that calls into it is stopped,
// and the page is told once, with the first line of the error for its notice and the whole of it for the
// console. Whoever finds the failure first (the guard, the worker's error event, an unhandled rejection)
// calls it; the second and later calls do nothing. `done()` says whether it has been called.
export function reporter({ stop, post, text }) {
  let done = false;
  const report = (err) => {
    if (done) return;
    done = true;
    stop();
    const error = text(err);
    post({ type: "host-failed", text: error.split("\n")[0], error });
  };
  report.done = () => done;
  return report;
}
