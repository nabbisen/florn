//! The labs and files, and the actors list, the canvas's twin (§3.2, §3.9, §3.11).
use super::header::dropped_sentence;
use super::{roving, tabindex};
use crate::shell::i18n_gen::i18n::*;
use crate::shell::{Shared, catalogue, lang_of};
use florn_ui_model::Selection;
use florn_ui_model::florn_control::message::{ExportPreview, TraceLeftOut};
use florn_ui_model::florn_control::{
    Ends, ExportKind, Notification, RunState, Scope, Severity, Value,
};
use leptos::prelude::*;

#[component]
pub(super) fn Labs(shared: Shared) -> impl IntoView {
    let i18n = use_i18n();
    let labs = shared.labs;
    let lab = shared.lab;
    let sv = StoredValue::new_local(shared.clone());
    let focused = RwSignal::new(0usize);
    let story = move |part: &'static str| {
        let lang = lang_of(i18n.get_locale());
        lab.get()
            .and_then(|n| catalogue::lab_text(lang, &n, part))
            .unwrap_or_default()
    };
    // A story is paragraphs, written in the catalogue with a blank line between them: the first
    // of a market's is the statement that it is a model (RFC 017 rule 9).
    let paragraphs =
        move || -> Vec<String> { story("story").split("\n\n").map(str::to_string).collect() };
    view! {
        <section class="labs" aria-labelledby="labs-title">
            <h2 id="labs-title">{t!(i18n, labs.title)}</h2>
            <p class="help">{t!(i18n, labs.help)}</p>
            <ol class="list" on:keydown=roving>
                <For each=move || labs.get().into_iter().enumerate() key=|(_, l)| l.name.clone() children=move |(i, lab)| {
                    let name = lab.name.clone();
                    let (attr, label, target) = (name.clone(), name.clone(), name);
                    let line_of = label.clone();
                    let title = move || catalogue::lab_text(lang_of(i18n.get_locale()), &label, "title").unwrap_or_else(|| label.clone());
                    // A lab's one line under its title, when the catalogue has one (a market's says that it is a model).
                    let line = move || catalogue::lab_text(lang_of(i18n.get_locale()), &line_of, "line");
                    view! {
                        <li><button type="button" class="lab" data-lab=attr tabindex=tabindex(focused, i) on:focus=move |_| focused.set(i) on:click=move |_| sv.with_value(|s| s.load_lab(&target))>{title}</button>{move || line().map(|l| view! { <p class="help lab-line">{l}</p> })}</li>
                    }
                }/>
            </ol>
            <div class="story" id="lab-story" tabindex="0" role="region" aria-labelledby="lab-title">
                <h3 id="lab-title">{move || story("title")}</h3>
                <For each=move || paragraphs().into_iter().enumerate() key=|(i, p)| (*i, p.clone()) children=|(_, p)| view! { <p>{p}</p> }/>
                <p class="help">{move || story("try")}</p>
            </div>
        </section>
    }
}

