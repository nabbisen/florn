//! The timeline and the interventions (§3.5, §3.7).
use super::{did, market_did, named, roving, tabindex};
use crate::shell::i18n_gen::i18n::*;
use crate::shell::{Lang, Shared, catalogue, lang_of};
use florn_ui_model::timeline::Kind;
use florn_ui_model::{Selection, ViewModel};
use leptos::prelude::*;

/// The most rows the list holds: the last that the filter admits.
const WINDOW: usize = 300;

/// What a row of the list says of its entry, in the person's language: the class of an
/// activation or a fault, who it is between, what happened and its detail. A notice is its
/// sentence; an intervention and a scheduled change are what they do; a fault is its code's word.
fn words(vm: &ViewModel, lang: Lang, i: usize) -> (String, String, String, String) {
    let e = &vm.timeline.entries[i];
    let class = match e.kind {
        Kind::Activation | Kind::Fault => vm
            .timeline
            .class_name(e.class)
            .map_or_else(String::new, |n| {
                catalogue::known(lang, &format!("class.{n}")).unwrap_or_else(|| n.to_string())
            }),
        _ => String::new(),
    };
    let who = match (e.origin, e.target) {
        (0, 0) => String::new(),
        (o, t) if o == 0 || o == t => named(vm, lang, t),
        (o, t) => format!("{} → {}", named(vm, lang, o), named(vm, lang, t)),
    };
    let (code, detail) = match e.kind {
        Kind::Notice => (String::new(), catalogue::sentence(lang, &e.code, &e.params)),
        Kind::Change => {
            let fields: Vec<(String, String)> = e
                .detail
                .split(' ')
                .filter_map(|p| p.split_once('='))
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect();
            match market_did(vm, lang, &e.code, &fields) {
                Some(words) => (words, String::new()),
                None => (catalogue::change_kind(lang, &e.code), e.detail.clone()),
            }
        }
        // The trace names an intervention's instant; what it did the view heard when the Host
        // applied it, and says nothing of one it did not hear.
        Kind::Intervention => vm.intervention_at(i).map_or_else(
            || {
                (
                    catalogue::label(lang, "timeline.unknown-intervention", &[]),
                    String::new(),
                )
            },
            |v| did(vm, lang, &v.kind, &v.content),
        ),
        Kind::Fault => (
            catalogue::known(lang, &e.code).unwrap_or_else(|| e.code.clone()),
            catalogue::label(
                lang,
                "timeline.fault-work",
                &[("metered", catalogue::group(e.metered))],
            ),
        ),
        _ => (e.code.clone(), e.detail.clone()),
    };
    (class, who, code, detail)
}

/// A row of the list: what it shows, and so what its key must hold. A row built for one record is
/// not reused for another (a second scenario's entry has the same index as the first's), and the
/// window moves under the rows that stay.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    /// The entry's index in the model's list: what a click and "step to here" address.
    i: usize,
    tick: u64,
    kind: Kind,
    class: String,
    who: String,
    code: String,
    detail: String,
    /// The notice's code, which the row carries as an attribute and does not show.
    data_code: String,
    has_send: bool,
    selected: bool,
}

impl Row {
    /// Everything the row shows, with the entry it addresses.
    fn key(
        &self,
    ) -> (
        usize,
        u64,
        u8,
        String,
        String,
        String,
        String,
        String,
        bool,
        bool,
    ) {
        (
            self.i,
            self.tick,
            self.kind as u8,
            self.class.clone(),
            self.who.clone(),
            self.data_code.clone(),
            self.code.clone(),
            self.detail.clone(),
            self.has_send,
            self.selected,
        )
    }
}

