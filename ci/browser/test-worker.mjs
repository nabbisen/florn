// The end of the worker's turns (worker.js; RFC 005 rule 14, RFC 017 rule 3), with a fake Host module
// and no browser: the display is written after a turn's replies, and a drop found then is logged
// only then, so the turn sends what was logged before it ends. The three turns that write the
// display or log a drop are a paced slice, a control message and the page's `display-dropped`;
// after the last of a stop no other reply follows. Usage: node test-worker.mjs
import { QUEUE_BOUND, RECORD, RingReader, RingWriter, QueueReader, QueueWriter, createRing } from "../../crates/florn-ui-web/www/display.js";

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
      florn_display_dropped: (lo, hi, path, run) => {
        log.push(path === 1 ? `dropped ${lo} of run ${run}` : `dropped ${lo}`);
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
const told = await queued.turn(() => queued.send({ type: "display-dropped", records: 7, run: 4 }));
check(
  told.unsent.length === 0 && told.posted.join() === "dropped 7 of run 4",
  "the page's report of a drop, with its display run, is sent back as the run's notice",
  told,
);
const quiet = await queued.turn(() => queued.send({ type: "control", buffer: new ArrayBuffer(4) }));
check(quiet.posted.join() === "answer,display", "a turn that drops nothing sends nothing more", quiet);

// The transports carry a batch whole or not at all (RFC 005 rule 14, version 3): a batch is its
// records up to and with the closing `instant` (kind 0), of which `run` is the display run.
function batch(records, run = 1) {
  const bytes = new Uint8Array(records * RECORD);
  for (let i = 0; i < records - 1; i++) bytes[i * RECORD] = 3;
  bytes[(records - 1) * RECORD + 2] = run;
  return bytes;
}
const two = new Uint8Array(7 * RECORD);
two.set(batch(3), 0);
two.set(batch(4), 3 * RECORD);
for (const [free, written] of [[7, 7], [6, 3], [3, 3], [2, 0]]) {
  const ring = createRing();
  const header = new Int32Array(ring, 0, 8);
  Atomics.store(header, 0, Atomics.load(header, 3) - free);
  Atomics.store(header, 1, 0);
  const lost = new RingWriter(ring).write(two);
  const added = (Atomics.load(header, 0) - (Atomics.load(header, 3) - free)) | 0;
  check(added === written && lost === 7 - written && new RingReader(ring).dropped() === lost, `a ring with room for ${free} of two batches' 7 records takes the whole batches that fit`, { added, lost });
}
const reader = new QueueReader();
const writer = new QueueWriter((msg) => reader.push(msg.buffer));
writer.write(batch(2, 5));
for (let i = 0; i < QUEUE_BOUND; i++) writer.write(batch(3, 6));
check(reader.lost === 2 && reader.lostRun === 5, "the queue's oldest, let go, is counted with its display run", { lost: reader.lost, run: reader.lostRun });

process.exit(failures === 0 ? 0 : 1);
