//! The worker module's exports.

use std::cell::RefCell;
use std::fmt::Write as _;

use florn_control::display::{DisplayPath, Transport, encode_all};
use florn_control::{Answer, Command, Envelope, Message, Query, SeedChoice, Subscription, Unit};
use florn_engine::{bench, cases};
use florn_engine_web::WebEngine;
use florn_host::{Controller, Options};
use florn_platform_web::WebPlatform;

#[link(wasm_import_module = "florn")]
unsafe extern "C" {
    /// A panic's text, for the worker's script to log and report (RFC 005 rule 10: the Host
    /// says what failed).
    fn host_panic(ptr: *const u8, len: u32);
}

thread_local! {
    static CONTROLLER: RefCell<Option<Controller<WebEngine>>> = const { RefCell::new(None) };
    /// The text or bytes of the last reply, read through `florn_out_ptr` and `florn_out_len`.
    static OUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    /// The last display batch (RFC 005 rule 14), read through `florn_display_ptr` after
    /// `florn_take_display` gave its length; the worker's script writes it to the transport.
    static DISPLAY: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

fn set_out(bytes: Vec<u8>) {
    OUT.with(|o| *o.borrow_mut() = bytes);
}

/// A buffer of `len` zero bytes the worker fills and then passes back by pointer and length.
#[unsafe(no_mangle)]
pub extern "C" fn florn_alloc(len: u32) -> *mut u8 {
    let mut v = vec![0u8; len as usize];
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

/// Take back a buffer of `florn_alloc`.
///
/// # Safety
/// `ptr` came from `florn_alloc(len)` and is taken back once.
unsafe fn take(ptr: *mut u8, len: u32) -> Vec<u8> {
    unsafe { Vec::from_raw_parts(ptr, len as usize, len as usize) }
}

#[unsafe(no_mangle)]
pub extern "C" fn florn_out_ptr() -> *const u8 {
    OUT.with(|o| o.borrow().as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn florn_out_len() -> u32 {
    OUT.with(|o| o.borrow().len() as u32)
}

/// The Host over this worker, with the capacity the page gives (RFC 003 rule 20), the
/// display transport the page reads from (RFC 005 rule 14: 1 the ring in shared memory, 2
/// messages, 0 none, for a page that draws nothing), and whether the trace's records and
/// the payloads are kept (1: the application's timeline and inspectors read them; 0: the
/// kit's page, which reads the digest).
#[unsafe(no_mangle)]
pub extern "C" fn florn_start(instances: u32, memory_bytes: f64, transport: u32, keep: u32) -> i32 {
    // A panic in the Host is otherwise an `unreachable` trap without a word: its text goes to
    // the worker's script, which logs it and reports it as the Host's error.
    std::panic::set_hook(Box::new(|info| {
        let text = info.to_string();
        // SAFETY: a live string's pointer and length, read by the script before the call returns.
        unsafe { host_panic(text.as_ptr(), text.len() as u32) }
    }));
    let platform = WebPlatform::with_capacity(u64::from(instances), memory_bytes.max(0.0) as u64);
    let mut c = Controller::new(
        WebEngine::new(),
        florn_host::run::default_admission(),
        Box::new(platform),
        crate::domains::domains(),
        Options {
            keep_records: keep != 0,
            keep_payloads: keep != 0,
            ..Options::browser()
        },
    );
    match transport {
        1 => c.set_transport(Transport::Shared),
        2 => c.set_transport(Transport::Messages),
        _ => {}
    }
    CONTROLLER.with(|slot| *slot.borrow_mut() = Some(c));
    0
}

fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn opt_str(v: &Option<String>) -> String {
    v.as_deref().map_or("null".into(), json_str)
}

/// One reply as JSON: a notification as RFC 007's JSON line, an answer by kind.
fn message_json(m: &Message) -> String {
    match m {
        Message::Notification(n) => n.to_json(),
        Message::Answer(a) => match a {
            Answer::RunState(r) => format!(
                "{{\"kind\":\"run-state\",\"state\":\"{}\",\"handled\":{},\"records\":{},\"chain\":{},\"seed\":{},\"ended\":{},\"reproducible\":{},\"run_id\":{}}}",
                r.state.as_str(),
                r.handled,
                r.records,
                opt_str(&r.chain),
                r.seed.map_or("null".into(), |s| s.to_string()),
                opt_str(&r.ended),
                r.reproducible,
                opt_str(&r.run_id)
            ),
            Answer::Admitted {
                module,
                admitted_sha256,
            } => format!(
                "{{\"kind\":\"admitted\",\"module\":{},\"source\":{},\"admitted\":{},\"contract\":{},\"module_kind\":{}}}",
                json_str(&module.name),
                json_str(&module.source_sha256),
                json_str(admitted_sha256),
                json_str(&module.contract),
                json_str(&module.kind)
            ),
            Answer::Support(s) => format!(
                "{{\"kind\":\"support\",\"engine\":{},\"engine_version\":{},\"host_build\":{},\"arch\":{},\"florn\":{},\"control\":{}}}",
                json_str(&s.engine),
                json_str(&s.engine_version),
                json_str(&s.host_build),
                json_str(&s.arch),
                json_str(&s.florn_version),
                s.control_version
            ),
            Answer::Capacity(c) => format!(
                "{{\"kind\":\"capacity\",\"instances\":{},\"memory_bytes\":{}}}",
                c.instances, c.memory_bytes
            ),
            Answer::Exported { name, bytes, .. } => format!(
                "{{\"kind\":\"exported\",\"name\":{},\"len\":{}}}",
                json_str(name),
                bytes.len()
            ),
            Answer::Done => "{\"kind\":\"done\"}".into(),
            Answer::Intervened { accepted, .. } => {
                format!("{{\"kind\":\"intervened\",\"accepted\":{accepted}}}")
            }
            other => format!(
                "{{\"kind\":{}}}",
                json_str(&format!("{other:?}").chars().take(40).collect::<String>())
            ),
        },
        Message::Telemetry(t) => format!(
            "{{\"kind\":\"telemetry\",\"actor\":{},\"channel\":{},\"len\":{}}}",
            t.actor,
            t.channel,
            t.payload.len()
        ),
        Message::Progress(p) => format!(
            "{{\"kind\":\"progress\",\"handled\":{},\"records\":{}}}",
            p.handled, p.records
        ),
        other => format!(
            "{{\"kind\":{}}}",
            json_str(&format!("{other:?}").chars().take(40).collect::<String>())
        ),
    }
}

fn replies_json(replies: &[Message]) -> String {
    let items: Vec<String> = replies.iter().map(message_json).collect();
    format!("[{}]", items.join(","))
}

/// Send one message to the controller; the replies as JSON in `OUT`; their count, or -1
/// before `florn_start`.
fn send(m: Message) -> i32 {
    CONTROLLER.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(c) = slot.as_mut() else {
            set_out(b"[]".to_vec());
            return -1;
        };
        let replies = c.handle(Envelope::new(m));
        let n = replies.len() as i32;
        set_out(replies_json(&replies).into_bytes());
        n
    })
}

/// # Safety
/// `ptr` and `len` are a buffer of `florn_alloc`, taken back here.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn florn_load_scenario(ptr: *mut u8, len: u32) -> i32 {
    // SAFETY: the worker's script passes back a buffer of `florn_alloc` with its length, once.
    let bytes = unsafe { take(ptr, len) };
    send(Message::Command(Command::LoadScenario { bytes }))
}

/// # Safety
/// As `florn_load_scenario`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn florn_load_module(ptr: *mut u8, len: u32) -> i32 {
    // SAFETY: the worker's script passes back a buffer of `florn_alloc` with its length, once.
    let bytes = unsafe { take(ptr, len) };
    send(Message::Command(Command::LoadModule { bytes }))
}

