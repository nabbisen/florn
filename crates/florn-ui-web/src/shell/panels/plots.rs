//! The plots panel (RFC 014 rules 7 and 8; external design §3.2 and §3.11): the waveforms drawn on a
//! canvas, the series' toggles beside it, and a table that is the canvas's accessible twin. The
//! panel is one Tab stop for the canvas (the keyboard moves the cursor by sample), one for the list
//! of toggles and one for the table's series buttons; colour is never the only cue (each series has
//! its own dash pattern and its label in the legend and in the table).
use florn_ui_model::Point;
use florn_ui_model::workspace::PanelKind;
use leptos::prelude::*;
use wasm_bindgen::JsCast;

use super::{roving, tabindex};
use crate::shell::i18n_gen::i18n::*;
use crate::shell::{Shared, attach_plot_canvas, catalogue, lang_of};

/// A number as short as it can be written: at most four decimals, none of the trailing zeros, with
/// a point whatever the language (RFC 007 rule 19: numbers and unit symbols are not translated).
pub(super) fn number(v: f64) -> String {
    let t = format!("{v:.4}");
    let t = t.trim_end_matches('0').trim_end_matches('.');
    if t.is_empty() || t == "-0" {
        "0".to_string()
    } else {
        t.to_string()
    }
}

/// A tick as time in the unit its size calls for.
fn time_text(tick: u64, seconds_per_tick: f64) -> String {
    seconds_text(tick as f64 * seconds_per_tick)
}

/// Seconds as time in the unit their size calls for (`50 µs`): the unit symbols are the same in
/// every language (RFC 007 rule 19).
pub(super) fn seconds_text(s: f64) -> String {
    let (v, unit) = if s == 0.0 || s >= 1.0 {
        (s, "s")
    } else if s >= 1e-3 {
        (s * 1e3, "ms")
    } else if s >= 1e-6 {
        (s * 1e6, "µs")
    } else {
        (s * 1e9, "ns")
    };
    format!("{} {unit}", number(v))
}

/// One series of the panel, as the toggles list it.
#[derive(Clone)]
struct Entry {
    actor: u32,
    index: u8,
    label: String,
    unit: Option<String>,
    controller: bool,
    shown: bool,
}

