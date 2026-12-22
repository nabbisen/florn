//! The panels (external design §3.2 to §3.13): header and run controls, labs and files, the
//! actors list (the canvas's twin), the canvas, the inspector, the timeline, the
//! interventions, the authoring form, the notices. Every string is a catalogue key; every
//! list is one Tab stop; fields are set from the model only when the selection changes.
mod authoring;
mod canvas;
mod header;
mod inspector;
mod labs;
mod market;
mod notices;
mod plots;
mod timeline;

use super::i18n_gen::i18n::*;
use authoring::Authoring;
use canvas::Canvas;
use header::Header;
use inspector::InspectorPanel;
use labs::{Actors, Files, Labs};
use leptos::prelude::*;
use market::MarketPanels;
use notices::Notices;
use plots::Plots;
use timeline::{Interventions, Timeline};
use wasm_bindgen::JsCast;

/// Arrow keys move the focus among the buttons of a list's items (one Tab stop).
pub(super) fn roving(ev: web_sys::KeyboardEvent) {
    let step = match ev.key().as_str() {
        "ArrowDown" | "ArrowRight" => 1,
        "ArrowUp" | "ArrowLeft" => -1,
        _ => return,
    };
    ev.prevent_default();
    let Some(target) = ev
        .target()
        .and_then(|t| t.dyn_into::<web_sys::Element>().ok())
    else {
        return;
    };
    let Some(li) = target.closest("li, tr").ok().flatten() else {
        return;
    };
    let sibling = if step > 0 {
        li.next_element_sibling()
    } else {
        li.previous_element_sibling()
    };
    if let Some(b) = sibling
        .and_then(|s| s.query_selector("button, input, select").ok().flatten())
        .and_then(|b| b.dyn_into::<web_sys::HtmlElement>().ok())
    {
        let _ = b.focus();
    }
}

/// A backward move waiting for the person's word: the tick and what it undoes, each as kind,
/// target, content and where it stands (applied at a tick, or not yet applied).
pub(super) type GoBackPlan = (u64, Vec<(String, String, String, String)>);

pub(super) fn tabindex(focused: RwSignal<usize>, i: usize) -> impl Fn() -> &'static str {
    move || if focused.get() == i { "0" } else { "-1" }
}

#[component]
pub fn App() -> impl IntoView {
    let i18n = use_i18n();
    let Some(shared) = super::shared() else {
        return view! { <p>"florn"</p> }.into_any();
    };
    Effect::new(move |_| {
        let lang = i18n.get_locale().as_str();
        if let Some(el) = document().document_element() {
            let _ = el.set_attribute("lang", lang);
        }
    });
    // The browser's engine stopped the Host's module (rule 32): the panels that reach the Host are
    // inert, and the notices and the language stay as they are.
    let rev = shared.rev;
    let sv = StoredValue::new_local(shared.clone());
    let engine_failed = move || {
        rev.track();
        sv.with_value(|s| s.read(|vm| vm.engine_failed()).unwrap_or(false))
    };
    let s = shared.clone();
    view! {
        <Header shared=s.clone()/>
        <main class="layout" inert=move || engine_failed().then_some("")>
            <div class="column left">
                <Actors shared=s.clone()/>
                <Labs shared=s.clone()/>
                <Files shared=s.clone()/>
                <Authoring shared=s.clone()/>
            </div>
            <Canvas shared=s.clone()/>
            <div class="column right">
                <MarketPanels shared=s.clone()/>
                <InspectorPanel shared=s.clone()/>
                <Interventions shared=s.clone()/>
            </div>
        </main>
        <div class="bottom" inert=move || engine_failed().then_some("")>
            <Timeline shared=s.clone()/>
            <Plots shared=s.clone()/>
        </div>
        <Notices shared=s/>
    }
    .into_any()
}