/// # Safety
/// As `florn_load_scenario`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn florn_admit(ptr: *mut u8, len: u32) -> i32 {
    // SAFETY: the worker's script passes back a buffer of `florn_alloc` with its length, once.
    let bytes = unsafe { take(ptr, len) };
    send(Message::Command(Command::Admit { bytes }))
}

/// The admission step on its own, under the conformance kit's limits (the defaults with 2 MiB
/// of memory): the source and admitted hashes, as the kit records them (RFC 003 §10,
/// transformed bytes).
///
/// # Safety
/// As `florn_load_scenario`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn florn_admit_kit(ptr: *mut u8, len: u32) -> i32 {
    // SAFETY: the worker's script passes back a buffer of `florn_alloc` with its length, once.
    let bytes = unsafe { take(ptr, len) };
    let mut limits = Options::default().class_defaults;
    limits.memory_bytes = 2 * 1024 * 1024;
    let cost_model = COST_MODEL.with(|c| c.get());
    match florn_host::run::default_admission().admit_under("module", &bytes, &limits, cost_model) {
        Ok(a) => {
            set_out(
                format!(
                    "[{{\"kind\":\"admitted\",\"source\":{},\"admitted\":{}}}]",
                    json_str(&a.source_hex()),
                    json_str(&a.admitted_hex())
                )
                .into_bytes(),
            );
            0
        }
        Err(e) => {
            set_out(
                format!(
                    "[{{\"kind\":\"refused\",\"codes\":{}}}]",
                    json_str(&format!("{:?}", e.codes()))
                )
                .into_bytes(),
            );
            -1
        }
    }
}

