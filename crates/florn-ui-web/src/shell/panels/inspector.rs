//! The inspector and the fields of a form (§3.6).
use super::{roving, tabindex};
use crate::shell::i18n_gen::i18n::*;
use crate::shell::{Lang, Shared, catalogue, lang_of};
use florn_ui_model::amount::amount_in_run;
use florn_ui_model::fields::{Field, Problem};
use florn_ui_model::florn_control::message::RunState;
use florn_ui_model::florn_control::message::{Amount, InspectCell, InspectValue};
use florn_ui_model::florn_control::{ExportKind, Value};
use florn_ui_model::market::{
    self,
    text::{self, Phrase},
};
use florn_ui_model::time::{number, seconds_text};
use florn_ui_model::{Inspector, Selection, ViewModel};
use leptos::prelude::*;
use std::cell::Cell;
use std::rc::Rc;
use wasm_bindgen::JsCast;

/// What an inspected field shows: a line of text, or a table with its column headings.
enum Shown {
    Text(String),
    Table {
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
    },
}

fn shown(name: String, value: Shown) -> AnyView {
    match value {
        Shown::Text(t) => t.into_any(),
        Shown::Table { columns, rows } => view! {
            <table class="inspection-table" aria-label=name>
                <thead><tr>{columns.into_iter().map(|c| view! { <th scope="col">{c}</th> }).collect_view()}</tr></thead>
                <tbody>{rows.into_iter().map(|row| view! { <tr>{row.into_iter().map(|c| view! { <td>{c}</td> }).collect_view()}</tr> }).collect_view()}</tbody>
            </table>
        }
        .into_any(),
    }
}

/// A phrase of the model as the catalogue says it, its times written as instants.
fn phrase(lang: Lang, p: &Phrase, seconds_per_tick: f64) -> String {
    catalogue::label(lang, p.key, &p.said(seconds_per_tick))
}

/// A field's problem as the catalogue says it.
pub(super) fn problem_text(p: Problem) -> String {
    let i18n = use_i18n();
    match p {
        Problem::Empty => t_string!(i18n, field.empty).to_string(),
        Problem::NotANumber => t_string!(i18n, field.not_a_number).to_string(),
        Problem::NeedsUnit => t_string!(i18n, field.needs_unit).to_string(),
        Problem::NotABoolean => t_string!(i18n, field.not_a_boolean).to_string(),
    }
}

/// One field of a form: the input is created when the selection changes and typed into
/// without the model writing back; errors and problems render beside it.
#[component]
pub(super) fn FieldInput(
    shared: Shared,
    prefix: String,
    index: usize,
    field: Field,
    #[prop(into)] on_type: UnsyncCallback<(usize, String)>,
    #[prop(into)] on_commit: UnsyncCallback<usize>,
) -> impl IntoView {
    let i18n = use_i18n();
    let rev = shared.rev;
    let sv = StoredValue::new_local(shared.clone());
    let name = field.name.clone();
    // A market's venue, flow and sessions have fields the catalogue names, as it names the other
    // domains' inspected fields; a module's parameters are as the module declares them.
    let builtin = sv.with_value(|s| {
        s.read(|vm| match &vm.inspector {
            Inspector::Actor(a) => a.summary.builtin.is_some(),
            Inspector::Connection(_) => true,
            _ => false,
        } && vm.market_world().is_some())
        .unwrap_or(false)
    });
    let said = {
        let name = name.clone();
        move || {
            builtin
                .then(|| {
                    catalogue::known(
                        lang_of(i18n.get_locale()),
                        &format!("inspect.market.{name}"),
                    )
                })
                .flatten()
                .unwrap_or_else(|| name.clone())
        }
    };
    let name2 = name.clone();
    let prefix2 = prefix.clone();
    let id = format!("{prefix}-{name}");
    let composing = Rc::new(Cell::new(false));
    let (c1, c2, c3) = (composing.clone(), composing.clone(), composing.clone());
    let unit = field
        .unit
        .clone()
        .map(|u| format!(" ({u})"))
        .unwrap_or_default();
    let messages = move || {
        rev.track();
        sv.with_value(|s| {
            s.read(|vm| {
                let f = current_field(vm, &prefix2, &name2);
                let mut out = Vec::new();
                if let Some(f) = f {
                    if let Some(p) = f.problem {
                        out.push(problem_text(p));
                    }
                    for e in &f.errors {
                        out.push(catalogue::render(lang_of(i18n.get_locale()), e));
                    }
                }
                out
            })
            .unwrap_or_default()
        })
    };
    view! {
        <div class="field">
            <label for=id.clone()>{said}{unit}</label>
            <input type="text" id=id value=field.text.clone()
                on:compositionstart=move |_| c1.set(true)
                on:compositionend=move |ev: web_sys::CompositionEvent| { c2.set(false); if let Some(t) = ev.target().and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok()) { on_type.run((index, t.value())); } }
                on:input=move |ev| { if !c3.get() { on_type.run((index, event_target_value(&ev))); } }
                on:change=move |_| on_commit.run(index)/>
            <ul class="messages" aria-live="polite">{move || messages().into_iter().map(|m| view! { <li class="error">{m}</li> }).collect_view()}</ul>
        </div>
    }
}

