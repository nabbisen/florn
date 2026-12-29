// The Host's worker (RFC 005 rules 6 to 8, 10, 14, 32): instantiates the Host module and holds
// the guest instances for it. The Host reaches a guest through the imports under "florn" below
// and through its own exported function table, which this script grows with every guest export
// it resolves; a guest reaches the Host through the Host's exports bound as its imports; the
// budget global is shared by every guest and reached by the Host through the budget module.
// When the page draws, each Host tick's display batch goes out through the display transport.
import { RECORD, createWriter, runOf } from "./display.js";
import { guard, guestCall, reporter } from "./guard.js";

// (module
//   (import "env" "gas_counter" (global $g (mut i64)))
//   (func (export "get") (result i64) global.get $g)
//   (func (export "set") (param i64) local.get 0 global.set $g))
const BUDGET_MODULE = new Uint8Array([0,97,115,109,1,0,0,0,1,9,2,96,0,1,126,96,1,126,0,2,20,1,3,101,110,118,11,103,97,115,95,99,111,117,110,116,101,114,3,126,1,3,3,2,0,1,7,13,2,3,103,101,116,0,0,3,115,101,116,0,1,10,13,2,4,0,35,0,11,6,0,32,0,36,0,11]);

const gasGlobal = new WebAssembly.Global({ value: "i64", mutable: true }, 0n);
const budget = new WebAssembly.Instance(new WebAssembly.Module(BUDGET_MODULE), {
  env: { gas_counter: gasGlobal },
});

// The Host's module as the worker calls it: every export guarded (guard.js), so that the first trap stops
// every call into the instance and is said once. `hostRaw` is the module's own exports, which the guests'
// imports are bound to (a guest's call into the Host is not the worker's).
let host = null;
let hostRaw = null;
let hostMemory = null;
// The memory the page holds for the run: the Host's own and every live guest's, in bytes, and the
// most it was at a sampling (after each control message, each paced slice and each growth of a
// guest), for the measurement of a go-back's peak (PR-72). WebAssembly memories never shrink, so
// a sample after the work is the peak of each; the sum's peak is what is kept here.
let memoryPeak = 0;
// Where the worker's time goes while the shell runs (PR-72, the 50 agents in WebKit): the time in
// the paced slices, in the control messages (queries and commands) and in the memory sampling
// above, with their counts, since the last reset. Read by `window.florn.profile()`.
const profile = { slices: 0, slice_ms: 0, controls: 0, control_ms: 0, memory_ms: 0, display_ms: 0, longest_slice_ms: 0, longest_control_ms: 0 };
function memoryNow() {
  let guests = 0;
  for (const x of instances) if (x) guests += x.memory.buffer.byteLength;
  const host = hostMemory ? hostMemory.buffer.byteLength : 0;
  memoryPeak = Math.max(memoryPeak, host + guests);
  return { host, guests, total: host + guests, peak: memoryPeak };
}
let hostView = null;
let table = null;
const modules = [];
const instances = [];
// Table slots freed by dropped instances, for the next exports resolved.
const freeSlots = [];
const importObjects = new Map();
// What the Host said when it panicked, kept: the panic ends in a trap (`unreachable`) that says nothing.
let panicText = "";
let lastError = "";
let lastErrorKind = 0;
// Views made over guest memories: one per instance, plus one per growth (RFC 005 rule 6).
let viewsCreated = 0;
const decoder = new TextDecoder();
const encoder = new TextEncoder();

function hostBytes() {
  if (hostView === null || hostView.buffer !== hostMemory.buffer) {
    hostView = new Uint8Array(hostMemory.buffer);
  }
  return hostView;
}

// A pointer or length the Host passes is an i32 to JavaScript: unsigned again, since the Host's
// memory may stand beyond 2 GiB (the exported state of thousands of swapped actors).
function u(x) {
  return x >>> 0;
}

function text(ptr, len) {
  ptr = u(ptr);
  len = u(len);
  return decoder.decode(hostBytes().subarray(ptr, ptr + len));
}