/// A new run: the seed given as two words when `given` is not zero, else chosen by the platform.
#[unsafe(no_mangle)]
pub extern "C" fn florn_new_run(seed_lo: u32, seed_hi: u32, given: i32, swap: i32) -> i32 {
    let seed = if given != 0 {
        SeedChoice::Given((u64::from(seed_hi) << 32) | u64::from(seed_lo))
    } else {
        SeedChoice::Choose
    };
    let residency = if swap != 0 {
        florn_control::Residency::Swap
    } else {
        florn_control::Residency::Resident
    };
    send(Message::Command(Command::NewRun { seed, residency }))
}

/// A cap on the resident set of swapping runs (RFC 009 rule 13: the kit's pools of one and
/// two); 0 lifts it.
#[unsafe(no_mangle)]
pub extern "C" fn florn_set_resident_limit(limit: u32) -> i32 {
    CONTROLLER.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(c) = slot.as_mut() else {
            return -1;
        };
        c.set_resident_limit((limit > 0).then_some(u64::from(limit)));
        0
    })
}

/// Advance to the tick given as two words.
#[unsafe(no_mangle)]
pub extern "C" fn florn_advance(tick_lo: u32, tick_hi: u32) -> i32 {
    send(Message::Command(Command::Advance {
        unit: Unit::ToTick((u64::from(tick_hi) << 32) | u64::from(tick_lo)),
    }))
}

#[unsafe(no_mangle)]
pub extern "C" fn florn_subscribe_events() -> i32 {
    send(Message::Subscribe(Subscription::Events))
}

/// The display stream from the next advance on (RFC 005 rule 14).
#[unsafe(no_mangle)]
pub extern "C" fn florn_subscribe_display() -> i32 {
    send(Message::Subscribe(Subscription::Display))
}

/// The display batch since the last take, encoded: its length in bytes (a multiple of
/// sixteen), the bytes at `florn_display_ptr`; -1 before `florn_start`.
#[unsafe(no_mangle)]
pub extern "C" fn florn_take_display() -> i32 {
    CONTROLLER.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(c) = slot.as_mut() else {
            return -1;
        };
        let bytes = encode_all(&c.take_display());
        let n = bytes.len() as i32;
        DISPLAY.with(|d| *d.borrow_mut() = bytes);
        n
    })
}

/// The notifications logged since the last reply (the display path's drops reported after the
/// run's last advance): as JSON, their count.
#[unsafe(no_mangle)]
pub extern "C" fn florn_drain() -> i32 {
    CONTROLLER.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(c) = slot.as_mut() else {
            return -1;
        };
        let replies = c.drain();
        let n = replies.len() as i32;
        set_out(replies_json(&replies).into_bytes());
        n
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn florn_display_ptr() -> *const u8 {
    DISPLAY.with(|d| d.borrow().as_ptr())
}

/// Records the display path dropped, as two words, on the ring (`path` 0) or in the message
/// queue (1), of the display run `run`: the run's log records them as `telemetry.dropped` when
/// that is the present display run.
#[unsafe(no_mangle)]
pub extern "C" fn florn_display_dropped(lo: u32, hi: u32, path: u32, run: u32) -> i32 {
    CONTROLLER.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(c) = slot.as_mut() else {
            return -1;
        };
        let records = (u64::from(hi) << 32) | u64::from(lo);
        let path = if path == 0 {
            DisplayPath::Ring
        } else {
            DisplayPath::Messages
        };
        c.display_dropped_of(run as u16, records, path);
        0
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn florn_run_state() -> i32 {
    send(Message::Query(Query::RunState))
}

#[unsafe(no_mangle)]
pub extern "C" fn florn_support() -> i32 {
    send(Message::Query(Query::Support))
}

/// A slice of a paced advance (RFC 005 rule 26): the controller's `pump`.
#[unsafe(no_mangle)]
pub extern "C" fn florn_pump(max_ticks: u32) -> i32 {
    CONTROLLER.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(c) = slot.as_mut() else {
            return -1;
        };
        let replies = c.pump(u64::from(max_ticks));
        let n = replies.len() as i32;
        set_out(replies_json(&replies).into_bytes());
        n
    })
}