#[component]
pub(super) fn Plots(shared: Shared) -> impl IntoView {
    let i18n = use_i18n();
    let rev = shared.rev;
    let sv = StoredValue::new_local(shared.clone());
    let canvas_ref = NodeRef::<leptos::html::Canvas>::new();
    let focused_toggle = RwSignal::new(0usize);
    // On a narrow window the panel is a tab: closed until asked for.
    let narrow = window()
        .match_media("(max-width: 900px)")
        .ok()
        .flatten()
        .is_some_and(|m| m.matches());
    let open = RwSignal::new(!narrow);
    let visible = move || {
        rev.track();
        sv.with_value(|s| {
            s.read(|vm| vm.workspace.shows(PanelKind::Plots))
                .unwrap_or(false)
        })
    };
    let entries = move || -> Vec<Entry> {
        rev.track();
        sv.with_value(|s| {
            s.read(|vm| {
                vm.series
                    .list()
                    .iter()
                    .map(|x| Entry {
                        actor: x.source.actor,
                        index: x.source.index,
                        label: x.label.clone(),
                        unit: x.unit.clone(),
                        controller: x.controller,
                        shown: vm.plots.shown(x),
                    })
                    .collect()
            })
            .unwrap_or_default()
        })
    };
    Effect::new(move |_| {
        if let Some(canvas) = canvas_ref.get() {
            let canvas: web_sys::HtmlCanvasElement = canvas;
            attach_plot_canvas(canvas);
        }
    });
    let description = move || {
        rev.track();
        sv.with_value(|s| {
            s.read(|vm| {
                let shown: Vec<_> = vm
                    .series
                    .list()
                    .iter()
                    .filter(|x| vm.plots.shown(x))
                    .collect();
                let mut units: Vec<&Option<String>> = Vec::new();
                for x in &shown {
                    if !units.contains(&&x.unit) {
                        units.push(&x.unit);
                    }
                }
                catalogue::label(
                    lang_of(i18n.get_locale()),
                    "plots.canvas",
                    &[
                        ("series", shown.len().to_string()),
                        ("lanes", units.len().to_string()),
                    ],
                )
            })
            .unwrap_or_default()
        })
    };
    // What a screen reader hears when the cursor moves: the focused series' value there.
    let live = move || {
        rev.track();
        sv.with_value(|s| {
            s.read(|vm| {
                let now = vm.run.now.map_or(0, |a| a.tick);
                let spt = vm.plots.seconds_per_tick;
                let at = vm.plots.cursor.unwrap_or(now);
                vm.plots
                    .rows(&vm.series, now)
                    .into_iter()
                    .find(|r| r.focused)
                    .map(|r| match r.value {
                        Some(v) => catalogue::label(
                            lang_of(i18n.get_locale()),
                            "plots.cursor",
                            &[
                                ("series", r.label),
                                ("value", number(f64::from(v))),
                                ("unit", r.unit.unwrap_or_default()),
                                ("time", time_text(at, spt)),
                            ],
                        ),
                        None => catalogue::label(
                            lang_of(i18n.get_locale()),
                            "plots.cursor_none",
                            &[("series", r.label), ("time", time_text(at, spt))],
                        ),
                    })
                    .unwrap_or_default()
            })
            .unwrap_or_default()
        })
    };
    let rows = move || {
        rev.track();
        sv.with_value(|s| {
            s.read(|vm| {
                let now = vm.run.now.map_or(0, |a| a.tick);
                let spt = vm.plots.seconds_per_tick;
                vm.plots
                    .rows(&vm.series, now)
                    .into_iter()
                    .map(|r| {
                        (
                            r.actor,
                            r.index,
                            r.label,
                            r.value.map(|v| number(f64::from(v))).unwrap_or_default(),
                            r.unit.unwrap_or_default(),
                            r.at.map(|t| time_text(t, spt)).unwrap_or_default(),
                            r.focused,
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
        })
    };
    let window_text = move || {
        rev.track();
        sv.with_value(|s| {
            s.read(|vm| {
                let v = &vm.plots.viewport;
                let spt = vm.plots.seconds_per_tick;
                catalogue::label(
                    lang_of(i18n.get_locale()),
                    "plots.window",
                    &[
                        ("from", time_text(v.from, spt)),
                        ("to", time_text(v.to(), spt)),
                    ],
                )
            })
            .unwrap_or_default()
        })
    };
    let fit = move |_| {
        sv.with_value(|s| {
            s.update(|vm| {
                let first = vm
                    .series
                    .list()
                    .iter()
                    .filter(|x| vm.plots.shown(x))
                    .filter_map(|x| x.oldest())
                    .min()
                    .unwrap_or(0);
                let now = vm.run.now.map_or(0, |a| a.tick);
                vm.plots.viewport.fit(first, now);
            })
        });
    };
    let follow = move |_| {
        sv.with_value(|s| {
            s.update(|vm| {
                vm.plots.follow_instant();
                vm.plots.viewport.follow = true;
                let now = vm.run.now.map_or(0, |a| a.tick);
                vm.plots.viewport.follow_run(now);
            })
        });
    };
    // The keyboard: the cursor moves by sample along the focused series.
    let on_key = move |ev: web_sys::KeyboardEvent| {
        let key = ev.key();
        let handled = sv.with_value(|s| {
            let known = matches!(
                key.as_str(),
                "ArrowLeft"
                    | "ArrowRight"
                    | "ArrowUp"
                    | "ArrowDown"
                    | "Home"
                    | "End"
                    | "PageUp"
                    | "PageDown"
                    | "Escape"
                    | "f"
                    | "F"
                    | "+"
                    | "="
                    | "-"
            );
            if known {
                s.update(|vm| {
                    let now = vm.run.now.map_or(0, |a| a.tick);
                    let vm = &mut *vm;
                    match key.as_str() {
                        "ArrowLeft" => vm.plots.step_cursor(&vm.series, now, -1),
                        "ArrowRight" => vm.plots.step_cursor(&vm.series, now, 1),
                        "Home" => vm.plots.cursor_to_end(&vm.series, false),
                        "End" => vm.plots.cursor_to_end(&vm.series, true),
                        "PageUp" => vm.plots.page_cursor(&vm.series, now, false),
                        "PageDown" => vm.plots.page_cursor(&vm.series, now, true),
                        "Escape" => {
                            vm.plots.follow_instant();
                            vm.plots.viewport.follow = true;
                        }
                        "f" | "F" => {
                            let first = vm
                                .series
                                .list()
                                .iter()
                                .filter(|x| vm.plots.shown(x))
                                .filter_map(|x| x.oldest())
                                .min()
                                .unwrap_or(0);
                            vm.plots.viewport.fit(first, now);
                        }
                        "+" | "=" | "-" => {
                            let v = &mut vm.plots.viewport;
                            let [x, _, w, _] = v.area();
                            let centre = x + w / 2.0;
                            v.zoom_at(centre, if key == "-" { 1.0 / 1.25 } else { 1.25 });
                        }
                        // Up and down choose the series the arrows move along.
                        _ => {
                            let shown: Vec<(u32, u8)> = vm
                                .series
                                .list()
                                .iter()
                                .filter(|x| vm.plots.shown(x))
                                .map(|x| (x.source.actor, x.source.index))
                                .collect();
                            if shown.is_empty() {
                                return;
                            }
                            let current = vm
                                .plots
                                .focused(&vm.series)
                                .map(|x| (x.source.actor, x.source.index));
                            let at =
                                shown.iter().position(|k| Some(*k) == current).unwrap_or(0) as i64;
                            let step = if key == "ArrowDown" { 1 } else { -1 };
                            let next = (at + step).rem_euclid(shown.len() as i64) as usize;
                            vm.plots.focus_on(shown[next].0, shown[next].1);
                        }
                    }
                });
            }
            known
        });
        if handled {
            ev.prevent_default();
        }
    };
    // A click puts the cursor on the tick under it; a drag pans; the wheel zooms.
    let drag: std::rc::Rc<std::cell::Cell<Option<(f32, bool)>>> =
        std::rc::Rc::new(std::cell::Cell::new(None));
    let d1 = drag.clone();
    let on_down = move |ev: web_sys::PointerEvent| {
        d1.set(Some((ev.offset_x() as f32, false)));
        if let Some(t) = ev
            .target()
            .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
        {
            let _ = t.set_pointer_capture(ev.pointer_id());
        }
    };
    let d2 = drag.clone();
    let on_move = move |ev: web_sys::PointerEvent| {
        if let Some((x, moved)) = d2.get() {
            let nx = ev.offset_x() as f32;
            let moved = moved || (nx - x).abs() > 3.0;
            if moved {
                sv.with_value(|s| {
                    if let Ok(mut vm) = s.vm.try_borrow_mut() {
                        vm.plots.viewport.pan_by(nx - x);
                    }
                });
            }
            d2.set(Some((nx, moved)));
        }
    };
    let d3 = drag.clone();
    let on_up = move |ev: web_sys::PointerEvent| {
        if let Some((_, moved)) = d3.take()
            && !moved
        {
            let x = ev.offset_x() as f32;
            sv.with_value(|s| {
                s.update(|vm| {
                    let tick = vm.plots.viewport.tick_at(x);
                    // The cursor sits on a sample of the focused series: the one at or before.
                    let at = vm
                        .plots
                        .focused(&vm.series)
                        .and_then(|x| x.held_at(tick))
                        .map_or(tick, |p| p.tick);
                    vm.plots.put_cursor(at);
                });
            });
        }
    };
    let on_wheel = move |ev: web_sys::WheelEvent| {
        ev.prevent_default();
        let factor = if ev.delta_y() < 0.0 { 1.15 } else { 1.0 / 1.15 };
        let p = Point {
            x: ev.offset_x() as f32,
            y: ev.offset_y() as f32,
        };
        sv.with_value(|s| {
            if let Ok(mut vm) = s.vm.try_borrow_mut() {
                vm.plots.viewport.zoom_at(p.x, factor);
            }
        });
    };
    view! {
        <section id="plots" class="plots-panel" class:plots-collapsed=move || !open.get() hidden=move || !visible() aria-labelledby="plots-title">
                <div class="plots-head">
                    <h2 id="plots-title">{t!(i18n, plots.title)}</h2>
                    <button type="button" id="plots-toggle" class="plots-tab" aria-expanded=move || open.get().to_string() aria-controls="plots-body"
                        on:click=move |_| open.update(|o| *o = !*o)>
                        {move || if open.get() { t_string!(i18n, plots.hide).to_string() } else { t_string!(i18n, plots.show).to_string() }}
                    </button>
                    <button type="button" id="plots-fit" on:click=fit>{t!(i18n, plots.fit)}</button>
                    <button type="button" id="plots-follow" on:click=follow>{t!(i18n, plots.follow)}</button>
                    <span id="plots-window" class="help">{window_text}</span>
                </div>
                <div id="plots-body" class="plots-body">
                    <ul id="plots-series" class="plots-series" role="group" aria-label=move || t_string!(i18n, plots.series)>
                        {move || {
                            let list = entries();
                            if list.is_empty() {
                                return view! { <li class="help">{t!(i18n, plots.none)}</li> }.into_any();
                            }
                            list.into_iter().enumerate().map(|(i, e)| {
                                let (actor, index) = (e.actor, e.index);
                                view! {
                                    <li class="plots-toggle" on:keydown=roving>
                                        <label>
                                            <input type="checkbox" prop:checked=e.shown tabindex=tabindex(focused_toggle, i)
                                                on:focus=move |_| focused_toggle.set(i)
                                                on:change=move |_| sv.with_value(|s| s.update(|vm| {
                                                    vm.plots.toggle(actor, index);
                                                    vm.plots.focus_on(actor, index);
                                                }))/>
                                            " "{e.label}
                                            {e.unit.map(|u| view! { " ("{u}")" })}
                                            " · "{if e.controller { t_string!(i18n, plots.controller).to_string() } else { t_string!(i18n, plots.sensor).to_string() }}
                                        </label>
                                    </li>
                                }
                            }).collect_view().into_any()
                        }}
                    </ul>
                    <canvas id="plots-canvas" node_ref=canvas_ref tabindex="0" role="img" aria-label=description aria-describedby="plots-table"
                        on:pointerdown=on_down on:pointermove=on_move on:pointerup=on_up on:wheel=on_wheel on:keydown=on_key></canvas>
                    <p id="plots-live" class="visually-hidden" role="status" aria-live="polite">{live}</p>
                    <table id="plots-table" class="plots-table">
                        <caption>{t!(i18n, plots.table_caption)}</caption>
                        <thead><tr>
                            <th scope="col">{t!(i18n, plots.col_series)}</th>
                            <th scope="col">{t!(i18n, plots.col_value)}</th>
                            <th scope="col">{t!(i18n, plots.col_unit)}</th>
                            <th scope="col">{t!(i18n, plots.col_at)}</th>
                        </tr></thead>
                        <tbody>{move || rows().into_iter().map(|(actor, index, label, value, unit, at, focused)| view! {
                            <tr class:focused=focused on:keydown=roving>
                                <th scope="row">
                                    <button type="button" class="plots-series-button" aria-current=focused.to_string()
                                        tabindex=if focused { "0" } else { "-1" }
                                        on:click=move |_| sv.with_value(|s| s.update(|vm| vm.plots.focus_on(actor, index)))>{label}</button>
                                </th>
                                <td class="value">{value}</td>
                                <td>{unit}</td>
                                <td>{at}</td>
                            </tr>
                        }).collect_view()}</tbody>
                    </table>
                </div>
        </section>
    }
}