function putText(s, dst, cap) {
  const b = encoder.encode(s);
  const n = Math.min(b.length, cap);
  hostBytes().set(b.subarray(0, n), u(dst));
  return n;
}

function fail(e, kind) {
  lastError = typeof e === "string" ? e : String((e && e.message) || e);
  lastErrorKind = kind || 0;
}

function isResource(e) {
  return e instanceof RangeError || typeof e === "string" || /out of memory|too many/i.test(String(e));
}

function inst(i) {
  const x = instances[i];
  if (!x) throw new Error("no instance " + i);
  return x;
}

function view(x) {
  if (x.view.buffer !== x.memory.buffer) {
    x.view = new Uint8Array(x.memory.buffer);
    viewsCreated += 1;
  }
  return x.view;
}

function family() {
  const ua = navigator.userAgent;
  let m;
  if ((m = /Firefox\/(\d+(?:\.\d+)?)/.exec(ua))) return "firefox " + m[1];
  if ((m = /(?:Chrome|Chromium|HeadlessChrome)\/(\d+(?:\.\d+)?)/.exec(ua))) return "chromium " + m[1];
  if ((m = /Version\/(\d+(?:\.\d+)?)/.exec(ua)) && /Safari/.test(ua)) return "webkit " + m[1];
  if ((m = /AppleWebKit\/(\d+(?:\.\d+)?)/.exec(ua))) return "webkit " + m[1];
  return "browser";
}

// The import object of a world, built once per binding text and shared by every instance of it
// (rule 10). Each line binds a guest import (module, name) to one of the Host's exports: a core
// import to its named export, any other to the trampoline of its shape and slot (RFC 008 rule 6).
function importsFor(bindings) {
  let obj = importObjects.get(bindings);
  if (obj) return obj;
  obj = { env: { gas_counter: gasGlobal } };
  for (const line of bindings.split("\n")) {
    if (line === "") continue;
    const [module, name, exportName] = line.split("\t");
    const f = hostRaw[exportName];
    if (typeof f !== "function") throw new Error("no Host export " + exportName + " for " + module + " " + name);
    if (!obj[module]) obj[module] = {};
    obj[module][name] = f;
  }
  importObjects.set(bindings, obj);
  return obj;
}