/// The transport's form: one encoded control message in, the encoded replies through the
/// controller's byte interface, rendered as JSON for the page. The encoder and the decoder are
/// exercised in the browser on both directions.
///
/// # Safety
/// As `florn_load_scenario`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn florn_handle(ptr: *mut u8, len: u32) -> i32 {
    // SAFETY: the worker's script passes back a buffer of `florn_alloc` with its length, once.
    let bytes = unsafe { take(ptr, len) };
    CONTROLLER.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(c) = slot.as_mut() else {
            return -1;
        };
        let encoded = c.handle_bytes(&bytes);
        let replies: Vec<Message> = encoded
            .iter()
            .filter_map(|b| florn_control::decode(b).ok().map(|e| e.message))
            .collect();
        let n = replies.len() as i32;
        set_out(replies_json(&replies).into_bytes());
        n
    })
}

/// The transport's form for the shell (RFC 005 rule 25): one encoded control message in, the
/// encoded replies in `OUT`, each as a 4-byte little-endian length then its bytes; their
/// count, or -1 before `florn_start`. The shell decodes them itself.
///
/// # Safety
/// As `florn_load_scenario`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn florn_handle_bytes(ptr: *mut u8, len: u32) -> i32 {
    // SAFETY: the worker's script passes back a buffer of `florn_alloc` with its length, once.
    let bytes = unsafe { take(ptr, len) };
    CONTROLLER.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(c) = slot.as_mut() else {
            return -1;
        };
        let encoded = c.handle_bytes(&bytes);
        let n = encoded.len() as i32;
        set_out(frame_all(&encoded));
        n
    })
}

/// A slice of a paced advance for the shell: as `florn_pump`, the replies encoded and framed.
#[unsafe(no_mangle)]
pub extern "C" fn florn_pump_bytes(max_ticks: u32) -> i32 {
    CONTROLLER.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(c) = slot.as_mut() else {
            return -1;
        };
        let replies = c.pump(u64::from(max_ticks));
        let encoded: Vec<Vec<u8>> = replies
            .iter()
            .map(|m| florn_control::encode(&Envelope::new(m.clone())))
            .collect();
        let n = encoded.len() as i32;
        set_out(frame_all(&encoded));
        n
    })
}

/// The log's lines since the last reply, encoded and framed (as `florn_drain`).
#[unsafe(no_mangle)]
pub extern "C" fn florn_drain_bytes() -> i32 {
    CONTROLLER.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(c) = slot.as_mut() else {
            return -1;
        };
        let encoded: Vec<Vec<u8>> = c
            .drain()
            .iter()
            .map(|m| florn_control::encode(&Envelope::new(m.clone())))
            .collect();
        let n = encoded.len() as i32;
        set_out(frame_all(&encoded));
        n
    })
}

fn frame_all(messages: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::with_capacity(messages.iter().map(|m| m.len() + 4).sum());
    for m in messages {
        out.extend_from_slice(&(m.len() as u32).to_le_bytes());
        out.extend_from_slice(m);
    }
    out
}

/// The run record of the current run (`export`, confirmed): the bytes in `OUT`, or -1. A run
/// whose trace cannot be read whole (a branch) gives the record without it, which is what the
/// Host then offers.
#[unsafe(no_mangle)]
pub extern "C" fn florn_export_record() -> i32 {
    CONTROLLER.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(c) = slot.as_mut() else {
            return -1;
        };
        for trace in [true, false] {
            let replies = c.handle(Envelope::new(Message::Command(Command::Export {
                kind: florn_control::ExportKind::RunRecord {
                    trace,
                    payloads: false,
                },
                confirmed: true,
            })));
            for m in replies {
                if let Message::Answer(Answer::Exported { bytes, .. }) = m {
                    let n = bytes.len() as i32;
                    set_out(bytes);
                    return n;
                }
            }
        }
        set_out(Vec::new());
        -1
    })
}