#[component]
pub(super) fn Files(shared: Shared) -> impl IntoView {
    let i18n = use_i18n();
    // Whether a run record carries the payload bytes (RFC 005 rule 30): asked for, then previewed.
    let with_payloads = RwSignal::new(false);
    let rev = shared.rev;
    let sv = StoredValue::new_local(shared.clone());
    let preview = move || -> Option<ExportPreview> {
        rev.track();
        sv.with_value(|s| s.read(|vm| vm.preview.clone()).flatten())
    };
    // A parent's record that was kept without its trace (RFC 009, amended 2026-12-31).
    let parent_left_out = move || -> String {
        rev.track();
        let kept_without = sv.with_value(|s| s.read(|vm| vm.parent_left_out.is_some()));
        if kept_without == Some(true) {
            catalogue::label(lang_of(i18n.get_locale()), "files.parent-left-out", &[])
        } else {
            String::new()
        }
    };
    // Origin storage's files (RFC 009 rule 16): kind, name, key, size.
    let files = move || -> Vec<(String, String, String, u64)> {
        rev.track();
        sv.with_value(|s| {
            s.read(|vm| {
                vm.files
                    .iter()
                    .map(|f| (f.kind.clone(), f.name.clone(), f.key.clone(), f.bytes))
                    .collect()
            })
            .unwrap_or_default()
        })
    };
    // A draft that could not take an actor is not saved (`Draft::can_apply`): said beside the button.
    let dropped = move || -> Vec<(u32, String)> {
        rev.track();
        sv.with_value(|s| s.read(|vm| vm.draft.dropped.clone()).unwrap_or_default())
    };
    let file_focus = RwSignal::new(0usize);
    let storage_note = move || -> String {
        rev.track();
        let items = sv
            .with_value(|s| s.read(|vm| vm.files.len() as u64))
            .unwrap_or(0);
        let n = Notification::new(
            "storage.cache",
            Severity::Info,
            Scope::default(),
            Ends::Nothing,
        )
        .with("items", Value::Count(items));
        catalogue::render(lang_of(i18n.get_locale()), &n)
    };
    view! {
        <section class="files-section" aria-labelledby="files-heading">
            <h2 id="files-heading">{t!(i18n, files.title)}</h2>
            <p class="help">{t!(i18n, files.cache_note)}</p>
            <div class="buttons">
                <button type="button" id="open-scenario" on:click=move |_| sv.with_value(|s| s.pick_file("scenario"))>{t!(i18n, files.open_scenario)}</button>
                <button type="button" id="save-scenario" prop:disabled=move || !dropped().is_empty() on:click=move |_| sv.with_value(|s| s.save_scenario())>{t!(i18n, files.save_scenario)}</button>
                <button type="button" id="import-module" on:click=move |_| sv.with_value(|s| s.pick_file("module"))>{t!(i18n, files.import_module)}</button>
                <label class="export-payloads"><input type="checkbox" id="export-payloads" prop:checked=move || with_payloads.get() on:change=move |ev| with_payloads.set(event_target_checked(&ev))/>{t!(i18n, files.export_payloads)}</label>
                <button type="button" id="export-record" on:click=move |_| sv.with_value(|s| s.update(|vm| vm.preview_export(ExportKind::RunRecord { trace: true, payloads: with_payloads.get_untracked() })))>{t!(i18n, files.export_record)}</button>
                {move || { rev.track(); sv.with_value(|s| s.read(|vm| vm.export_offer.is_some()).unwrap_or(false)) }.then(|| view! {
                    <button type="button" id="export-lean" on:click=move |_| sv.with_value(|s| s.update(|vm| vm.export_without_trace()))>{t!(i18n, files.export_lean)}</button>
                })}
                <button type="button" id="replay-record" on:click=move |_| sv.with_value(|s| s.pick_file("record"))>{t!(i18n, files.replay_record)}</button>
                <button type="button" id="load-checkpoint" on:click=move |_| sv.with_value(|s| s.pick_file("checkpoint"))>{t!(i18n, files.load_checkpoint)}</button>
            </div>
            <p id="save-dropped" class="problems">{move || dropped_sentence(lang_of(i18n.get_locale()), &dropped())}</p>
            <p class="help">{t!(i18n, files.replay_note)}</p>
            <h3 id="files-title">{t!(i18n, files.stored)}</h3>
            <p class="help" id="storage-note">{storage_note}</p>
            <p id="parent-left-out" class="problems">{parent_left_out}</p>
            <ul class="files list" id="files" on:keydown=roving>{move || { let list = files(); if list.is_empty() { vec![view! { <li class="help">{t!(i18n, files.none_stored)}</li> }.into_any()] } else { list.into_iter().enumerate().map(|(i, (kind, name, key, bytes))| {
                let (k1, k2, attr) = (key.clone(), key.clone(), key);
                let text = catalogue::label(lang_of(i18n.get_locale()), "files.item", &[("kind", catalogue::enum_text(lang_of(i18n.get_locale()), "file-kind", &kind)), ("name", name), ("bytes", catalogue::value_text(lang_of(i18n.get_locale()), None, &Value::Bytes(bytes)))]);
                // One Tab stop for the list: the focused row's buttons, arrow keys between rows.
                view! { <li class="file" data-key=attr data-kind=kind><span>{text}</span><button type="button" class="open-stored" tabindex=tabindex(file_focus, i) on:focus=move |_| file_focus.set(i) on:click=move |_| sv.with_value(|s| s.open_stored(&k1))>{t!(i18n, files.open_stored)}</button><button type="button" class="export-stored" tabindex=tabindex(file_focus, i) on:click=move |_| sv.with_value(|s| s.export_stored(&k2))>{t!(i18n, files.export_stored)}</button></li> }.into_any()
            }).collect::<Vec<_>>() } }}</ul>
            {move || preview().map(|p| {
                let kind = p.kind.as_str().to_string();
                let payloads = if p.payloads { t_string!(i18n, yes).to_string() } else { t_string!(i18n, no).to_string() };
                let modules: Vec<String> = p.modules.iter().map(|(n, h)| format!("{n} {h}")).collect();
                // The preview is drawn again as the run changes: it can end while this is open.
                let ended = sv.with_value(|s| s.read(|vm| vm.run.state == RunState::Ended).unwrap_or(false));
                view! {
                    <div class="preview" id="export-preview" role="dialog" aria-labelledby="preview-title">
                        <h3 id="preview-title">{t!(i18n, files.preview_title)}</h3>
                        <p>{catalogue::label(lang_of(i18n.get_locale()), "files.preview", &[("kind", catalogue::enum_text(lang_of(i18n.get_locale()), "file-kind", &kind)), ("size", catalogue::group(p.bytes)), ("payloads", payloads)])}</p>
                        {p.trace_left_out.map(|why| view! { <p id="preview-left-out" class="problems">{catalogue::label(lang_of(i18n.get_locale()), left_out_key(why, ended), &[])}</p> })}
                        <ul>{modules.into_iter().map(|m| view! { <li>{m}</li> }).collect_view()}</ul>
                        <button type="button" id="export-confirm" on:click=move |_| sv.with_value(|s| s.update(|vm| vm.confirm_pending_export()))>{t!(i18n, files.confirm)}</button>
                        <button type="button" id="export-cancel" on:click=move |_| sv.with_value(|s| s.update(|vm| vm.dismiss_preview()))>{t!(i18n, cancel)}</button>
                    </div>
                }
            })}
        </section>
    }
}

