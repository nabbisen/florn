//! The browser shell (RFC 005 rules 38 to 41; external design §3): Leptos on the main thread
//! over the view model and the scene. The page's loader (`www/app.js`) owns the worker, the
//! service worker and the display transport, and hands this module a `Bridge` of the few
//! things it needs from the page; this module hands the loader every control message to send
//! and draws the scene once per animation frame from what the loader read.
//!
//! The rules learned in Stage 0 (rule 39) hold here: the 60 Hz path never enters the reactive
//! graph (the view model lives in a `RefCell`, the panels re-render from a revision signal
//! bumped a few times per second); a field is set only when the selection changes and never
//! while a person types; no panic escapes a handler (`try_borrow`); every list is one Tab
//! stop; the canvas has its twin in the actors list and its description; every string is a
//! catalogue key; status is never colour alone.
mod catalogue;
mod draw;
mod i18n_gen;
mod panels;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use florn_ui_model::florn_control::display::decode_all;
use florn_ui_model::florn_control::{Envelope, FileKind, Pacing, decode, encode};
use florn_ui_model::{Selection, ViewModel};
use leptos::prelude::*;
use wasm_bindgen::prelude::*;

use i18n_gen::i18n::*;

pub use catalogue::Lang;

/// What the page gives the shell (duck-typed, defined in `www/app.js`).
#[wasm_bindgen]
extern "C" {
    pub type Bridge;
    /// Post one encoded control message to the Host's worker.
    #[wasm_bindgen(method)]
    fn send(this: &Bridge, bytes: &[u8]);
    /// The ticks the worker advances per slice while running.
    #[wasm_bindgen(method)]
    fn pace(this: &Bridge, ticks_per_slice: f64);
    /// Every display record since the last read, as bytes.
    #[wasm_bindgen(method, js_name = readDisplay)]
    fn read_display(this: &Bridge) -> js_sys::Uint8Array;
    /// Hand a file to the person.
    #[wasm_bindgen(method)]
    fn download(this: &Bridge, name: &str, bytes: &[u8], mime: &str);
    /// Fetch a bundled scenario and its modules; the loader calls `shell_module` and
    /// `shell_scenario` with them.
    #[wasm_bindgen(method, js_name = loadLab)]
    fn load_lab(this: &Bridge, name: &str);
    /// Ask for a file of a kind (`scenario`, `record`, `module`, `checkpoint`); the loader calls
    /// `shell_file`.
    #[wasm_bindgen(method, js_name = pickFile)]
    fn pick_file(this: &Bridge, kind: &str);
    /// Keep a file in origin storage (RFC 009 rule 16), by its hash with its name and kind
    /// (`enum(file-kind)`); the loader then calls `shell_files` with the list.
    #[wasm_bindgen(method)]
    fn store(this: &Bridge, kind: &str, name: &str, bytes: &[u8]);
    /// Reopen a stored file by its key: the loader hands it back as the file it is.
    #[wasm_bindgen(method, js_name = openStored)]
    fn open_stored(this: &Bridge, key: &str);
    /// Hand a stored file to the person as a download.
    #[wasm_bindgen(method, js_name = exportStored)]
    fn export_stored(this: &Bridge, key: &str);
    /// The operating system's reduced-motion preference.
    #[wasm_bindgen(method, js_name = reducedMotion)]
    fn reduced_motion(this: &Bridge) -> bool;
    /// Where the page came from and whether it is isolated, for the about line.
    #[wasm_bindgen(method)]
    fn origin(this: &Bridge) -> String;
    #[wasm_bindgen(method)]
    fn isolated(this: &Bridge) -> bool;
}

/// The step units a person can choose (§3.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepUnit {
    Event,
    Instant,
    Tick,
}

/// The speeds a person can choose: logical ticks per wall-clock second (§3.3).
pub const SPEEDS: [u64; 5] = [100, 1_000, 10_000, 100_000, 0];
/// Slices per second the worker paces at.
const SLICES_PER_SECOND: f64 = 60.0;