#[component]
pub(super) fn Timeline(shared: Shared) -> impl IntoView {
    let i18n = use_i18n();
    let rev = shared.rev;
    let sv = StoredValue::new_local(shared.clone());
    let focused = RwSignal::new(0usize);
    let kinds = [
        (Kind::Activation, "activation"),
        (Kind::Fault, "fault"),
        (Kind::Intervention, "intervention"),
        (Kind::Change, "change"),
        (Kind::Event, "event"),
        (Kind::Report, "report"),
        (Kind::Notice, "notice"),
    ];
    let kind_label = move |k: Kind| -> String {
        match k {
            Kind::Activation => t_string!(i18n, timeline.activation).to_string(),
            Kind::Fault => t_string!(i18n, timeline.fault).to_string(),
            Kind::Intervention => t_string!(i18n, timeline.intervention).to_string(),
            Kind::Change => t_string!(i18n, timeline.change).to_string(),
            Kind::Event => t_string!(i18n, timeline.event).to_string(),
            Kind::Report => t_string!(i18n, timeline.report).to_string(),
            Kind::Notice => t_string!(i18n, timeline.notice).to_string(),
        }
    };
    // The window: the last rows the filter admits, as the model holds them now. A memo, so that a
    // revision that changes nothing a row shows rebuilds nothing.
    let window = Memo::new(move |_| {
        rev.track();
        sv.with_value(|s| {
            s.read(|vm| {
                let visible = vm.timeline.visible();
                let start = visible.len().saturating_sub(WINDOW);
                visible[start..]
                    .iter()
                    .map(|&i| {
                        let e = &vm.timeline.entries[i];
                        let (class, who, code, detail) = words(vm, lang_of(i18n.get_locale()), i);
                        Row {
                            i,
                            tick: e.at.tick,
                            kind: e.kind,
                            class,
                            who,
                            code,
                            detail,
                            data_code: e.code.clone(),
                            has_send: !e.sends.is_empty() || vm.timeline.is_arrival(e),
                            selected: vm.timeline.selected == Some(i),
                        }
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
        })
    });
    // The one Tab stop of the list: the entry that last had focus while it is in the window, else
    // the first row. It is the entry's own index and not the row's place in the window, which moves
    // whenever the window does.
    let stop = Memo::new(move |_| {
        let f = focused.get();
        window.with(|w| {
            if w.iter().any(|r| r.i == f) {
                f
            } else {
                w.first().map_or(usize::MAX, |r| r.i)
            }
        })
    });
    let actors = move || {
        rev.track();
        sv.with_value(|s| {
            s.read(|vm| {
                vm.topology
                    .nodes
                    .iter()
                    .map(|n| (n.id, n.name.clone()))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
        })
    };
    let on_actor = move |ev: web_sys::Event| {
        let v = event_target_value(&ev);
        sv.with_value(|s| s.update(|vm| vm.timeline.filter.actor = v.parse::<u32>().ok()));
    };
    let toggle = move |k: Kind| {
        sv.with_value(|s| {
            s.update(|vm| {
                if let Some(i) = vm.timeline.filter.kinds.iter().position(|x| *x == k) {
                    vm.timeline.filter.kinds.remove(i);
                } else {
                    vm.timeline.filter.kinds.push(k);
                }
            })
        })
    };
    let filtered = move |k: Kind| {
        rev.track();
        sv.with_value(|s| {
            s.read(|vm| {
                vm.timeline.filter.kinds.is_empty() || vm.timeline.filter.kinds.contains(&k)
            })
            .unwrap_or(true)
        })
    };
    view! {
        <section class="timeline" aria-labelledby="timeline-title">
            <h2 id="timeline-title">{t!(i18n, timeline.title)}</h2>
            <div class="filters" role="group" aria-label=move || t_string!(i18n, timeline.filters)>
                <label>{t!(i18n, timeline.by_actor)}
                    <select id="timeline-actor" on:change=on_actor>
                        <option value="">{t!(i18n, timeline.every_actor)}</option>
                        {move || actors().into_iter().map(|(id, n)| view! { <option value=id.to_string()>{n}</option> }).collect_view()}
                    </select>
                </label>
                {kinds.iter().map(|&(k, key)| view! {
                    <label><input type="checkbox" class="kind-filter" data-kind=key prop:checked=move || filtered(k) on:change=move |_| toggle(k)/>{move || kind_label(k)}</label>
                }).collect_view()}
            </div>
            <ol class="list rows" id="timeline" on:keydown=roving>
                <For each=move || window.get() key=Row::key children=move |row| {
                    let Row { i, tick, kind, class, who, code, detail, data_code, has_send, selected } = row;
                    let kind_text = kind_label(kind);
                    let kind_attr = kind_text.clone();
                    let sentence = kind == Kind::Notice;
                    let select = move |_| sv.with_value(|s| if has_send { s.select(Selection::Message { entry: i, send: None }) } else { s.update(|vm| vm.timeline.selected = Some(i)) });
                    let tab = move || if stop.get() == i { "0" } else { "-1" };
                    view! {
                        <li class="row" class:sentence=sentence data-kind=kind_attr data-code=data_code aria-selected=selected.to_string()>
                            <button type="button" tabindex=tab on:focus=move |_| focused.set(i) on:click=select>
                                <span class="tick">{catalogue::group(tick)}</span>
                                <span class="kind">{kind_text}" "{class}</span>
                                <span class="who">{who}</span>
                                <span class="code">{code}</span>
                                <span class="detail">{detail}</span>
                            </button>
                            <button type="button" class="step-to" tabindex=tab on:click=move |_| sv.with_value(|s| s.update(|vm| vm.step_to(i)))>{t!(i18n, timeline.step_to)}</button>
                        </li>
                    }
                }/>
            </ol>
        </section>
    }
}

#[component]
pub(super) fn Interventions(shared: Shared) -> impl IntoView {
    let i18n = use_i18n();
    let rev = shared.rev;
    let sv = StoredValue::new_local(shared.clone());
    let undone_focus = RwSignal::new(0usize);
    let items = move || {
        rev.track();
        sv.with_value(|s| {
            s.read(|vm| {
                let lang = lang_of(i18n.get_locale());
                let list = |v: &[florn_ui_model::InterventionView]| {
                    v.iter()
                        .map(|i| {
                            // Why a kept one cannot be kept as a change (§3.5 item 5).
                            let reason = match i.keep(&vm.draft) {
                                Ok(()) => String::new(),
                                Err(florn_ui_model::NotKept::Pending) => {
                                    t_string!(i18n, interventions.not_kept_pending).to_string()
                                }
                                Err(florn_ui_model::NotKept::Content) => {
                                    t_string!(i18n, interventions.not_kept_content).to_string()
                                }
                                Err(florn_ui_model::NotKept::Target) => {
                                    t_string!(i18n, interventions.not_kept_target).to_string()
                                }
                            };
                            let applied = i
                                .applied_at
                                .map(|a| {
                                    catalogue::label(
                                        lang_of(i18n.get_locale()),
                                        "interventions.applied_at",
                                        &[("at", catalogue::group(a.tick))],
                                    )
                                })
                                .unwrap_or_else(|| {
                                    t_string!(i18n, interventions.pending).to_string()
                                });
                            let (words, detail) = did(vm, lang, &i.kind, &i.content);
                            let target = if vm.market_world() == Some(i.target) {
                                String::new()
                            } else {
                                named(vm, lang, i.target)
                            };
                            (words, target, detail, applied, reason, i.moves_when_kept())
                        })
                        .collect::<Vec<_>>()
                };
                (list(&vm.interventions), list(&vm.kept), list(&vm.undone))
            })
            .unwrap_or_default()
        })
    };
    let keep = move |_| sv.with_value(|s| s.update(|vm| vm.keep_as_changes()));
    view! {
        <section class="interventions" aria-labelledby="interventions-title">
            <h2 id="interventions-title">{t!(i18n, interventions.title)}</h2>
            <p class="help">{t!(i18n, interventions.help)}</p>
            <ul id="interventions">{move || items().0.into_iter().map(|(kind, target, content, applied, _, _)| view! { <li class="intervention">{kind}" "{target}" "{content}" — "{applied}</li> }).collect_view()}</ul>
            {move || { let undone = items().2; if undone.is_empty() { view! { <div></div> }.into_any() } else { view! {
                <div>
                    <h3 id="undone-title">{t!(i18n, interventions.undone)}</h3>
                    <ul class="undone list" id="undone" on:keydown=roving>{undone.into_iter().enumerate().map(|(i, (kind, target, content, applied, _, _))| view! { <li>{kind}" "{target}" "{content}" — "{applied}<button type="button" class="reapply" tabindex=tabindex(undone_focus, i) on:focus=move |_| undone_focus.set(i) on:click=move |_| sv.with_value(|s| s.update(|vm| vm.reapply(i)))>{t!(i18n, interventions.reapply)}</button><button type="button" class="discard-undone" tabindex=tabindex(undone_focus, i) on:click=move |_| sv.with_value(|s| s.update(|vm| vm.discard_undone(i)))>{t!(i18n, interventions.discard)}</button></li> }).collect_view()}</ul>
                </div>
            }.into_any() } }}
            {move || { let kept = items().1; if kept.is_empty() { view! { <div></div> }.into_any() } else { view! {
                <div>
                    <h3>{t!(i18n, interventions.kept)}</h3>
                    <p class="help">{t!(i18n, interventions.keep_help)}</p>
                    <ul id="kept">{kept.iter().map(|(kind, target, content, applied, reason, moves)| view! { <li class="kept-item">{kind.clone()}" "{target.clone()}" "{content.clone()}" — "{applied.clone()}<span class="reason">{if reason.is_empty() { String::new() } else { format!(" — {reason}") }}</span>{if *moves && reason.is_empty() { view! { <span class="keep-moves">" — "{t!(i18n, interventions.keep_moves)}</span> }.into_any() } else { view! { <span></span> }.into_any() }}</li> }).collect_view()}</ul>
                    {if kept.iter().any(|k| k.4.is_empty()) { view! { <button type="button" id="keep-as-changes" on:click=keep>{t!(i18n, interventions.keep_as_changes)}</button> }.into_any() } else { view! { <span></span> }.into_any() }}
                </div>
            }.into_any() } }}
        </section>
    }
}