/// The catalogue's sentence for why a record is written without its trace. A run that has ended
/// inside an instant cannot complete it, and Step there begins a new run: its sentence advises
/// neither (RFC 009).
fn left_out_key(why: TraceLeftOut, ended: bool) -> &'static str {
    match why {
        TraceLeftOut::InsideInstant if ended => "files.trace-left-out.ended-inside-instant",
        TraceLeftOut::InsideInstant => "files.trace-left-out.inside-instant",
        TraceLeftOut::NotHeld => "files.trace-left-out.not-held",
        TraceLeftOut::Unreadable => "files.trace-left-out.unreadable",
    }
}

#[component]
pub(super) fn Actors(shared: Shared) -> impl IntoView {
    let i18n = use_i18n();
    let rev = shared.rev;
    let sv = StoredValue::new_local(shared.clone());
    let focused = RwSignal::new(0usize);
    let nodes = move || {
        rev.track();
        sv.with_value(|s| {
            s.read(|vm| {
                vm.topology
                    .nodes
                    .iter()
                    .map(|n| {
                        (
                            n.id,
                            n.name.clone(),
                            n.faulted,
                            n.down,
                            vm.selection == Selection::Actor(n.id),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
        })
    };
    view! {
        <nav class="actors" aria-labelledby="actors-title">
            <h2 id="actors-title">{t!(i18n, actors.title)}</h2>
            <p class="help">{t!(i18n, actors.help)}</p>
            <ol class="list" id="actors" on:keydown=roving>
                <For each=move || nodes().into_iter().enumerate() key=|(_, n)| (n.0, n.1.clone(), n.2, n.3, n.4) children=move |(i, (id, name, faulted, down, selected))| {
                    let status = if faulted { t_string!(i18n, actors.faulted).to_string() } else if down { t_string!(i18n, actors.down).to_string() } else { String::new() };
                    view! {
                        <li><button type="button" class="actor" data-actor=id.to_string() tabindex=tabindex(focused, i) aria-pressed=selected.to_string() on:focus=move |_| focused.set(i) on:click=move |_| sv.with_value(|s| s.select(Selection::Actor(id)))>
                            <span class="name">{name}</span>
                            <span class="status-word">{status}</span>
                        </button></li>
                    }
                }/>
            </ol>
        </nav>
    }
}