/// What a lab is: its scenario's name, for the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lab {
    pub name: String,
}

/// State the panels share: the view model, non-reactive; a few signals for what a person
/// changes and what the status line shows a few times a second.
#[derive(Clone)]
pub struct Shared {
    pub vm: Rc<RefCell<ViewModel>>,
    bridge: Rc<Bridge>,
    /// Bumped when the view model changed in a way the panels show.
    pub rev: RwSignal<u64>,
    /// The status line's revision, at most four times a second.
    pub status_rev: RwSignal<u64>,
    /// Draw time in milliseconds: median and 95th percentile of the last second.
    pub frame: RwSignal<(f64, f64)>,
    /// 0 unknown, 1 available offline, 2 not available.
    pub offline: RwSignal<u8>,
    pub labs: RwSignal<Vec<Lab>>,
    /// The lab opened last, whose story the labs panel shows.
    pub lab: RwSignal<Option<String>>,
    pub step_unit: RwSignal<StepUnit>,
    pub speed: RwSignal<u64>,
    dirty: Rc<Cell<bool>>,
    last_status: Rc<Cell<f64>>,
    canvas: Rc<RefCell<Option<web_sys::HtmlCanvasElement>>>,
    /// The plots' canvas, once the panel exists (RFC 014 rule 7).
    plot_canvas: Rc<RefCell<Option<web_sys::HtmlCanvasElement>>>,
    /// What the main canvas draws and the layout it keeps for the scenario.
    pub view: Rc<RefCell<florn_ui_scene::View>>,
    draws: Rc<RefCell<Vec<f64>>>,
    frames: Rc<Cell<u64>>,
    last_report: Rc<Cell<f64>>,
}

