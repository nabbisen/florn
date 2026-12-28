// The end of the worker's turns (worker.js; RFC 005 rule 14, RFC 017 rule 3), with a fake Host module
// and no browser: the display is written after a turn's replies, and a drop found then is logged
// only then, so the turn sends what was logged before it ends. The three turns that write the
// display or log a drop are a paced slice, a control message and the page's `display-dropped`;
// after the last of a stop no other reply follows. Usage: node test-worker.mjs
import { RECORD, createRing } from "../../crates/florn-ui-web/www/display.js";

let failures = 0;
const check = (ok, what, detail) => {
  if (!ok) failures += 1;
  console.log(JSON.stringify({ check: what, ok: Boolean(ok), ...(detail || {}) }));
};

// A Host module that does nothing but keep a log of the drops it is told of, answer each slice and
// control message with one reply, and write one display record a turn.
function fakeHost() {
  const memory = { buffer: new ArrayBuffer(1 << 16) };
  const OUT = 1024;
  const DISPLAY = 4096;
  const log = [];
  let outLen = 0;
  const reply = (texts) => {
    const view = new DataView(memory.buffer);
    let at = OUT;
    for (const t of texts) {
      const bytes = new TextEncoder().encode(t);
      view.setUint32(at, bytes.length, true);
      new Uint8Array(memory.buffer).set(bytes, at + 4);
      at += 4 + bytes.length;
    }
    outLen = at - OUT;
    return texts.length;
  };
  return {
    log,
    exports: {
      memory,
      __indirect_function_table: {},
      florn_start: () => 0,
      florn_alloc: () => 16384,
      florn_pump_bytes: () => reply(["progress"]),
      florn_handle_bytes: () => reply(["answer"]),
      florn_take_display: () => RECORD,
      florn_display_ptr: () => DISPLAY,
      florn_out_ptr: () => OUT,
      florn_out_len: () => outLen,
      florn_display_dropped: (lo) => {
        log.push(`dropped ${lo}`);
        return 0;
      },
      florn_drain_bytes: () => reply(log.splice(0)),
    },
  };
}

// The worker's script, started as the page starts it: over a ring that is full, so that every write
// drops, or with no ring (the message transport).
async function started(instance, ring) {
  const host = fakeHost();
  const posted = [];
  const self = {
    postMessage: (m) => posted.push(m.type === "reply" ? new TextDecoder().decode(m.buffer) : m.type),
    addEventListener: () => {},
  };
  globalThis.self = self;
  globalThis.fetch = async () => ({ arrayBuffer: async () => new ArrayBuffer(0) });
  WebAssembly.instantiate = async () => ({ instance: { exports: host.exports } });
  let slice = null;
  globalThis.setInterval = (f) => {
    slice = f;
    return 1;
  };
  await import(`../../crates/florn-ui-web/www/worker.js?${instance}`);
  while (!posted.includes("ready")) await new Promise((r) => setImmediate(r));
  const send = async (data) => {
    globalThis.self = self;
    await self.onmessage({ data });
  };
  if (ring) {
    // The reader has read nothing: the head is a whole ring ahead of the tail.
    const header = new Int32Array(ring, 0, 8);
    Atomics.store(header, 0, Atomics.load(header, 3));
  }
  await send({ type: "shell", capacity: { instances: 1, memory_bytes: 1 }, ring, pace: 1 });
  const turn = async (run) => {
    posted.length = 0;
    globalThis.self = self;
    await run();
    return { posted: [...posted], unsent: [...host.log] };
  };
  return { turn, slice: () => slice(), send };
}

const ringed = await started("ring", createRing());
const slice = await ringed.turn(() => ringed.slice());
check(
  slice.unsent.length === 0 && slice.posted.join() === "progress,dropped 1",
  "a paced slice sends the drop its own display write found",
  slice,
);
const control = await ringed.turn(() => ringed.send({ type: "control", buffer: new ArrayBuffer(4) }));
check(
  control.unsent.length === 0 && control.posted.join() === "answer,dropped 1",
  "a control message sends the drop its own display write found",
  control,
);
const queued = await started("messages", null);
const told = await queued.turn(() => queued.send({ type: "display-dropped", records: 7 }));
check(
  told.unsent.length === 0 && told.posted.join() === "dropped 7",
  "the page's report of a drop is sent back as the run's notice",
  told,
);
const quiet = await queued.turn(() => queued.send({ type: "control", buffer: new ArrayBuffer(4) }));
check(quiet.posted.join() === "answer,display", "a turn that drops nothing sends nothing more", quiet);

process.exit(failures === 0 ? 0 : 1);