/// A checkpoint of the run at this boundary (RFC 009 rule 2) and its file (rule 6): the bytes,
/// or -1 when none was taken or kept, or -2 when the run has stopped and refuses one, with the
/// replies as JSON. The kit's page proves a checkpoint crosses the Hosts.
#[unsafe(no_mangle)]
pub extern "C" fn florn_checkpoint() -> i32 {
    CONTROLLER.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(c) = slot.as_mut() else {
            return -1;
        };
        let replies = c.handle(Envelope::new(Message::Command(Command::Checkpoint)));
        if replies
            .iter()
            .any(|m| matches!(m, Message::Notification(n) if n.code == "checkpoint.run-stopped"))
        {
            set_out(replies_json(&replies).into_bytes());
            return -2;
        }
        let index = c
            .handle(Envelope::new(Message::Query(Query::Checkpoints)))
            .into_iter()
            .find_map(|m| match m {
                Message::Answer(Answer::Checkpoints(list)) if !list.is_empty() => {
                    Some(list.len() as u32 - 1)
                }
                _ => None,
            });
        let Some(index) = index else {
            set_out(Vec::new());
            return -1;
        };
        let replies = c.handle(Envelope::new(Message::Command(Command::Export {
            kind: florn_control::ExportKind::Checkpoint { index },
            confirmed: true,
        })));
        for m in replies {
            if let Message::Answer(Answer::Exported { bytes, .. }) = m {
                let n = bytes.len() as i32;
                set_out(bytes);
                return n;
            }
        }
        set_out(Vec::new());
        -1
    })
}

/// A branch from the current instant (RFC 009 rule 10, `branch`): the replies as JSON.
#[unsafe(no_mangle)]
pub extern "C" fn florn_branch() -> i32 {
    send(Message::Command(Command::Branch))
}

/// The parent's record of a branch (RFC 009 rule 11; `export { kind: parent-record }`,
/// confirmed): the bytes in `OUT`, or -1.
#[unsafe(no_mangle)]
pub extern "C" fn florn_export_parent() -> i32 {
    CONTROLLER.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(c) = slot.as_mut() else {
            return -1;
        };
        let replies = c.handle(Envelope::new(Message::Command(Command::Export {
            kind: florn_control::ExportKind::ParentRecord,
            confirmed: true,
        })));
        for m in replies {
            if let Message::Answer(Answer::Exported { bytes, .. }) = m {
                let n = bytes.len() as i32;
                set_out(bytes);
                return n;
            }
        }
        set_out(Vec::new());
        -1
    })
}

/// A run from a checkpoint file (RFC 009 rule 6, `load-checkpoint`): the replies as JSON.
///
/// # Safety
/// As `florn_load_scenario`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn florn_load_checkpoint(ptr: *mut u8, len: u32) -> i32 {
    // SAFETY: as above.
    let bytes = unsafe { take(ptr, len) };
    send(Message::Command(Command::LoadCheckpoint { bytes }))
}

/// A replay of a run record (RFC 005 rule 26, `replay`): the replies as JSON.
///
/// # Safety
/// As `florn_load_scenario`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn florn_replay(ptr: *mut u8, len: u32) -> i32 {
    // SAFETY: as above.
    let record = unsafe { take(ptr, len) };
    send(Message::Command(Command::Replay { record }))
}

/// The crossing benchmark (RFC 005 rule 11) over the kit's crossing guest, given as bytes:
/// the figures as JSON.
///
/// # Safety
/// As `florn_load_scenario`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn florn_bench_crossing(ptr: *mut u8, len: u32, scale: u32) -> i32 {
    // SAFETY: as above.
    let raw = unsafe { take(ptr, len) };
    match bench_crossing(&raw, u64::from(scale)) {
        Ok(json) => {
            set_out(json.into_bytes());
            0
        }
        Err(e) => {
            set_out(json_str(&e).into_bytes());
            -1
        }
    }
}