thread_local! {
    static SHARED: RefCell<Option<Shared>> = const { RefCell::new(None) };
    /// The codes of the last notifications received, for the journeys and for support.
    static CODES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// The shared state, for the panels (mounted after `shell_start` set it).
pub fn shared() -> Option<Shared> {
    SHARED.with(|s| s.borrow().clone())
}

fn with_shared(f: impl FnOnce(&Shared)) {
    SHARED.with(|s| {
        if let Some(s) = s.borrow().as_ref() {
            f(s);
        }
    });
}

impl Shared {
    /// Send what the view model wants sent, and have the panels render again.
    pub fn flush(&self) {
        self.send_outbox();
        self.dirty.set(true);
    }
    /// Send what the view model wants sent. Whether there was anything.
    fn send_outbox(&self) -> bool {
        let out = match self.vm.try_borrow_mut() {
            Ok(mut vm) => vm.take_outbox(),
            Err(_) => return false,
        };
        let any = !out.is_empty();
        for m in out {
            let bytes = encode(&Envelope::new(m));
            self.bridge.send(&bytes);
        }
        any
    }
    /// Change the view model as a person asked: the panels re-render at once.
    pub fn update(&self, f: impl FnOnce(&mut ViewModel)) {
        if let Ok(mut vm) = self.vm.try_borrow_mut() {
            f(&mut vm);
        }
        self.flush();
        self.rev.update(|r| *r += 1);
    }
    pub fn read<T>(&self, f: impl FnOnce(&ViewModel) -> T) -> Option<T> {
        self.vm.try_borrow().ok().map(|vm| f(&vm))
    }
    pub fn select(&self, s: Selection) {
        self.update(|vm| vm.select(s));
    }
    pub fn set_speed(&self, ticks_per_second: u64) {
        self.speed.set(ticks_per_second);
        let pacing = if ticks_per_second == 0 {
            // As fast as possible: a slice that reaches the end.
            self.bridge.pace(f64::from(u32::MAX));
            Pacing::TicksPerSecond(u64::from(u32::MAX) * 60)
        } else {
            self.bridge
                .pace((ticks_per_second as f64 / SLICES_PER_SECOND).max(1.0));
            Pacing::TicksPerSecond(ticks_per_second)
        };
        self.update(|vm| vm.set_speed(pacing));
    }
    pub fn load_lab(&self, name: &str) {
        self.lab.set(Some(name.to_string()));
        self.bridge.load_lab(name);
    }
    pub fn pick_file(&self, kind: &str) {
        self.bridge.pick_file(kind);
    }
    pub fn open_stored(&self, key: &str) {
        self.bridge.open_stored(key);
    }
    pub fn export_stored(&self, key: &str) {
        self.bridge.export_stored(key);
    }
    pub fn save_scenario(&self) {
        // A draft that could not take an actor of its scenario is not the scenario: not saved.
        let Some((name, text)) = self
            .read(|vm| {
                vm.draft
                    .can_apply()
                    .then(|| (vm.draft.name.committed.clone(), vm.draft.to_toml()))
            })
            .flatten()
        else {
            return;
        };
        let file = format!("{}.toml", if name.is_empty() { "scenario" } else { &name });
        self.bridge
            .download(&file, text.as_bytes(), "application/toml");
        // Saved: kept in this browser too (RFC 009 rule 16).
        self.bridge.store("manifest", &file, text.as_bytes());
    }
    pub fn about(&self) -> (String, bool, String) {
        (
            self.bridge.origin(),
            self.bridge.isolated(),
            env!("CARGO_PKG_VERSION").to_string(),
        )
    }
}

/// One encoded reply from the Host.
#[wasm_bindgen]
pub fn shell_reply(bytes: &[u8]) {
    with_shared(|s| {
        let Ok(env) = decode(bytes) else { return };
        if let florn_ui_model::florn_control::Message::Notification(n) = &env.message {
            CODES.with(|c| {
                let mut c = c.borrow_mut();
                c.push(n.code.clone());
                if c.len() > 50 {
                    c.remove(0);
                }
            });
        }
        // A scenario a person opened comes with a pace: its domains', or the one its lab names.
        let mut opened = None;
        if let Ok(mut vm) = s.vm.try_borrow_mut() {
            vm.apply(&env.message);
            if let Some(pace) = vm.take_opened_pace() {
                let name = vm.scenario.as_ref().map(|x| x.name.clone());
                opened = Some(lab_pace(&s.labs.get_untracked(), name.as_deref()).unwrap_or(pace));
            }
        }
        s.flush();
        if let Some(pace) = opened {
            s.set_speed(pace);
        }
        // A file the Host built goes to the person now, and to origin storage (RFC 009 rule
        // 16); a branch's parent record goes to storage only (rule 11).
        let exported =
            s.vm.try_borrow_mut()
                .ok()
                .and_then(|mut vm| vm.take_exported());
        if let Some(e) = exported {
            s.bridge.store(e.kind.as_str(), &e.name, &e.bytes);
            if !e.keep_only {
                let mime = match e.kind {
                    FileKind::Manifest => "application/toml",
                    FileKind::DiagnosticLog => "application/x-ndjson",
                    _ => "application/octet-stream",
                };
                s.bridge.download(&e.name, &e.bytes, mime);
            }
        }
    });
}

/// A scenario's text to open (a lab or a file).
#[wasm_bindgen]
pub fn shell_scenario(text: &[u8]) {
    with_shared(|s| s.update(|vm| vm.open_scenario(text.to_vec())));
}

/// A module the scenario references, by its bytes.
#[wasm_bindgen]
pub fn shell_module(bytes: &[u8]) {
    with_shared(|s| s.update(|vm| vm.load_module(bytes.to_vec())));
}

/// A module for the palette: admitted and shown before it can be placed (§3.9), and held
/// by the Host for the runs of the draft.
#[wasm_bindgen]
pub fn shell_admit(bytes: &[u8]) {
    with_shared(|s| {
        s.update(|vm| {
            vm.admit(bytes.to_vec());
            vm.load_module(bytes.to_vec());
        })
    });
}

/// A file the person chose or reopened: `scenario`, `record` (to replay), `module` or
/// `checkpoint` (a run from it, RFC 009 rule 6).
#[wasm_bindgen]
pub fn shell_file(kind: &str, bytes: &[u8]) {
    with_shared(|s| match kind {
        "scenario" => s.update(|vm| vm.open_scenario(bytes.to_vec())),
        "record" => s.update(|vm| vm.replay(bytes.to_vec())),
        "checkpoint" => s.update(|vm| vm.load_checkpoint(bytes.to_vec())),
        "module" => s.update(|vm| {
            vm.admit(bytes.to_vec());
            vm.load_module(bytes.to_vec());
        }),
        _ => {}
    });
}

/// The pace a lab names for itself (`lab.<name>.speed` of the catalogue: ticks per second, 0 for
/// as fast as possible), when the scenario opened is one of the bundled labs and its entry has one.
fn lab_pace(labs: &[Lab], scenario: Option<&str>) -> Option<u64> {
    let name = scenario?;
    labs.iter().find(|l| l.name == name)?;
    catalogue::lab_text(Lang::En, name, "speed")?
        .trim()
        .parse()
        .ok()
}

/// The bundled labs, by name, one per line.
#[wasm_bindgen]
pub fn shell_labs(names: &str) {
    with_shared(|s| {
        s.labs.set(
            names
                .lines()
                .filter(|l| !l.trim().is_empty())
                .map(|l| Lab {
                    name: l.trim().to_string(),
                })
                .collect(),
        )
    });
}

/// Origin storage's files (RFC 009 rule 16), one per line as `kind\tname\tkey\tbytes`, and
/// the cache's size.
#[wasm_bindgen]
pub fn shell_files(lines: &str, bytes: f64) {
    let files = lines
        .lines()
        .filter_map(|l| {
            let mut parts = l.split('\t');
            Some(florn_ui_model::StoredFile {
                kind: parts.next()?.to_string(),
                name: parts.next()?.to_string(),
                key: parts.next()?.to_string(),
                bytes: parts.next()?.parse().ok()?,
            })
        })
        .collect();
    with_shared(|s| s.update(|vm| vm.set_files(files, bytes.max(0.0) as u64)));
}

/// A file the browser let go from origin storage (rule 16): a plain fact.
#[wasm_bindgen]
pub fn shell_evicted(kind: &str, name: &str) {
    with_shared(|s| s.update(|vm| vm.evicted(kind, name)));
}

/// The browser's engine stopped the Host's module (rule 32): the first line of what it said. The
/// view then sends nothing, shows the code `host.engine-trapped`, and its controls are disabled.
#[wasm_bindgen]
pub fn shell_host_failed(text: &str) {
    with_shared(|s| s.update(|vm| vm.engine_trapped(text)));
}

/// Whether the page is cached for offline use (rule 35).
#[wasm_bindgen]
pub fn shell_offline(ready: bool) {
    with_shared(|s| s.offline.set(if ready { 1 } else { 2 }));
}

/// The 60 Hz path (rule 39): the display records read by the loader go to the view model and
/// the scene is drawn; the panels are told a few times a second.
#[wasm_bindgen]
pub fn shell_frame(ts: f64) {
    with_shared(|s| {
        let records = s.bridge.read_display().to_vec();
        // With nothing read as well: that settles what the Host said it had written. A read the
        // model cannot take is a loss it will see by the numbers.
        if let Ok(mut vm) = s.vm.try_borrow_mut()
            && let Some(decoded) = decode_all(&records)
        {
            let before = (vm.filling(), vm.incomplete_from());
            vm.display(&decoded);
            if !decoded.is_empty() || before != (vm.filling(), vm.incomplete_from()) {
                s.dirty.set(true);
            }
        }
        // A loss seen in what was read asks for the trace, and no message may follow that
        // would send the question.
        if s.send_outbox() {
            s.dirty.set(true);
        }
        s.frames.set(s.frames.get() + 1);
        let reduced = s.bridge.reduced_motion();
        if !reduced || s.frames.get().is_multiple_of(4) {
            draw_now(s);
            draw_plots(s);
        }
        if ts - s.last_status.get() >= 250.0 {
            s.last_status.set(ts);
            if s.dirty.replace(false) {
                s.rev.update(|r| *r += 1);
            }
            s.status_rev.update(|r| *r += 1);
        }
        if ts - s.last_report.get() >= 1000.0 {
            s.last_report.set(ts);
            let mut d = s.draws.borrow_mut();
            d.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let q = |p: f64| {
                if d.is_empty() {
                    0.0
                } else {
                    d[((d.len() - 1) as f64 * p).round() as usize]
                }
            };
            s.frame.set((q(0.5), q(0.95)));
            d.clear();
        }
    });
}

fn draw_now(s: &Shared) {
    let Some(canvas) = s.canvas.borrow().clone() else {
        return;
    };
    // The canvas's size follows the page (a panel grew, the window changed): its drawing size
    // and the viewport are kept at its size, so that what is drawn is where it is clicked.
    let dpr = window().device_pixel_ratio();
    let (w, h) = (
        f64::from(canvas.client_width()),
        f64::from(canvas.client_height()),
    );
    if w > 0.0 && h > 0.0 {
        let (pw, ph) = ((w * dpr) as u32, (h * dpr) as u32);
        let size_differs =
            s.vm.try_borrow()
                .map(|vm| {
                    (f64::from(vm.topology.viewport.size.x) - w).abs() > 0.5
                        || (f64::from(vm.topology.viewport.size.y) - h).abs() > 0.5
                })
                .unwrap_or(false);
        if canvas.width() != pw || canvas.height() != ph || size_differs {
            canvas.set_width(pw);
            canvas.set_height(ph);
            if let Ok(mut vm) = s.vm.try_borrow_mut() {
                vm.topology.viewport.size = florn_ui_model::Point {
                    x: w as f32,
                    y: h as f32,
                };
                // The market's chart is drawn over the plots' window at the canvas's size.
                if vm.workspace.scene() == florn_ui_model::workspace::SceneKind::Market {
                    vm.plots.viewport.size = vm.topology.viewport.size;
                }
                // The whole of the scene stays in view at the new size.
                s.view.borrow_mut().fit(&mut vm);
            }
        }
    }
    let Ok(vm) = s.vm.try_borrow() else {
        return;
    };
    let perf = window().performance();
    let t0 = perf.as_ref().map_or(0.0, |p| p.now());
    let scene = s.view.borrow_mut().scene(&vm, vm.topology.instant);
    let ctx: Option<web_sys::CanvasRenderingContext2d> = canvas
        .get_context("2d")
        .ok()
        .flatten()
        .and_then(|c| c.dyn_into().ok());
    if let Some(ctx) = ctx {
        draw::draw(
            &ctx,
            &scene,
            dpr,
            f64::from(vm.topology.viewport.size.x),
            f64::from(vm.topology.viewport.size.y),
            // The canvas holds the catalogue's words in the language shown (canvas.rs).
            &|key| {
                canvas
                    .get_attribute(&format!("data-word-{}", key.replace('.', "-")))
                    .unwrap_or_default()
            },
        );
    }
    s.draws
        .borrow_mut()
        .push(perf.as_ref().map_or(0.0, |p| p.now()) - t0);
}

/// The plots' canvas, once it exists: sized to its element and drawn each frame (RFC 014 rule 7).
fn draw_plots(s: &Shared) {
    let Some(canvas) = s.plot_canvas.borrow().clone() else {
        return;
    };
    let dpr = window().device_pixel_ratio();
    let (w, h) = (
        f64::from(canvas.client_width()),
        f64::from(canvas.client_height()),
    );
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let perf = window().performance();
    let t0 = perf.as_ref().map_or(0.0, |p| p.now());
    let Ok(mut vm) = s.vm.try_borrow_mut() else {
        return;
    };
    let (pw, ph) = ((w * dpr) as u32, (h * dpr) as u32);
    let size = vm.plots.viewport.size;
    if canvas.width() != pw
        || canvas.height() != ph
        || (f64::from(size.x) - w).abs() > 0.5
        || (f64::from(size.y) - h).abs() > 0.5
    {
        canvas.set_width(pw);
        canvas.set_height(ph);
        vm.plots.viewport.size = florn_ui_model::Point {
            x: w as f32,
            y: h as f32,
        };
    }
    let scene = florn_ui_scene::waveforms(&mut vm);
    let ctx: Option<web_sys::CanvasRenderingContext2d> = canvas
        .get_context("2d")
        .ok()
        .flatten()
        .and_then(|c| c.dyn_into().ok());
    if let Some(ctx) = ctx {
        draw::draw(&ctx, &scene, dpr, w, h, &|_| String::new());
    }
    s.draws
        .borrow_mut()
        .push(perf.as_ref().map_or(0.0, |p| p.now()) - t0);
}

/// What the journeys read (checklist C20): the facts a person sees, as JSON.
#[wasm_bindgen]
pub fn shell_state() -> String {
    let mut out = String::from("{}");
    with_shared(|s| {
        if let Some(text) = s.read(|vm| {
            let (scene_kind, schematic_digest) = {
                let mut view = s.view.borrow_mut();
                (
                    match vm.workspace.scene() {
                        florn_ui_model::workspace::SceneKind::Schematic => "schematic",
                        florn_ui_model::workspace::SceneKind::Topology => "topology",
                        florn_ui_model::workspace::SceneKind::Market => "market",
                    },
                    view.digest(vm),
                )
            };
            let scene = s.view.borrow_mut().scene(vm, vm.topology.instant);
            let d = &scene.description;
            let plots = {
                let now = vm.run.now.map_or(0, |a| a.tick);
                let rows = vm.plots.rows(&vm.series, now);
                let row_json: Vec<String> = rows
                    .iter()
                    .map(|r| {
                        format!(
                            "{{\"label\":{},\"unit\":{},\"value\":{},\"at\":{},\"focused\":{}}}",
                            js_str(&r.label),
                            r.unit.as_deref().map_or("null".into(), js_str),
                            r.value.map_or("null".into(), |v| v.to_string()),
                            r.at.map_or("null".into(), |a| a.to_string()),
                            r.focused
                        )
                    })
                    .collect();
                // What each series holds: how many samples, over which ticks, and their sum.
                let held: Vec<String> = vm
                    .series
                    .list()
                    .iter()
                    .map(|s| {
                        let (mut count, mut from, mut to, mut sum) = (0u64, 0u64, 0u64, 0f64);
                        for p in s.samples() {
                            if count == 0 {
                                from = p.tick;
                            }
                            count += 1;
                            to = p.tick;
                            sum += f64::from(p.value);
                        }
                        format!("[{count},{from},{to},{sum}]")
                    })
                    .collect();
                format!(
                    "{{\"held\":[{}],\"series\":{},\"shown\":{},\"cursor\":{},\"follow\":{},\"from\":{},\"span\":{},\"rows\":[{}]}}",
                    held.join(","),
                    vm.series.list().len(),
                    rows.len(),
                    vm.plots.cursor.map_or("null".into(), |c| c.to_string()),
                    vm.plots.viewport.follow,
                    vm.plots.viewport.from,
                    vm.plots.viewport.span,
                    row_json.join(",")
                )
            };
            // What the market shows, for the journeys: the bars (the last may be in progress), the
            // ladder's levels and the trading state, the cursor, the rows of the profit table, the
            // bars drawn.
            let market = vm.market().map_or("null".into(), |m| {
                format!(
                    "{{\"bars\":{},\"in_progress\":{},\"sells\":{},\"buys\":{},\"halted\":{},\"agents\":{},\"flows\":{},\"cursor\":{},\"last_price\":{},\"incomplete\":{},\"filling\":{},\"closed\":{},\"trades\":{},\"shown\":{}}}",
                    m.bars.len(),
                    m.bars.last().is_some_and(|b| b.in_progress),
                    m.ladder.sells.len(),
                    m.ladder.buys.len(),
                    m.ladder.halted,
                    m.profit.agents.len(),
                    m.profit.flows.len(),
                    vm.plots.cursor.map_or("null".into(), |c| c.to_string()),
                    m.last_price.map_or("null".into(), |p| p.to_string()),
                    m.incomplete_from.is_some(),
                    vm.filling(),
                    m.bars.iter().filter(|b| !b.in_progress).count(),
                    m.bars.iter().filter_map(|b| b.trades).sum::<u64>(),
                    // The bars the chart draws in its window.
                    if scene_kind == "market" { d.series } else { 0 },
                )
            });
            let routes = vm
                .timeline
                .entries
                .iter()
                .filter(|e| e.kind == florn_ui_model::timeline::Kind::Report && e.code == "route")
                .count();
            let neighbours = vm
                .timeline
                .entries
                .iter()
                .filter(|e| e.kind == florn_ui_model::timeline::Kind::Report && e.code == "neighbour")
                .count();
            let (frame_median, frame_p95) = s.frame.get_untracked();
            let codes = CODES.with(|c| c.borrow().iter().map(|x| js_str(x)).collect::<Vec<_>>().join(","));
            // The nodes' places on the canvas, for a script that clicks what a person sees.
            let layout = florn_ui_scene::Layout::of(&vm.topology);
            let positions: Vec<String> = vm
                .topology
                .nodes
                .iter()
                .zip(&layout.nodes)
                .map(|(n, p)| {
                    let q = vm.topology.viewport.world_to_screen(*p);
                    format!("\"{}\":[{},{}]", n.id, q.x, q.y)
                })
                .collect();
            let files: Vec<String> = vm
                .files
                .iter()
                .map(|f| format!("{{\"kind\":{},\"name\":{},\"key\":{},\"bytes\":{}}}", js_str(&f.kind), js_str(&f.name), js_str(&f.key), f.bytes))
                .collect();
            let checkpoints: Vec<String> = vm.checkpoints.iter().map(|c| c.instant.tick.to_string()).collect();
            format!(
                "{{\"state\":{},\"now\":{},\"instant\":{},\"handled\":{},\"records\":{},\"chain\":{},\"seed\":{},\"ended\":{},\"replay\":{},\"transport\":{},\"dropped\":{},\"nodes\":{},\"links\":{},\"links_down\":{},\"faulted\":{},\"flights\":{},\"flights_seen\":{},\"selected\":{},\"timeline\":{},\"routes\":{},\"neighbours\":{},\"interventions\":{},\"applied\":{},\"notices\":{},\"draft_problems\":{},\"draft_errors\":{},\"admitted\":{},\"frame_median_ms\":{},\"frame_p95_ms\":{},\"frames\":{},\"offline\":{},\"positions\":{{{}}},\"codes\":[{}],\"undone\":{},\"go_back\":{},\"checkpoints\":[{}],\"parent\":{},\"run_id\":{},\"files\":[{}],\"storage_bytes\":{},\"swapping\":{},\"limited_by\":{},\"residency\":{},\"scene\":{},\"schematic_digest\":{},\"step_seconds\":{},\"plots\":{},\"non_convergence\":{},\"inspected\":{},\"market\":{}}}",
                js_str(vm.run.state.as_str()),
                vm.run.now.map_or("null".into(), |a| a.tick.to_string()),
                vm.topology.instant,
                vm.run.handled,
                vm.run.records,
                vm.run.chain.as_deref().map_or("null".into(), js_str),
                vm.run.seed.map_or("null".into(), |x| x.to_string()),
                vm.run.ended.as_deref().map_or("null".into(), js_str),
                vm.status.replay.as_deref().map_or("null".into(), js_str),
                vm.status.transport.as_deref().map_or("null".into(), js_str),
                vm.status.dropped,
                d.nodes,
                d.links,
                d.links_down,
                d.faulted,
                d.flights,
                vm.topology.flights_seen,
                d.selected.as_deref().map_or("null".into(), js_str),
                vm.timeline.entries.len(),
                routes,
                neighbours,
                vm.interventions.len(),
                vm.interventions.iter().filter(|i| i.applied_at.is_some()).count(),
                vm.notices.len(),
                vm.draft.problems(),
                vm.draft.errors.len(),
                vm.admitted.len(),
                frame_median,
                frame_p95,
                s.frames.get(),
                s.offline.get_untracked(),
                positions.join(","),
                codes,
                vm.undone.len(),
                vm.go_back.as_ref().map_or("null".into(), |g| g.tick.to_string()),
                checkpoints.join(","),
                vm.run.parent.as_ref().map_or("null".into(), |(t, p)| format!("{{\"instant\":{t},\"run\":{}}}", js_str(p))),
                vm.run.run_id.as_deref().map_or("null".into(), js_str),
                files.join(","),
                vm.storage_bytes,
                vm.status.swapping.map_or("null".into(), |(r, a)| format!("[{r},{a}]")),
                vm.status.limited_by.as_deref().map_or("null".into(), js_str),
                js_str(vm.residency.as_str()),
                js_str(scene_kind),
                schematic_digest.map_or("null".into(), |d| format!("\"{d:016x}\"")),
                vm.solver_step_seconds().map_or("null".into(), |x| x.to_string()),
                plots,
                vm.non_convergence.as_ref().map_or("null".into(), |n| format!(
                    "{{\"actor\":{},\"tick\":{},\"iterations\":{}}}",
                    js_str(&n.actor),
                    n.tick,
                    n.iterations
                )),
                vm.inspections.len(),
                market,
            )
        }) {
            out = text;
        }
    });
    out
}

fn js_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Mount the shell; the loader calls this once the worker is ready (rule 32).
#[wasm_bindgen]
pub fn shell_start(bridge: Bridge) {
    console_error_panic_hook::set_once();
    let mut vm = ViewModel::new();
    vm.connect();
    let shared = Shared {
        vm: Rc::new(RefCell::new(vm)),
        bridge: Rc::new(bridge),
        rev: RwSignal::new(0),
        status_rev: RwSignal::new(0),
        frame: RwSignal::new((0.0, 0.0)),
        offline: RwSignal::new(0),
        labs: RwSignal::new(Vec::new()),
        lab: RwSignal::new(None),
        step_unit: RwSignal::new(StepUnit::Event),
        speed: RwSignal::new(1_000),
        dirty: Rc::new(Cell::new(false)),
        last_status: Rc::new(Cell::new(0.0)),
        canvas: Rc::new(RefCell::new(None)),
        plot_canvas: Rc::new(RefCell::new(None)),
        view: Rc::new(RefCell::new(florn_ui_scene::View::default())),
        draws: Rc::new(RefCell::new(Vec::new())),
        frames: Rc::new(Cell::new(0)),
        last_report: Rc::new(Cell::new(0.0)),
    };
    shared.flush();
    shared.set_speed(1_000);
    SHARED.with(|s| *s.borrow_mut() = Some(shared.clone()));
    leptos::mount::mount_to_body(
        || view! { <I18nContextProvider> <panels::App/> </I18nContextProvider> },
    );
}

/// The plots' canvas the frame loop draws on, once it exists.
pub fn attach_plot_canvas(canvas: web_sys::HtmlCanvasElement) {
    with_shared(|s| {
        *s.plot_canvas.borrow_mut() = Some(canvas);
    });
}

/// The canvas the frame loop draws on, once it exists.
pub fn attach_canvas(canvas: web_sys::HtmlCanvasElement) {
    with_shared(|s| {
        *s.canvas.borrow_mut() = Some(canvas);
    });
}

/// The language of the catalogue of codes, from the interface's locale.
pub fn lang_of(locale: Locale) -> Lang {
    match locale {
        Locale::en => Lang::En,
        Locale::ja => Lang::Ja,
    }
}