const florn = {
  // A panic in the Host (RFC 005 rule 10): logged, and the Host's error for the page.
  host_panic(ptr, len) {
    const s = text(ptr, len);
    panicText = s;
    fail(s, 0);
    console.error("florn host: " + s);
  },
  engine_compile(ptr, len) {
    try {
      modules.push(new WebAssembly.Module(hostBytes().subarray(u(ptr), u(ptr) + u(len))));
      return modules.length - 1;
    } catch (e) {
      fail(e, 0);
      return -1;
    }
  },
  engine_instantiate(m, bindingsPtr, bindingsLen) {
    const module = modules[m];
    if (!module) {
      fail("no module " + m, 0);
      return -1;
    }
    const bindings = text(bindingsPtr, bindingsLen);
    try {
      const instance = new WebAssembly.Instance(module, importsFor(bindings));
      const memory = instance.exports.memory;
      if (!(memory instanceof WebAssembly.Memory)) {
        fail("no memory export", 0);
        return -1;
      }
      instances.push({ instance, memory, exports: instance.exports, view: new Uint8Array(memory.buffer), funcs: [] });
      viewsCreated += 1;
      return instances.length - 1;
    } catch (e) {
      fail(e, isResource(e) ? 1 : 0);
      return -1;
    }
  },
  engine_drop(i) {
    // The table's references to the instance's exports go with it, else they would keep the
    // instance and its memory alive (RFC 009 rule 13: a swapped-out actor gives its memory
    // back); their slots serve the next instance.
    const x = instances[i];
    if (x) {
      for (const index of x.funcs) {
        table.set(index, null);
        freeSlots.push(index);
      }
    }
    instances[i] = null;
  },
  engine_func(i, namePtr, nameLen) {
    const x = inst(i);
    const f = x.exports[text(namePtr, nameLen)];
    if (typeof f !== "function") return -1;
    const index = freeSlots.length > 0 ? freeSlots.pop() : table.grow(1);
    table.set(index, f);
    x.funcs.push(index);
    return index;
  },
  engine_call(i, sig, func, args, results) {
    // Not through the guard: a guest's trap comes out of the Host's own trampoline into here, where it is the
    // guest's fault and the Host goes on (RFC 005 rule 10); a trap in the Host's own function that the guest
    // called is told by its mark (guard.js, guestCall), fails the instance, and goes on up.
    const r = guestCall(() => hostRaw.florn_host_depth(), () => hostRaw.florn_call(sig, func, args, results), hostFailure);
    if (r.ok) return 0;
    const e = r.error;
    fail(e, 0);
    if (e instanceof RangeError) return 2;
    if (e instanceof WebAssembly.RuntimeError) return 1;
    return 3;
  },
  engine_memory_size(i) {
    return inst(i).memory.buffer.byteLength;
  },
  engine_memory_read(i, addr, len, dst) {
    const v = view(inst(i));
    if (addr + len > v.length) return -1;
    hostBytes().set(v.subarray(addr, addr + len), u(dst));
    return 0;
  },
  engine_memory_write(i, addr, src, len) {
    const v = view(inst(i));
    if (addr + len > v.length) return -1;
    v.set(hostBytes().subarray(u(src), u(src) + len), addr);
    return 0;
  },
  engine_memory_grow_to(i, bytes) {
    const x = inst(i);
    const have = x.memory.buffer.byteLength;
    if (bytes > have) {
      try {
        x.memory.grow(Math.ceil((bytes - have) / 65536));
      } catch (e) {
        fail(e, 0);
        return -1;
      }
    }
    return 0;
  },
  engine_global_get(i, namePtr, nameLen, tag, out) {
    const g = inst(i).exports[text(namePtr, nameLen)];
    if (!(g instanceof WebAssembly.Global)) return -1;
    const buf = hostBytes().buffer;
    const v = g.value;
    if (tag === 1) new Int32Array(buf, out, 1)[0] = v;
    else if (tag === 2) new BigInt64Array(buf, out, 1)[0] = v;
    else if (tag === 3) new Float32Array(buf, out, 1)[0] = v;
    else new Float64Array(buf, out, 1)[0] = v;
    return 0;
  },
  engine_global_set(i, namePtr, nameLen, tag, bits) {
    const g = inst(i).exports[text(namePtr, nameLen)];
    if (!(g instanceof WebAssembly.Global)) return -1;
    const buf = hostBytes().buffer;
    try {
      if (tag === 1) g.value = new Int32Array(buf, bits, 1)[0];
      else if (tag === 2) g.value = new BigInt64Array(buf, bits, 1)[0];
      else if (tag === 3) g.value = new Float32Array(buf, bits, 1)[0];
      else g.value = new Float64Array(buf, bits, 1)[0];
      return 0;
    } catch (e) {
      fail(e, 0);
      return -1;
    }
  },
  engine_table_size(i, namePtr, nameLen) {
    const t = inst(i).exports[text(namePtr, nameLen)];
    return t instanceof WebAssembly.Table ? t.length : -1;
  },
  engine_last_error(dst, cap) {
    return putText(lastError, dst, cap);
  },
  engine_last_error_kind() {
    return lastErrorKind;
  },
  engine_info(dst, cap) {
    return putText(family(), dst, cap);
  },
  budget_get: budget.exports.get,
  budget_set: budget.exports.set,
  wall_clock_ms: () => Date.now(),
  entropy: () => crypto.getRandomValues(new Uint32Array(1))[0],
  perf_now: () => performance.now() / 1000,
};

function out() {
  const s = text(u(host.exports.florn_out_ptr()), u(host.exports.florn_out_len()));
  return s.length ? JSON.parse(s) : null;
}