/// The adapter cases of floats, lists and the post-return call (PR-37) over this adapter: the
/// cases `florn_engine::cases::run` gives, as JSON `[{"case": ..., "error": null | text}]`; the
/// status is the number that failed.
#[unsafe(no_mangle)]
pub extern "C" fn florn_abi_cases() -> i32 {
    let results = cases::run(&mut WebEngine::new);
    let items: Vec<String> = results
        .iter()
        .map(|c| {
            format!(
                "{{\"case\":{},\"error\":{}}}",
                json_str(c.name),
                c.outcome
                    .as_ref()
                    .err()
                    .map_or("null".into(), |e| json_str(e))
            )
        })
        .collect();
    set_out(format!("[{}]", items.join(",")).into_bytes());
    results.iter().filter(|c| c.outcome.is_err()).count() as i32
}

/// The run that has ended against the text of a results file (RFC 013 rule 21: every other Host and
/// engine is compared to the file by rule 20, as a second run), by the Host's own comparison: JSON
/// `{"outcome", "agrees", "compared", "differing", "other_work", "line"}`. The run must have been
/// started to keep its records (`florn_start` with `keep`); -1 when it did not, or there is none.
///
/// # Safety
/// As `florn_load_scenario`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn florn_compare_results(ptr: *mut u8, len: u32) -> i32 {
    // SAFETY: as above.
    let file = String::from_utf8_lossy(&unsafe { take(ptr, len) }).into_owned();
    CONTROLLER.with(|slot| {
        let slot = slot.borrow();
        let Some(run) = slot.as_ref().and_then(|c| c.run()) else {
            set_out(b"{\"error\":\"there is no run\"}".to_vec());
            return -1;
        };
        match run.against_results(&file) {
            Ok(g) => {
                set_out(
                    format!(
                        "{{\"outcome\":{},\"agrees\":{},\"compared\":{},\"differing\":{},\"other_work\":{},\"line\":{}}}",
                        json_str(g.word()),
                        g.agrees(),
                        g.compared(),
                        g.differing(),
                        g.consumption_differing(),
                        json_str(&g.line())
                    )
                    .into_bytes(),
                );
                0
            }
            Err(_) => {
                set_out(b"{\"error\":\"the run kept no records or payloads\"}".to_vec());
                -1
            }
        }
    })
}

/// The table of `bit_identity` (RFC 013 rule 19, control 4) in this engine against the text of the
/// file the kit recorded: JSON `{"ok", "lines", "problems"}`; the status is the number of
/// differences, 0 when every line agrees.
///
/// # Safety
/// As `florn_load_scenario`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn florn_bit_identity(ptr: *mut u8, len: u32) -> i32 {
    // SAFETY: as above.
    let file = String::from_utf8_lossy(&unsafe { take(ptr, len) }).into_owned();
    match florn_domain_circuit::bits::compare(&file, &florn_domain_circuit::bits::table()) {
        Ok(lines) => {
            set_out(format!("{{\"ok\":true,\"lines\":{lines},\"problems\":[]}}").into_bytes());
            0
        }
        Err(problems) => {
            let items: Vec<String> = problems.iter().map(|p| json_str(p)).collect();
            set_out(
                format!(
                    "{{\"ok\":false,\"lines\":0,\"problems\":[{}]}}",
                    items.join(",")
                )
                .into_bytes(),
            );
            problems.len() as i32
        }
    }
}

thread_local! {
    /// The cost-model version the kit's benches admit under (RFC 010 rule 9).
    static COST_MODEL: std::cell::Cell<u32> = const { std::cell::Cell::new(florn_host::run::COST_MODEL_VERSION) };
}

/// The cost-model version new runs and the benches admit under (`set-cost-model`): the
/// replies as JSON, -1 for a version this Host lacks.
#[unsafe(no_mangle)]
pub extern "C" fn florn_set_cost_model(version: u32) -> i32 {
    if florn_host::run::cost_table(version).is_none() {
        set_out(b"[]".to_vec());
        return -1;
    }
    COST_MODEL.with(|c| c.set(version));
    send(Message::Command(Command::SetCostModel { version }))
}

fn admit(name: &str, raw: &[u8]) -> Result<(Vec<u8>, Vec<u8>), String> {
    let mut limits = Options::default().class_defaults;
    limits.memory_bytes = 2 * 1024 * 1024;
    let admitted = florn_host::run::default_admission()
        .admit_under(name, raw, &limits, COST_MODEL.with(|c| c.get()))
        .map_err(|e| format!("{:?}", e.codes()))?;
    let config =
        florn_host::run::default_config(&admitted).map_err(|e| format!("{:?}", e.codes()))?;
    Ok((admitted.bytes.clone(), config))
}