pub(super) fn current_field<'a>(vm: &'a ViewModel, prefix: &str, name: &str) -> Option<&'a Field> {
    match prefix {
        "actor" => match &vm.inspector {
            Inspector::Actor(a) => a.config.iter().find(|f| f.name == name),
            _ => None,
        },
        "connection" => match &vm.inspector {
            Inspector::Connection(c) => c.attrs.iter().find(|f| f.name == name),
            _ => None,
        },
        p if p.starts_with("draft-actor-") => {
            let id: u32 = p["draft-actor-".len()..].parse().ok()?;
            vm.draft
                .actors
                .iter()
                .find(|a| a.id == id)?
                .config
                .iter()
                .find(|f| f.name == name)
        }
        p if p.starts_with("draft-connection-") => {
            let id: u32 = p["draft-connection-".len()..].parse().ok()?;
            vm.draft
                .connections
                .iter()
                .find(|c| c.id == id)?
                .attrs
                .iter()
                .find(|f| f.name == name)
        }
        "draft" => match name {
            "name" => Some(&vm.draft.name),
            "end" => Some(&vm.draft.end),
            "tick" => Some(&vm.draft.tick),
            "root" => Some(&vm.draft.seed),
            _ => None,
        },
        _ => None,
    }
}

#[component]
pub(super) fn InspectorPanel(shared: Shared) -> impl IntoView {
    let i18n = use_i18n();
    let rev = shared.rev;
    let sv = StoredValue::new_local(shared.clone());
    // The selection's revision: the fields are created from the model then and not again.
    let selection = Memo::new(move |_| {
        rev.track();
        sv.with_value(|s| s.read(|vm| vm.selection).unwrap_or_default())
    });
    let lang = move || lang_of(i18n.get_locale());
    let facts = move || {
        rev.track();
        sv.with_value(|s| {
            s.read(|vm| match &vm.inspector {
                Inspector::Actor(a) => {
                    let hash = a
                        .module
                        .as_ref()
                        .map(|m| m.source_sha256.clone())
                        .unwrap_or_default();
                    // Before a run nothing runs: the status says so.
                    let status = if vm.run.state == RunState::Ready {
                        t_string!(i18n, inspector.not_started).to_string()
                    } else if !a.alive {
                        t_string!(i18n, actors.faulted).to_string()
                    } else if a.down {
                        t_string!(i18n, actors.down).to_string()
                    } else {
                        t_string!(i18n, inspector.running).to_string()
                    };
                    let faults: Vec<String> = a
                        .faults
                        .iter()
                        .map(|f| {
                            catalogue::label(
                                lang(),
                                "inspector.fault",
                                &[
                                    ("code", f.code.clone()),
                                    ("at", catalogue::group(f.at.tick)),
                                    ("metered", catalogue::group(f.metered)),
                                ],
                            )
                        })
                        .collect();
                    let reports: Vec<(String, String)> = a
                        .reports
                        .iter()
                        .map(|r| (r.name.clone(), florn_ui_model::timeline::pairs(&r.fields)))
                        .collect();
                    let ports: Vec<String> = a
                        .summary
                        .ports
                        .iter()
                        .map(|p| format!("{} ({})", p.name, p.ty))
                        .collect();
                    vec![
                        ("name", a.summary.name.clone()),
                        ("identity", a.summary.id.to_string()),
                        (
                            "module",
                            format!("{} {}", a.summary.module.clone().unwrap_or_default(), hash),
                        ),
                        ("class", a.summary.class.clone()),
                        ("status", status),
                        ("ports", ports.join(", ")),
                        ("faults", faults.join("\n")),
                        (
                            "reports",
                            reports
                                .into_iter()
                                .map(|(n, f)| format!("{n}: {f}"))
                                .collect::<Vec<_>>()
                                .join("\n"),
                        ),
                    ]
                }
                Inspector::Connection(c) => {
                    let ports: Vec<String> = c
                        .summary
                        .ports
                        .iter()
                        .map(|(a, p)| {
                            let an = vm
                                .topology
                                .node(*a)
                                .map(|n| n.name.clone())
                                .unwrap_or_else(|| a.to_string());
                            format!("{an}.{p}")
                        })
                        .collect();
                    vec![
                        ("name", c.summary.name.clone()),
                        ("identity", c.summary.id.to_string()),
                        ("type", c.summary.ty.clone().unwrap_or_default()),
                        ("ports", ports.join(", ")),
                        (
                            "status",
                            catalogue::enum_text(
                                lang(),
                                "link-state",
                                if c.up { "up" } else { "down" },
                            ),
                        ),
                        ("in_flight", c.in_flight.to_string()),
                    ]
                }
                Inspector::Message(m) => {
                    let origin = vm
                        .topology
                        .node(m.origin)
                        .map(|n| n.name.clone())
                        .unwrap_or_else(|| m.origin.to_string());
                    let bytes = m
                        .payload
                        .as_ref()
                        .map(|b| {
                            b.iter()
                                .take(256)
                                .map(|x| format!("{x:02x}"))
                                .collect::<Vec<_>>()
                                .join(" ")
                        })
                        .unwrap_or_else(|| t_string!(i18n, inspector.no_payload).to_string());
                    let decoded = m
                        .decoded
                        .as_ref()
                        .map(|d| {
                            // A market message's quantities are said in lots.
                            if m.protocol.as_deref() == Some(market::decode::PROTOCOL) {
                                let say = |p: &Phrase| phrase(lang(), p, vm.plots.seconds_per_tick);
                                florn_ui_model::timeline::pairs(&market::decode::said(d, say))
                            } else {
                                florn_ui_model::timeline::pairs(d)
                            }
                        })
                        .unwrap_or_default();
                    let mut facts = vec![("origin", origin)];
                    match &m.send {
                        Some(send) => facts.extend([
                            ("sequence", send.seq.to_string()),
                            ("at", catalogue::group(m.at.tick)),
                            ("port", send.port.to_string()),
                            ("length", send.len.to_string()),
                            ("digest", send.digest.clone()),
                            ("protocol", m.protocol.clone().unwrap_or_default()),
                            ("bytes", bytes),
                            ("decoded", decoded),
                        ]),
                        // Nothing else is known of it, and nothing else is shown in its place.
                        None => facts.push((
                            "message",
                            t_string!(i18n, inspector.before_history).to_string(),
                        )),
                    }
                    facts
                }
                Inspector::World(w) => vec![
                    (
                        "parent",
                        vm.run
                            .parent
                            .as_ref()
                            .map(|(t, p)| {
                                catalogue::label(
                                    lang(),
                                    "inspector.parent",
                                    &[("parent", p.clone()), ("instant", catalogue::group(*t))],
                                )
                            })
                            .unwrap_or_default(),
                    ),
                    ("domains", w.domains.join(", ")),
                    (
                        "classes",
                        w.classes
                            .iter()
                            .map(|(c, n)| format!("{c} {n}"))
                            .collect::<Vec<_>>()
                            .join(", "),
                    ),
                    (
                        "events",
                        w.events
                            .iter()
                            .rev()
                            .take(50)
                            .map(|(at, t, e, d)| {
                                format!("{} {t} {e} {d}", catalogue::group(at.tick))
                            })
                            .collect::<Vec<_>>()
                            .join("\n"),
                    ),
                ],
                Inspector::None => Vec::new(),
            })
            .unwrap_or_default()
        })
    };
    // The catalogue's name of an inspected field or of a table's column; one it has not is the
    // scenario's or the domain's, as written.
    let field_name = move |name: &str| -> String {
        match name {
            "status" => t_string!(i18n, inspect.status).to_string(),
            "method" => t_string!(i18n, inspect.method).to_string(),
            "control" => t_string!(i18n, inspect.control).to_string(),
            "solved" => t_string!(i18n, inspect.solved).to_string(),
            "proposal" => t_string!(i18n, inspect.proposal).to_string(),
            "steps" => t_string!(i18n, inspect.steps).to_string(),
            "iterations" => t_string!(i18n, inspect.iterations).to_string(),
            "rejected" => t_string!(i18n, inspect.rejected).to_string(),
            "rejections" => t_string!(i18n, inspect.rejections).to_string(),
            "at-minimum" => t_string!(i18n, inspect.at_minimum).to_string(),
            "pending-breakpoints" => t_string!(i18n, inspect.pending_breakpoints).to_string(),
            "next-advance" => t_string!(i18n, inspect.next_advance).to_string(),
            "operating-point" => t_string!(i18n, inspect.operating_point).to_string(),
            "unknowns" => t_string!(i18n, inspect.unknowns).to_string(),
            "kind" => t_string!(i18n, inspect.kind).to_string(),
            "voltage" => t_string!(i18n, inspect.voltage).to_string(),
            "held" => t_string!(i18n, inspect.held).to_string(),
            "frozen" => t_string!(i18n, inspect.frozen).to_string(),
            "unit" => t_string!(i18n, inspect.unit).to_string(),
            "producer" => t_string!(i18n, inspect.producer).to_string(),
            "current" => t_string!(i18n, inspect.current).to_string(),
            "speed" => t_string!(i18n, inspect.speed).to_string(),
            // The market's fields and columns (RFC 017 rule 11); a pin's or a port's name is the
            // scenario's, as written.
            other => sv
                .with_value(|s| s.read(|vm| vm.market_world().is_some()).unwrap_or(false))
                .then(|| {
                    catalogue::known(
                        lang_of(i18n.get_locale()),
                        &format!("inspect.market.{other}"),
                    )
                })
                .flatten()
                .unwrap_or_else(|| other.to_string()),
        }
    };
    // What the domain says of the selected element or of its world (RFC 014 rule 9): the fields as
    // the Host answered, a real with its unit, an exact amount written by decimal arithmetic and a
    // table with its columns (RFC 015 finding C-2 (d), (e)).
    // A word of the market's inspections in the language (`venue`, `halted`, `buy`): one the
    // catalogue has not is as it is written.
    let word = move |market: bool, w: &str| -> String {
        if !market {
            return w.to_string();
        }
        catalogue::known(lang_of(i18n.get_locale()), &format!("inspect.word.{w}"))
            .unwrap_or_else(|| w.to_string())
    };
    let inspection = move || -> Vec<(String, Shown)> {
        rev.track();
        sv.with_value(|s| {
            s.read(|vm| {
                let id = match vm.selection {
                    Selection::Actor(id) | Selection::Connection(id) => Some(id),
                    Selection::World => vm.circuit_world().or(vm.market_world()),
                    _ => None,
                };
                let Some(i) = id.and_then(|id| vm.inspections.get(&id)) else {
                    return Vec::new();
                };
                let market = vm.market_world().is_some();
                let spt = vm.plots.seconds_per_tick;
                // A position, a profit and loss and a quantity of the market are said in words
                // (RFC 017 rule 4); every other field is its value.
                let amount = |name: &str, a: &Amount| match market
                    .then(|| text::inspected(name, a))
                    .flatten()
                {
                    Some(p) => phrase(lang(), &p, spt),
                    None => amount_in_run(a, spt),
                };
                let said = |name: &str, t: &str| match market
                    .then(|| text::inspected_word(name, t))
                    .flatten()
                {
                    Some(p) => phrase(lang(), &p, spt),
                    None => word(market, t),
                };
                let real = |value: f64, unit: &str| {
                    if unit.is_empty() {
                        number(value)
                    } else if unit == "ticks" {
                        // A time in ticks is also said in seconds (RFC 014 rule 9).
                        format!(
                            "{} {unit} ({})",
                            number(value),
                            seconds_text(value * vm.plots.seconds_per_tick)
                        )
                    } else {
                        format!("{} {unit}", number(value))
                    }
                };
                i.fields
                    .iter()
                    .map(|f| {
                        let value = match &f.value {
                            InspectValue::Text(t) => Shown::Text(said(&f.name, t)),
                            InspectValue::Real { value, unit } => Shown::Text(real(*value, unit)),
                            InspectValue::Amount(a) => Shown::Text(amount(&f.name, a)),
                            InspectValue::Table(t) => Shown::Table {
                                columns: t.columns.iter().map(|c| field_name(c)).collect(),
                                rows: t
                                    .rows
                                    .iter()
                                    .map(|row| {
                                        row.iter()
                                            .zip(&t.columns)
                                            .map(|(cell, column)| match cell {
                                                InspectCell::Text(t) => said(column, t),
                                                InspectCell::Real { value, unit } => {
                                                    real(*value, unit)
                                                }
                                                InspectCell::Amount(a) => amount(column, a),
                                            })
                                            .collect()
                                    })
                                    .collect(),
                            },
                        };
                        (field_name(&f.name), value)
                    })
                    .collect()
            })
            .unwrap_or_default()
        })
    };
    // The state of a plant that stopped converging, with its cause and what to change (RFC 013
    // rule 17): shown with the world's inspection.
    let non_convergence = move || {
        rev.track();
        sv.with_value(|s| {
            s.read(|vm| {
                if vm.selection != Selection::World {
                    return None;
                }
                vm.non_convergence.clone().map(|n| (n, vm.device_models()))
            })
            .flatten()
        })
    };
    let label = move |key: &str| -> String {
        match key {
            "name" => t_string!(i18n, inspector.name).to_string(),
            "identity" => t_string!(i18n, inspector.identity).to_string(),
            "module" => t_string!(i18n, inspector.module).to_string(),
            "class" => t_string!(i18n, inspector.class).to_string(),
            "status" => t_string!(i18n, inspector.status).to_string(),
            "ports" => t_string!(i18n, inspector.ports).to_string(),
            "faults" => t_string!(i18n, inspector.faults).to_string(),
            "reports" => t_string!(i18n, inspector.reports).to_string(),
            "type" => t_string!(i18n, inspector.kind).to_string(),
            "in_flight" => t_string!(i18n, inspector.in_flight).to_string(),
            "origin" => t_string!(i18n, inspector.origin).to_string(),
            "sequence" => t_string!(i18n, inspector.sequence).to_string(),
            "at" => t_string!(i18n, inspector.at).to_string(),
            "port" => t_string!(i18n, inspector.port).to_string(),
            "length" => t_string!(i18n, inspector.length).to_string(),
            "digest" => t_string!(i18n, inspector.digest).to_string(),
            "protocol" => t_string!(i18n, inspector.protocol).to_string(),
            "bytes" => t_string!(i18n, inspector.bytes).to_string(),
            "decoded" => t_string!(i18n, inspector.decoded).to_string(),
            "parent" => t_string!(i18n, inspector.parent).to_string(),
            "domains" => t_string!(i18n, inspector.domains).to_string(),
            "classes" => t_string!(i18n, inspector.classes).to_string(),
            "events" => t_string!(i18n, inspector.events).to_string(),
            "message" => t_string!(i18n, inspector.message).to_string(),
            _ => key.to_string(),
        }
    };
    // The messages a message's row has to show: its activation's own, after the one it is the
    // arrival of. A memo, so that picking one keeps the buttons and the focus on them.
    let message_sends = Memo::new(move |_| {
        rev.track();
        sv.with_value(|s| {
            s.read(|vm| match &vm.inspector {
                Inspector::Message(m)
                    if m.sends.len() > 1 || (m.arrival && !m.sends.is_empty()) =>
                {
                    Some((m.entry, m.arrival, m.sends.clone()))
                }
                _ => None,
            })
            .flatten()
        })
    });
    let is_shown = move |pick: Option<usize>| {
        rev.track();
        sv.with_value(|s| {
            s.read(|vm| matches!(&vm.inspector, Inspector::Message(m) if m.which == pick))
                .unwrap_or(false)
        })
    };
    let send_picker = move || {
        message_sends.get().map(|(entry, arrival, sends)| {
            let focus = RwSignal::new(0usize);
            let picks = arrival
                .then_some(None)
                .into_iter()
                .chain(sends.into_iter().enumerate().map(Some));
            view! {
                <h3 id="message-sends-title">{t!(i18n, inspector.sends)}</h3>
                <ul class="buttons" id="message-sends" aria-labelledby="message-sends-title" on:keydown=roving>
                    {picks.enumerate().map(|(n, sent)| {
                        let pick = sent.as_ref().map(|(i, _)| *i);
                        let text = move || match &sent {
                            None => t_string!(i18n, inspector.row_message).to_string(),
                            Some((_, s)) => catalogue::label(lang(), "inspector.send", &[("seq", s.seq.to_string()), ("port", s.port.to_string()), ("length", s.len.to_string())]),
                        };
                        view! {
                            <li><button type="button" class="message-send" tabindex=tabindex(focus, n) on:focus=move |_| focus.set(n) aria-pressed=move || is_shown(pick).to_string() on:click=move |_| sv.with_value(|s| s.select(Selection::Message { entry, send: pick }))>{text}</button></li>
                        }
                    }).collect_view()}
                </ul>
            }
        })
    };
    let checkpoint_focus = RwSignal::new(0usize);
    let checkpoints = move || -> Vec<(u32, u64, u64, u64)> {
        rev.track();
        sv.with_value(|s| {
            s.read(|vm| {
                vm.checkpoints
                    .iter()
                    .map(|c| (c.index, c.instant.tick, c.records, c.bytes))
                    .collect()
            })
            .unwrap_or_default()
        })
    };
    let statement = move || {
        rev.track();
        selection.track();
        sv.with_value(|s| s.read(|vm| vm.states_the_model()).unwrap_or(false))
    };
    let title = move || match selection.get() {
        Selection::None => t_string!(i18n, inspector.none).to_string(),
        Selection::Actor(_) => t_string!(i18n, inspector.actor).to_string(),
        Selection::Connection(_) => t_string!(i18n, inspector.connection).to_string(),
        Selection::Message { .. } => t_string!(i18n, inspector.message).to_string(),
        Selection::World => t_string!(i18n, inspector.world).to_string(),
    };
    let on_type = UnsyncCallback::new(move |(i, text): (usize, String)| {
        sv.with_value(|s| {
            if let Ok(mut vm) = s.vm.try_borrow_mut() {
                match &mut vm.inspector {
                    Inspector::Actor(a) => {
                        if let Some(f) = a.config.get_mut(i) {
                            f.type_text(&text);
                        }
                    }
                    Inspector::Connection(c) => {
                        if let Some(f) = c.attrs.get_mut(i) {
                            f.type_text(&text);
                        }
                    }
                    _ => {}
                }
            }
            s.dirty.set(true);
        })
    });
    let on_commit = UnsyncCallback::new(move |i: usize| {
        sv.with_value(|s| {
            s.update(|vm| {
                vm.commit_field(i);
            })
        })
    });
    let fields = move || {
        let sel = selection.get();
        let prefix = match sel {
            Selection::Actor(_) => "actor",
            Selection::Connection(_) => "connection",
            _ => return Vec::new(),
        };
        sv.with_value(|s| {
            s.read(|vm| match &vm.inspector {
                Inspector::Actor(a) => a.config.clone(),
                Inspector::Connection(c) => c.attrs.clone(),
                _ => Vec::new(),
            })
            .unwrap_or_default()
        })
        .into_iter()
        .enumerate()
        .map(|(i, f)| (prefix.to_string(), i, f))
        .collect::<Vec<_>>()
    };
    let source_ref = NodeRef::<leptos::html::Input>::new();
    // Not tracked: the field is a fact of the scenario, and the form is made again only when the
    // selection changes (what a person typed is kept, RFC 005 rule 39).
    let settable = move |id: u32| -> Option<&'static str> {
        sv.with_value(|s| s.read(|vm| vm.settable_field(id)).flatten())
    };
    let actions = move || {
        let sel = selection.get();
        match sel {
            Selection::Actor(id) => {
                let down = sv.with_value(|s| s.read(|vm| vm.offers_down(sel)).unwrap_or(false));
                view! {
                {move || settable(id).map(|field| view! {
                    <form class="source" id="source-form" on:submit=|ev| ev.prevent_default()>
                        <label>{catalogue::label(lang(), "inspector.source", &[("field", field.to_string())])}
                            <input type="text" id="source-value" node_ref=source_ref autocomplete="off"/>
                        </label>
                        <button type="button" id="source-set" on:click=move |_| {
                            let text = source_ref.get().map(|i| i.value()).unwrap_or_default();
                            sv.with_value(|s| s.update(|vm| { vm.set_source(id, &text); }));
                            if let Some(i) = source_ref.get() { i.set_value(""); }
                        }>{t!(i18n, inspector.source_set)}</button>
                        <p class="help">{t!(i18n, inspector.source_help)}</p>
                    </form>
                })}
                <div class="buttons">
                    <button type="button" id="open-in-timeline" on:click=move |_| sv.with_value(|s| s.update(|vm| vm.timeline.filter.actor = Some(id)))>{t!(i18n, inspector.open_in_timeline)}</button>
                    {down.then(|| view! {
                        <button type="button" id="node-down" on:click=move |_| sv.with_value(|s| s.update(|vm| vm.set_node(id, false)))>{t!(i18n, inspector.take_node_down)}</button>
                        <button type="button" id="node-up" on:click=move |_| sv.with_value(|s| s.update(|vm| vm.set_node(id, true)))>{t!(i18n, inspector.bring_node_up)}</button>
                    })}
                </div>
            }.into_any()
            },
            Selection::Connection(id) => {
                let down = sv.with_value(|s| s.read(|vm| vm.offers_down(sel)).unwrap_or(false));
                view! {
                <div class="buttons">
                    {down.then(|| view! {
                        <button type="button" id="link-down" on:click=move |_| sv.with_value(|s| s.update(|vm| vm.set_link(id, false)))>{t!(i18n, inspector.take_link_down)}</button>
                        <button type="button" id="link-up" on:click=move |_| sv.with_value(|s| s.update(|vm| vm.set_link(id, true)))>{t!(i18n, inspector.bring_link_up)}</button>
                    })}
                </div>
            }.into_any()
            },
            // The run's checkpoints and the controls of RFC 009 rule 19.
            Selection::World => view! {
                <div class="buttons">
                    <button type="button" id="take-checkpoint" on:click=move |_| sv.with_value(|s| s.update(|vm| vm.take_checkpoint()))>{t!(i18n, inspector.take_checkpoint)}</button>
                    <button type="button" id="branch" on:click=move |_| sv.with_value(|s| s.update(|vm| vm.branch()))>{t!(i18n, inspector.branch)}</button>
                </div>
                <h3 id="checkpoints-title">{t!(i18n, inspector.checkpoints)}</h3>
                <ul class="checkpoints list" id="checkpoints" on:keydown=roving>{move || checkpoints().into_iter().enumerate().map(|(i, (index, tick, records, bytes))| view! {
                    <li class="checkpoint" data-index=index.to_string()><span>{catalogue::label(lang(), "inspector.checkpoint", &[("instant", catalogue::group(tick)), ("records", catalogue::group(records)), ("bytes", catalogue::value_text(lang(), None, &Value::Bytes(bytes)))])}</span><button type="button" class="export-checkpoint" tabindex=tabindex(checkpoint_focus, i) on:focus=move |_| checkpoint_focus.set(i) on:click=move |_| sv.with_value(|s| s.update(|vm| vm.preview_export(ExportKind::Checkpoint { index })))>{t!(i18n, inspector.export_checkpoint)}</button></li>
                }).collect_view()}</ul>
            }.into_any(),
            _ => view! { <div class="buttons"></div> }.into_any(),
        }
    };
    view! {
        <aside class="inspector" aria-labelledby="inspector-title">
            <h2 id="inspector-title">{t!(i18n, inspector.title)}</h2>
            <p class="help">{t!(i18n, inspector.help)}</p>
            <p id="inspector-kind" class="kind">{title}</p>
            <p id="inspector-statement" class="help" hidden=move || !statement()>{move || catalogue::label(lang(), "market.statement", &[])}</p>
            <dl id="inspector-facts">{move || facts().into_iter().map(|(k, v)| view! { <dt>{label(k)}</dt><dd data-fact=k>{v}</dd> }).collect_view()}</dl>
            {send_picker}
            {move || non_convergence().map(|(n, devices)| view! {
                <div id="inspector-nonconvergence" class="problems">
                    <p>{catalogue::label(lang(), "inspect.nonconv", &[("tick", catalogue::group(n.tick)), ("iterations", n.iterations.to_string()), ("actor", n.actor.clone())])}</p>
                    <p>{t!(i18n, inspect.nonconv_next)}</p>
                    <ul>
                        <li>{t!(i18n, inspect.next_iterations)}</li>
                        <li>{t!(i18n, inspect.next_method)}</li>
                        <li>{t!(i18n, inspect.next_min_step)}</li>
                        {devices.into_iter().map(|d| view! { <li>{catalogue::label(lang(), "inspect.next_device", &[("actor", d)])}</li> }).collect_view()}
                        <li>{t!(i18n, inspect.next_hold)}</li>
                    </ul>
                </div>
            })}
            <dl id="inspector-inspection" class="inspection">{move || inspection().into_iter().map(|(k, v)| view! { <dt>{k.clone()}</dt><dd data-inspect=k.clone()>{shown(k.clone(), v)}</dd> }).collect_view()}</dl>
            <form id="inspector-fields" on:submit=|ev| ev.prevent_default()>
                {move || fields().into_iter().map(|(prefix, i, f)| view! { <FieldInput shared=sv.with_value(|s| s.clone()) prefix=prefix index=i field=f on_type=on_type on_commit=on_commit/> }).collect_view()}
            </form>
            {actions}
            <button type="button" id="select-world" on:click=move |_| sv.with_value(|s| s.select(Selection::World))>{t!(i18n, inspector.world)}</button>
        </aside>
    }
}