// Hand bytes to the Host: a buffer of its allocator, which the call takes back.
function give(bytes) {
  const p = u(host.exports.florn_alloc(bytes.length));
  hostBytes().set(bytes, p);
  return p;
}

// The bytes the worker left in its out buffer (a file, not JSON), and their base64.
function outBytes() {
  const p = u(host.exports.florn_out_ptr());
  return hostBytes().slice(p, p + u(host.exports.florn_out_len()));
}
function base64Of(bytes) {
  let s = "";
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
  return btoa(s);
}

function words(n) {
  const b = BigInt(n);
  return [Number(b & 0xffffffffn), Number(b >> 32n)];
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function sha256Hex(chunks) {
  let total = 0;
  for (const c of chunks) total += c.length;
  const all = new Uint8Array(total);
  let at = 0;
  for (const c of chunks) {
    all.set(c, at);
    at += c.length;
  }
  const digest = await crypto.subtle.digest("SHA-256", all);
  return [...new Uint8Array(digest)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

// The display stream of this run (rule 14): the writer over the ring the page made, or over
// messages; the drops the ring's writer counts go to the Host as `telemetry.dropped`, and so
// do the queue's, which the page reports, each with its display run. The conformance kit's
// transport cell pads what it takes with `pad` synthetic flights, before the closing `instant`,
// so that the transport is measured at a chosen rate; the Host's own records are untouched.
let display = null;
// The page's answer to "flush": every message it sent before (its drop reports) has arrived.
let flushed = null;

function flush() {
  return new Promise((resolve) => {
    flushed = resolve;
    self.postMessage({ type: "flush" });
  });
}

function writeDisplay() {
  if (!display) return;
  const n = host.exports.florn_take_display();
  let bytes = n > 0 ? hostBytes().slice(u(host.exports.florn_display_ptr()), u(host.exports.florn_display_ptr()) + n) : new Uint8Array(0);
  if (display.pad > 0) {
    const padded = new Uint8Array(bytes.length + display.pad * RECORD);
    const closing = Math.max(0, bytes.length - RECORD);
    padded.set(bytes.subarray(0, closing), 0);
    padded.set(bytes.subarray(closing), closing + display.pad * RECORD);
    const v = new DataView(padded.buffer);
    for (let i = 0; i < display.pad; i++) {
      const at = closing + i * RECORD;
      padded[at] = 1;
      padded[at + 1] = 0;
      v.setUint16(at + 2, 0, true);
      v.setFloat32(at + 4, 1, true);
      v.setBigUint64(at + 8, BigInt(display.batches), true);
    }
    bytes = padded;
  }
  display.batches += 1;
  display.produced += bytes.length / RECORD;
  if (!shellTimer) display.chunks.push(bytes);
  const dropped = display.writer.write(bytes);
  if (dropped > 0) {
    display.dropped += dropped;
    const [lo, hi] = words(dropped);
    host.exports.florn_display_dropped(lo, hi, 0, runOf(bytes));
  }
}

async function runScenario(m) {
  const d = m.display;
  // A run that is compared with a results file keeps its records and payloads (RFC 013 rule 21); so does
  // one whose record is asked for with its trace (`record=1`), which the kit compares with the native runner's (PR-70).
  host.exports.florn_start(m.capacity.instances, m.capacity.memory_bytes, d ? (d.ring ? 1 : 2) : 0, m.results || m.record === "1" ? 1 : 0);
  if (d) {
    display = { writer: createWriter(d.ring, (msg, transfer) => self.postMessage(msg, transfer)), pad: d.pad || 0, batches: 0, produced: 0, dropped: 0, chunks: [] };
  }
  const events = [];
  const collect = (r) => {
    for (const x of r || []) if (x.code) events.push(x);
    return r || [];
  };
  if (m.cost_model !== null && m.cost_model !== undefined) {
    // The cost-model version the modules are admitted under, before any is (RFC 010 rule 9).
    host.exports.florn_set_cost_model(m.cost_model);
    collect(out());
  }
  const scenario = encoder.encode(m.text);
  host.exports.florn_load_scenario(give(scenario), scenario.length);
  collect(out());
  const admitted = {};
  for (const mod of m.modules) {
    host.exports.florn_admit_kit(give(mod.bytes), mod.bytes.length);
    const a = (out() || []).find((x) => x.kind === "admitted");
    if (a) admitted[mod.name] = a.admitted;
    host.exports.florn_load_module(give(mod.bytes), mod.bytes.length);
    collect(out());
  }
  host.exports.florn_subscribe_events();
  if (d) host.exports.florn_subscribe_display();
  const [lo, hi] = m.seed === null ? [0, 0] : words(m.seed);
  if (m.resume) {
    // A run from a checkpoint file (RFC 009 rule 6): the other Host's, or this one's.
    host.exports.florn_load_checkpoint(give(m.resume), m.resume.length);
  } else {
    // Swapping asked for with the run (RFC 009 rule 14), under a cap for the kit's pools.
    if (m.resident) host.exports.florn_set_resident_limit(m.resident);
    host.exports.florn_new_run(lo, hi, m.seed === null ? 0 : 1, m.residency === "swap" ? 1 : 0);
  }
  collect(out());
  let checkpoint = null;
  if (m.checkpoint_at !== null && m.checkpoint_at !== undefined) {
    // To the boundary before the tick, a checkpoint there, its bytes for the page (rule 6).
    const [tlo, thi] = words(m.checkpoint_at);
    host.exports.florn_advance(tlo, thi);
    collect(out());
    // The out buffer holds the file's bytes, not JSON: read them before anything else.
    const n = host.exports.florn_checkpoint();
    if (n > 0) {
      checkpoint = { bytes: n, base64: base64Of(outBytes()) };
    } else if (n === -2) {
      // A run that has stopped refuses one (RFC 009 rule 2): the code and what it says.
      const replies = out() || [];
      collect(replies);
      const refused = replies.find((x) => x.code === "checkpoint.run-stopped");
      checkpoint = { error: refused.code, instant: refused.params.instant.value, reason: refused.params.reason.value };
    } else {
      checkpoint = { error: "no checkpoint" };
    }
  }
  let branch = null;
  if (m.branch_at !== null && m.branch_at !== undefined) {
    // To the tick, a branch there (RFC 009 rule 10): the parent's record for the page (rule 11).
    const [tlo, thi] = words(m.branch_at);
    host.exports.florn_advance(tlo, thi);
    collect(out());
    host.exports.florn_branch();
    const replies = out() || [];
    collect(replies);
    const branched = replies.find((x) => x.code === "run.branched");
    const refused = replies.find((x) => x.code === "checkpoint.run-stopped");
    const n = refused ? 0 : host.exports.florn_export_parent();
    if (refused) {
      branch = { error: refused.code };
    } else if (n > 0 && branched) {
      branch = { instant: branched.params.instant.value, parent: branched.params.parent.value, parent_bytes: n, parent_base64: base64Of(outBytes()) };
    } else {
      branch = { error: n > 0 ? "no run.branched" : "no parent record" };
    }
  }
  const t0 = performance.now();
  if (d) {
    // Paced: one advance of `slice` ticks per Host tick, a batch written after each, the
    // worker's event loop between them so that the page's messages arrive.
    writeDisplay();
    let to = 0;
    for (;;) {
      to += d.slice;
      const [tlo, thi] = words(to);
      host.exports.florn_advance(tlo, thi);
      const replies = collect(out());
      writeDisplay();
      if (replies.some((x) => x.code === "run.ended")) break;
      await sleep(d.period_ms);
    }
    // The page's drop reports for the last batches, then what the log holds since the last
    // advance (rule 14: every drop is in the log).
    await flush();
    host.exports.florn_drain();
    collect(out());
  } else {
    host.exports.florn_advance(0xffffffff, 0xffffffff);
    collect(out());
  }
  const ms = performance.now() - t0;
  host.exports.florn_run_state();
  const state = (out() || []).find((x) => x.kind === "run-state") || {};
  host.exports.florn_support();
  const support = (out() || []).find((x) => x.kind === "support") || {};
  if (branch && !branch.error) {
    // The branch's own record beside the parent's: both replay natively in the kit's check.
    const n = host.exports.florn_export_record();
    branch.record_base64 = n > 0 ? base64Of(outBytes()) : null;
  }
  let record = null;
  if (m.record) {
    // The run record with its trace, as the application's export writes it, for the kit to put
    // beside the one the native runner writes for the same run, field by field.
    const n = host.exports.florn_export_record();
    record = n > 0 ? { bytes: n, base64: base64Of(outBytes()) } : { error: "no record exported" };
  }
  let replay = null;
  if (m.replay) {
    // Export the record and replay it in this same worker: the comparison must match.
    const n = host.exports.florn_export_record();
    if (n > 0) {
      const record = outBytes();
      host.exports.florn_replay(give(record), record.length);
      const started = out() || [];
      host.exports.florn_advance(0xffffffff, 0xffffffff);
      const replies = out() || [];
      host.exports.florn_run_state();
      const after = (out() || []).find((x) => x.kind === "run-state") || {};
      const outcome = [...started, ...replies].find((x) => x.code === "replay.matched" || x.code === "replay.diverged");
      replay = { record_bytes: record.length, outcome: outcome ? outcome.code : null, chain: after.chain };
    } else {
      replay = { error: "no record exported" };
    }
  }
  let golden = null;
  if (m.results) {
    // The run against the file the kit recorded on x86-64, by the Host's own comparison.
    const file = encoder.encode(m.results);
    host.exports.florn_compare_results(give(file), file.length);
    golden = out();
  }
  let written = null;
  if (display) {
    written = { transport: display.writer.kind, batches: display.batches, produced: display.produced, dropped_by_writer: display.dropped, produced_digest: await sha256Hex(display.chunks) };
    display = null;
  }
  return { ...state, admitted, events, ms, views_created: viewsCreated, instances: instances.filter(Boolean).length, support, replay, record, golden, written, checkpoint, branch };
}

function runBench(m) {
  if (m.kind === "crossing") {
    const r = host.exports.florn_bench_crossing(give(m.bytes), m.bytes.length, m.scale);
    return { kind: "crossing", status: r, figures: out(), views_created: viewsCreated, engine: family() };
  }
  if (m.kind === "cost") {
    if (m.cost_model !== null && m.cost_model !== undefined) host.exports.florn_set_cost_model(m.cost_model);
    const figures = [];
    for (const g of m.guests) {
      const name = encoder.encode(g.name);
      const r = host.exports.florn_bench_cost(give(g.bytes), g.bytes.length, give(name), name.length, m.activations);
      figures.push({ status: r, ...out() });
    }
    return { kind: "cost", figures, engine: family() };
  }
  if (m.kind === "hash") {
    const r = host.exports.florn_bench_hash(m.scale);
    return { kind: "hash", status: r, figures: out(), engine: family() };
  }
  if (m.kind === "probe") {
    // The capacity probe (RFC 003 rule 20): instances of a one-page module until the renderer
    // refuses, up to the bound given; then the largest memory one instance may reserve.
    // The memory first, while the address space is free; the instances after, since what the
    // probe makes stays until the page goes.
    let memoryPages = 0;
    for (const pages of [1024, 4096, 16384, 32768, 65536]) {
      try {
        new WebAssembly.Memory({ initial: pages });
        memoryPages = pages;
      } catch (e) {
        break;
      }
    }
    const tiny = new WebAssembly.Module(new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0, 5, 3, 1, 0, 1]));
    const kept = [];
    let error = null;
    const t0 = performance.now();
    while (kept.length < m.bound) {
      try {
        kept.push(new WebAssembly.Instance(tiny, {}));
      } catch (e) {
        error = String((e && e.message) || e);
        break;
      }
    }
    const perInstance = (performance.now() - t0) * 1000 / Math.max(1, kept.length);
    return { kind: "probe", instances: kept.length, stopped_by: error, micros_per_instance: perInstance, memory_pages: memoryPages, engine: family() };
  }
  if (m.kind === "abi") {
    // The adapter cases of floats, lists and the post-return call (PR-37), over this engine.
    const failed = host.exports.florn_abi_cases();
    return { kind: "abi", failed, cases: out(), engine: family() };
  }
  if (m.kind === "bits") {
    // `bit_identity` (RFC 013 rule 19): the table of the solver's arithmetic, run in this engine,
    // against the file the kit recorded on x86-64.
    const file = encoder.encode(m.table);
    const differences = host.exports.florn_bit_identity(give(file), file.length);
    return { kind: "bits", differences, ...out(), engine: family() };
  }
  if (m.kind === "handle") {
    // The transport's form with bytes that are no control message: the coded refusal.
    host.exports.florn_start(m.capacity.instances, m.capacity.memory_bytes, 0, 0);
    const junk = new Uint8Array([1, 2, 3]);
    host.exports.florn_handle(give(junk), junk.length);
    return { kind: "handle", replies: out() };
  }
  throw new Error("unknown benchmark " + m.kind);
}

// The shell's mode (RFC 005 rule 38): the Host started once with the page's transport, every
// control message answered with its encoded replies, and a paced slice every tick of the
// worker's clock while the run is running, its display batch written after each.
let shellPace = 1;
let shellTimer = null;

function postReplies() {
  const bytes = hostBytes().subarray(u(host.exports.florn_out_ptr()), u(host.exports.florn_out_ptr()) + u(host.exports.florn_out_len()));
  let at = 0;
  while (at + 4 <= bytes.length) {
    const len = new DataView(bytes.buffer, bytes.byteOffset + at, 4).getUint32(0, true);
    const copy = bytes.slice(at + 4, at + 4 + len);
    self.postMessage({ type: "reply", buffer: copy.buffer }, [copy.buffer]);
    at += 4 + len;
  }
}

// What the Host logged and no reply carried is sent before the worker's turn ends. The display is
// written after the replies, and the drop a write finds (the ring's; the page's queue's, told by
// `display-dropped`; rule 14) is logged only then. With no later reply to carry it, as after the
// last write of a stop, the page would never hear of it, and its chart would say "no trade" of
// spans whose samples are gone (RFC 017 rule 3). Only the shell's worker sends it: the kit's paced
// run shares the `display-dropped` turn and reads the whole log at its end.
function postLogged() {
  if (shellTimer && host.exports.florn_drain_bytes() > 0) postReplies();
}

function startShell(m) {
  host.exports.florn_start(m.capacity.instances, m.capacity.memory_bytes, m.ring ? 1 : 2, 1);
  display = { writer: createWriter(m.ring, (msg, transfer) => self.postMessage(msg, transfer)), pad: 0, batches: 0, produced: 0, dropped: 0, chunks: [] };
  shellPace = Math.max(1, Math.min(4294967295, Math.floor(m.pace)));
  shellTimer = setInterval(() => {
    const t0 = performance.now();
    const n = host.exports.florn_pump_bytes(shellPace);
    if (n > 0) postReplies();
    const t1 = performance.now();
    if (n !== 0) {
      writeDisplay();
      postLogged();
    }
    const t2 = performance.now();
    memoryNow();
    const t3 = performance.now();
    profile.slices += 1;
    profile.slice_ms += t1 - t0;
    profile.display_ms += t2 - t1;
    profile.memory_ms += t3 - t2;
    profile.longest_slice_ms = Math.max(profile.longest_slice_ms, t1 - t0);
  }, 16);
}

// The browser's engine stopped the Host's module (RFC 005 rule 32): the first trap, or an error the worker
// did not catch, ends the shell's pump, calls nothing more into the instance, and tells the page once
// (guard.js).
const hostFailure = reporter({
  stop: () => {
    if (shellTimer) clearInterval(shellTimer);
    shellTimer = null;
  },
  post: (m) => self.postMessage(m),
  text: (err) => (panicText ? `the Host panicked: ${panicText.split("\n")[0]}\n${errorText(err)}\n[the Host's panic: ${panicText}]` : errorText(err)),
});
self.addEventListener("error", (e) => hostFailure(e.error || e.message));
self.addEventListener("unhandledrejection", (e) => hostFailure(e.reason));

self.onmessage = async (e) => {
  const m = e.data;
  // After a trap nothing is called into the instance (hostFailure); what the page asks gets no answer.
  if (hostFailure.done() && (m.type === "shell" || m.type === "control" || m.type === "display-dropped")) return;
  if (m.type === "shell") {
    startShell(m);
    return;
  }
  if (m.type === "control") {
    const bytes = new Uint8Array(m.buffer);
    const t0 = performance.now();
    host.exports.florn_handle_bytes(give(bytes), bytes.length);
    postReplies();
    const t1 = performance.now();
    writeDisplay();
    postLogged();
    memoryNow();
    const t2 = performance.now();
    profile.controls += 1;
    profile.control_ms += t1 - t0;
    profile.display_ms += t2 - t1;
    profile.longest_control_ms = Math.max(profile.longest_control_ms, t1 - t0);
    return;
  }
  if (m.type === "profile") {
    const out = { ...profile };
    if (m.reset) for (const k of Object.keys(profile)) profile[k] = 0;
    self.postMessage({ type: "profile", id: m.id, ...out });
    return;
  }
  if (m.type === "memory") {
    // The sum now and its peak since the last reset; `reset` starts the peak from now.
    if (m.reset) memoryPeak = 0;
    self.postMessage({ type: "memory", id: m.id, ...memoryNow() });
    return;
  }
  if (m.type === "pace") {
    shellPace = Math.max(1, Math.min(4294967295, Math.floor(m.ticks)));
    return;
  }
  if (m.type === "display-dropped") {
    // The page's queue let records go (rule 14): the run's log records it.
    const [lo, hi] = words(m.records);
    host.exports.florn_display_dropped(lo, hi, 1, m.run);
    postLogged();
    return;
  }
  if (m.type === "flushed") {
    if (flushed) flushed();
    flushed = null;
    return;
  }
  try {
    const result = m.type === "scenario" ? await runScenario(m) : runBench(m);
    self.postMessage({ type: "done", result });
  } catch (err) {
    self.postMessage({ type: "error", error: errorText(err) });
  }
};

(async () => {
  const bytes = await (await fetch("florn_host.wasm")).arrayBuffer();
  const { instance } = await WebAssembly.instantiate(bytes, { florn });
  hostRaw = instance.exports;
  host = { exports: guard(hostRaw, hostFailure).exports };
  hostMemory = hostRaw.memory;
  table = hostRaw.__indirect_function_table;
  // Rule 32: nothing is posted to this worker before it says it is ready.
  self.postMessage({ type: "ready" });
})().catch((err) => self.postMessage({ type: "error", error: errorText(err) }));

// What is said of an error that stopped the worker: its name and message, then its stack. Chromium's
// stack begins with the message and WebKit's does not (PR-74's audit: a trap in a WebKit run said only
// its WebAssembly frames, and what it was could not be told), so the message is put first where the
// stack does not already hold it. A trap in the Host's module also says how much memory the module
// held when it was raised (PR-74c: an out-of-bounds access that comes and goes is told from one that
// follows the memory by this), and the call the script was making is in the stack.
function errorText(err) {
  const said = String(err);
  const stack = err && err.stack ? String(err.stack) : "";
  const text = stack.includes(said) ? stack : stack ? `${said}\n${stack}` : said;
  if (err instanceof WebAssembly.RuntimeError && hostMemory) {
    try {
      return `${text}\n[the Host's memory: ${hostMemory.buffer.byteLength / 65536} pages of 64 KiB]`;
    } catch (_) {
      return text;
    }
  }
  return text;
}