fn bench_crossing(raw: &[u8], scale: u64) -> Result<String, String> {
    let (metered, config) = admit("crossing", raw)?;
    let spec = bench::core_import_spec();
    let clock = florn_platform_web::now_seconds;
    let figures = bench::crossing(
        &mut WebEngine::new,
        bench::Subject {
            name: "crossing",
            raw,
            metered: &metered,
            config: &config,
        },
        &spec,
        scale,
        &clock,
    )?;
    let items: Vec<String> = figures
        .iter()
        .map(|c| {
            format!(
                "{{\"bytes\":{},\"metered\":{},\"micros\":{}}}",
                c.bytes, c.metered, c.micros
            )
        })
        .collect();
    Ok(format!("[{}]", items.join(",")))
}

/// The hash benchmark (RFC 005 rule 22): BLAKE3 against SHA-256 at 64 bytes, 1,500 bytes and
/// 64 KiB, as the trace digests every effect's payload; the figures as JSON.
#[unsafe(no_mangle)]
pub extern "C" fn florn_bench_hash(scale: u32) -> i32 {
    use sha2::Digest;
    let clock = florn_platform_web::now_seconds;
    let mut items = Vec::new();
    for size in [64usize, 1_500, 65_536] {
        let payload: Vec<u8> = (0..size).map(|i| (i * 7) as u8).collect();
        let n = (match size {
            64 => 200_000,
            1_500 => 50_000,
            _ => 2_000,
        } / u64::from(scale).max(1))
        .max(10);
        let mut sink = 0u8;
        let blake3_micros = bench::best_of(5, n, &clock, || {
            sink ^= blake3::hash(&payload).as_bytes()[0];
            Ok(())
        });
        let sha256_micros = bench::best_of(5, n, &clock, || {
            sink ^= sha2::Sha256::digest(&payload)[0];
            Ok(())
        });
        std::hint::black_box(sink);
        match (blake3_micros, sha256_micros) {
            (Ok(b), Ok(s)) => items.push(format!(
                "{{\"bytes\":{size},\"blake3_micros\":{b},\"sha256_micros\":{s}}}"
            )),
            _ => {
                set_out(b"\"the hash benchmark failed\"".to_vec());
                return -1;
            }
        }
    }
    set_out(format!("[{}]", items.join(",")).into_bytes());
    0
}

/// The cost benchmark (RFC 003 section 7, step 2) for one guest given as bytes, named so that
/// the message of each activation is the guest's: the figure as JSON.
///
/// # Safety
/// As `florn_load_scenario`, for both buffers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn florn_bench_cost(
    ptr: *mut u8,
    len: u32,
    name_ptr: *mut u8,
    name_len: u32,
    activations: u32,
) -> i32 {
    // SAFETY: as above.
    let raw = unsafe { take(ptr, len) };
    // SAFETY: as above, for the name's buffer.
    let name = String::from_utf8_lossy(&unsafe { take(name_ptr, name_len) }).into_owned();
    match bench_cost(&name, &raw, u64::from(activations)) {
        Ok(json) => {
            set_out(json.into_bytes());
            0
        }
        Err(e) => {
            set_out(json_str(&e).into_bytes());
            -1
        }
    }
}

fn bench_cost(name: &str, raw: &[u8], activations: u64) -> Result<String, String> {
    let (metered, config) = admit(name, raw)?;
    let spec = bench::core_import_spec();
    let clock = florn_platform_web::now_seconds;
    let protocol = name == "bench_protocol";
    let payload = move |ordinal: u64| {
        if protocol {
            bench::protocol_buffer(ordinal)
        } else {
            ordinal.to_le_bytes().to_vec()
        }
    };
    let c = bench::cost(
        &mut WebEngine::new,
        bench::Subject {
            name,
            raw,
            metered: &metered,
            config: &config,
        },
        &spec,
        activations,
        &payload,
        &clock,
    )?;
    Ok(format!(
        "{{\"guest\":{},\"cost_model\":{},\"activations\":{},\"unmetered_micros\":{},\"metered_micros\":{},\"units_per_activation\":{}}}",
        json_str(&c.guest),
        COST_MODEL.with(|c| c.get()),
        c.activations,
        c.unmetered_micros,
        c.metered_micros,
        c.units_per_activation
    ))
}
