//! The market's panels (RFC 017 rules 6, 7 and 14; external design §3.2 and §3.11): the table that
//! is the price chart's accessible twin, the book ladder and the profit and loss table as tables
//! in the document, and the actions a person has on a market run. **The model decides what is said
//! and the catalogue says it** (RFC 007 rule 19): a phrase is a key of `label.<key>` with values,
//! money is written by integer arithmetic by the model, and a time is written as the shell writes
//! every instant.
//!
//! The tables are reached by keyboard (one Tab stop each) and updated in place a few times a second
//! without moving the reader's focus: the wrapper that holds the focus is made once and only the
//! rows inside it are made again. Colour is never the only cue: a side, a gain or a loss, a rise
//! or a fall is a word or a sign in the cell (rules 4 and 7).
use florn_ui_model::ViewModel;
use florn_ui_model::amount::amount_text;
use florn_ui_model::market::bars::Bar;
use florn_ui_model::market::text::{self, Phrase};
use florn_ui_model::time::time_text;
use florn_ui_model::workspace::{PanelKind, SceneKind};
use leptos::prelude::*;

use crate::shell::i18n_gen::i18n::*;
use crate::shell::{Lang, Shared, catalogue, lang_of};

/// A phrase of the model as the catalogue says it, its times written as instants.
fn say(lang: Lang, p: &Phrase, seconds_per_tick: f64) -> String {
    catalogue::label(lang, p.key, &p.said(seconds_per_tick))
}

/// A price in whole steps as money, or the count when the instrument is not yet known.
fn price(vm: &ViewModel, steps: i64) -> String {
    match vm.market_instrument() {
        Some(i) => amount_text(&i.money(steps)),
        None => steps.to_string(),
    }
}

/// What the twin table and the live region say of the span at the chart's cursor: the same
/// digits in both, since both are made here (RFC 017 rule 3: a plot never disagrees with a table).
struct Twin {
    from: String,
    to: String,
    /// None for a span with no trade.
    bar: Option<[String; 5]>,
    trades: String,
    way: String,
    /// The span has no bar, and the display dropped samples there: not "no trade" (rule 3).
    incomplete: bool,
    /// The span has no bar and is older than the chart holds: not "no trade" (rule 3).
    not_held: bool,
    /// The span holds the run's instant and has no trade yet: in progress, not "no trade".
    pending: bool,
}

fn bar_cells(vm: &ViewModel, lang: Lang, spt: f64, b: &Bar) -> ([String; 5], String, String) {
    let cells = [
        price(vm, b.open),
        price(vm, b.high),
        price(vm, b.low),
        price(vm, b.close),
        say(lang, &text::volume(b.volume, b.volume_approximate()), spt),
    ];
    let trades = b.trades.map_or_else(
        || catalogue::label(lang, "market.trades.unknown", &[]),
        |t| t.to_string(),
    );
    let mut way = say(lang, &text::direction(b.direction()), spt);
    if b.in_progress {
        way.push_str(" · ");
        way.push_str(&say(lang, &text::in_progress(), spt));
    }
    (cells, trades, way)
}

fn twin(vm: &ViewModel, lang: Lang) -> Option<Twin> {
    let spt = vm.plots.seconds_per_tick;
    let r = vm.market_reading()?;
    let (bar, trades, way) = match &r.bar {
        Some(b) => {
            let (cells, trades, way) = bar_cells(vm, lang, spt, b);
            (Some(cells), trades, way)
        }
        None => (None, String::new(), String::new()),
    };
    Some(Twin {
        from: time_text(r.from, spt),
        to: time_text(r.to, spt),
        bar,
        trades,
        way,
        incomplete: r.incomplete,
        not_held: r.not_held,
        pending: r.pending,
    })
}

fn is_market_chart(vm: &ViewModel) -> bool {
    vm.workspace.scene() == SceneKind::Market
}

/// The chart's tools: the button for the other view, the live region that says the bar at the
/// cursor when it moves, and the table that is the chart's accessible twin (rule 7).
#[component]
pub(super) fn ChartTwin(shared: Shared) -> impl IntoView {
    let i18n = use_i18n();
    let rev = shared.rev;
    let sv = StoredValue::new_local(shared);
    let lang = move || lang_of(i18n.get_locale());
    let present = move || {
        rev.track();
        sv.with_value(|s| s.read(|vm| vm.workspace.switchable()).unwrap_or(false))
    };
    let on_chart = move || {
        rev.track();
        sv.with_value(|s| s.read(is_market_chart).unwrap_or(false))
    };
    let switch_label = move || {
        let key = if on_chart() {
            "market.view.sessions"
        } else {
            "market.view.chart"
        };
        catalogue::label(lang(), key, &[])
    };
    let switch = move |_| {
        sv.with_value(|s| {
            s.update(|vm| {
                if vm.workspace.switch_scene() {
                    s.view.borrow_mut().fit(vm);
                }
            })
        });
    };
    let now = move || {
        rev.track();
        sv.with_value(|s| s.read(|vm| twin(vm, lang())).flatten())
    };
    let live = move || {
        now()
            .map(|t| match &t.bar {
                Some([open, high, low, close, volume]) => catalogue::label(
                    lang(),
                    "market.cursor",
                    &[
                        ("from", t.from.clone()),
                        ("to", t.to.clone()),
                        ("open", open.clone()),
                        ("high", high.clone()),
                        ("low", low.clone()),
                        ("close", close.clone()),
                        ("volume", volume.clone()),
                        ("way", t.way.clone()),
                    ],
                ),
                None => catalogue::label(
                    lang(),
                    if t.pending {
                        "market.cursor.pending"
                    } else if t.not_held {
                        "market.cursor.not-held"
                    } else if t.incomplete {
                        "market.cursor.incomplete"
                    } else {
                        "market.cursor.none"
                    },
                    &[("from", t.from.clone()), ("to", t.to.clone())],
                ),
            })
            .unwrap_or_default()
    };
    let head = move |key: &str| catalogue::label(lang(), key, &[]);
    // The drops the display made, until the run's trace has filled the bars (rule 3).
    let incomplete = move || {
        rev.track();
        sv.with_value(|s| {
            s.read(|vm| {
                vm.incomplete_from().map(|from| {
                    let key = if vm.fill_needs_move_back() {
                        "market.incomplete-ended"
                    } else {
                        "market.incomplete"
                    };
                    catalogue::label(
                        lang(),
                        key,
                        &[("time", time_text(from, vm.plots.seconds_per_tick))],
                    )
                })
            })
            .flatten()
        })
    };
    let fit = move |_| {
        sv.with_value(|s| s.update(|vm| vm.fit_whole()));
    };
    let follow = move |_| {
        sv.with_value(|s| s.update(|vm| vm.follow_latest()));
    };
    view! {
        <div class="market-tools" hidden=move || !present()>
            <button type="button" id="market-view" on:click=switch>{switch_label}</button>
            <button type="button" id="market-fit" hidden=move || !on_chart() on:click=fit>{t!(i18n, plots.fit)}</button>
            <button type="button" id="market-follow" hidden=move || !on_chart() on:click=follow>{t!(i18n, plots.follow)}</button>
            <p class="help" id="market-hint" hidden=move || !on_chart()>{move || head("market.twin.hint")}</p>
            <p id="market-incomplete" class="help" role="status" hidden=move || !on_chart() || incomplete().is_none()>{move || incomplete().unwrap_or_default()}</p>
            <p id="market-live" class="visually-hidden" role="status" aria-live="polite">{live}</p>
            <table id="market-twin" class="market-table" hidden=move || !on_chart()>
                <caption>{move || head("market.twin.caption")}</caption>
                <thead><tr>
                    <th scope="col">{move || head("market.twin.from")}</th>
                    <th scope="col">{move || head("market.twin.to")}</th>
                    <th scope="col">{move || head("market.series.open")}</th>
                    <th scope="col">{move || head("market.series.high")}</th>
                    <th scope="col">{move || head("market.series.low")}</th>
                    <th scope="col">{move || head("market.series.close")}</th>
                    <th scope="col">{move || head("market.series.volume")}</th>
                    <th scope="col">{move || head("market.series.trades")}</th>
                    <th scope="col">{move || head("market.twin.way")}</th>
                </tr></thead>
                <tbody>{move || now().map(|t| match t.bar {
                    Some([open, high, low, close, volume]) => view! {
                        <tr data-bar="yes">
                            <td data-cell="from">{t.from}</td><td data-cell="to">{t.to}</td>
                            <td data-cell="open">{open}</td><td data-cell="high">{high}</td>
                            <td data-cell="low">{low}</td><td data-cell="close">{close}</td>
                            <td data-cell="volume">{volume}</td><td data-cell="trades">{t.trades}</td>
                            <td data-cell="way">{t.way}</td>
                        </tr>
                    }.into_any(),
                    None if t.pending => view! {
                        <tr data-bar="pending">
                            <td data-cell="from">{t.from}</td><td data-cell="to">{t.to}</td>
                            <td colspan="7" data-cell="none">{catalogue::label(lang(), "market.bar.pending", &[])}</td>
                        </tr>
                    }.into_any(),
                    None if t.not_held => view! {
                        <tr data-bar="not-held">
                            <td data-cell="from">{t.from}</td><td data-cell="to">{t.to}</td>
                            <td colspan="7" data-cell="none">{catalogue::label(lang(), "market.bar.not-held", &[])}</td>
                        </tr>
                    }.into_any(),
                    None if t.incomplete => view! {
                        <tr data-bar="incomplete">
                            <td data-cell="from">{t.from}</td><td data-cell="to">{t.to}</td>
                            <td colspan="7" data-cell="none">{catalogue::label(lang(), "market.bar.incomplete", &[])}</td>
                        </tr>
                    }.into_any(),
                    None => view! {
                        <tr data-bar="no">
                            <td data-cell="from">{t.from}</td><td data-cell="to">{t.to}</td>
                            <td colspan="7" data-cell="none">{catalogue::label(lang(), "market.bar.no-trade", &[])}</td>
                        </tr>
                    }.into_any(),
                })}</tbody>
            </table>
        </div>
    }
}

/// The market's tables beside the chart and the actions on it: the book ladder, the profit and
/// loss table and the three actions.
#[component]
pub(super) fn MarketPanels(shared: Shared) -> impl IntoView {
    view! {
        <Ladder shared=shared.clone()/>
        <Profit shared=shared.clone()/>
        <Actions shared=shared/>
    }
}

#[component]
fn Ladder(shared: Shared) -> impl IntoView {
    let i18n = use_i18n();
    let rev = shared.rev;
    let sv = StoredValue::new_local(shared);
    let lang = move || lang_of(i18n.get_locale());
    let visible = move || {
        rev.track();
        sv.with_value(|s| {
            s.read(|vm| vm.workspace.shows(PanelKind::Ladder))
                .unwrap_or(false)
        })
    };
    // Each row: its side word, its price and its lots, and the rows between (the spread, the
    // trading state), from the farthest sell down to the farthest buy.
    let rows = move || {
        rev.track();
        sv.with_value(|s| {
            s.read(|vm| {
                let lang = lang();
                let Some(m) = vm.market() else {
                    return Vec::new();
                };
                let side = |key: &str| catalogue::label(lang, key, &[]);
                let level =
                    |class: &'static str,
                     word: String,
                     l: &florn_ui_model::market::ladder::Level| {
                        (class, word, price(vm, l.price), l.quantity.to_string())
                    };
                let mut out = Vec::new();
                if m.ladder.sells.is_empty() && m.ladder.buys.is_empty() {
                    out.push((
                        "empty",
                        String::new(),
                        side("market.ladder.empty"),
                        String::new(),
                    ));
                }
                for l in &m.ladder.sells {
                    out.push(level("sell", side("market.side.sell"), l));
                }
                let spread = match m.ladder.spread {
                    Some(steps) => catalogue::label(
                        lang,
                        "market.ladder.spread",
                        &[("amount", price(vm, steps))],
                    ),
                    None => side("market.ladder.spread.none"),
                };
                out.push(("spread", String::new(), spread, String::new()));
                if m.ladder.halted {
                    out.push((
                        "halted",
                        String::new(),
                        say(lang, &text::halted(), vm.plots.seconds_per_tick),
                        String::new(),
                    ));
                }
                for l in &m.ladder.buys {
                    out.push(level("buy", side("market.side.buy"), l));
                }
                out
            })
            .unwrap_or_default()
        })
    };
    let head = move |key: &str| catalogue::label(lang(), key, &[]);
    view! {
        <section id="market-ladder" class="market-panel" hidden=move || !visible() aria-labelledby="market-ladder-title">
            <h2 id="market-ladder-title">{move || head("market.ladder.title")}</h2>
            <div class="market-scroll" role="region" tabindex="0" aria-labelledby="market-ladder-title">
                <table id="market-ladder-table" class="market-table">
                    <caption>{move || head("market.ladder.caption")}</caption>
                    <thead><tr>
                        <th scope="col">{move || head("market.ladder.col.side")}</th>
                        <th scope="col">{move || head("market.ladder.col.price")}</th>
                        <th scope="col">{move || head("market.ladder.col.quantity")}</th>
                    </tr></thead>
                    <tbody>{move || rows().into_iter().map(|(class, word, price, lots)| {
                        if class == "spread" || class == "halted" || class == "empty" {
                            view! { <tr class=class><td colspan="3" data-cell=class>{price}</td></tr> }.into_any()
                        } else {
                            view! { <tr class=class><th scope="row" data-cell="side">{word}</th><td data-cell="price">{price}</td><td data-cell="lots">{lots}</td></tr> }.into_any()
                        }
                    }).collect_view()}</tbody>
                </table>
            </div>
        </section>
    }
}

#[component]
fn Profit(shared: Shared) -> impl IntoView {
    let i18n = use_i18n();
    let rev = shared.rev;
    let sv = StoredValue::new_local(shared);
    let lang = move || lang_of(i18n.get_locale());
    let visible = move || {
        rev.track();
        sv.with_value(|s| {
            s.read(|vm| vm.workspace.shows(PanelKind::Profit))
                .unwrap_or(false)
        })
    };
    // One row for each owner: its name, its state (the word "faulted" and its time for an agent
    // that has faulted, so that a frozen row is never read as a quiet one), its position and its
    // profit and loss. Rows keep the scenario's order and are never ranked.
    let rows = move || {
        rev.track();
        sv.with_value(|s| {
            s.read(|vm| {
                let lang = lang();
                let spt = vm.plots.seconds_per_tick;
                let Some(m) = vm.market() else {
                    return Vec::new();
                };
                let one = |flow: bool, r: &florn_ui_model::market::profit::Row| {
                    let owner = if flow {
                        catalogue::label(lang, "market.flows.row", &[("owner", r.owner.clone())])
                    } else {
                        r.owner.clone()
                    };
                    let state = match r.faulted {
                        Some(tick) => say(lang, &text::faulted(tick), spt),
                        None => catalogue::label(lang, "market.profit.state.active", &[]),
                    };
                    (
                        if r.faulted.is_some() {
                            "faulted"
                        } else {
                            "active"
                        },
                        owner,
                        state,
                        say(lang, &text::position(r.position), spt),
                        say(lang, &text::profit(&r.profit), spt),
                    )
                };
                let mut out: Vec<_> = m.profit.agents.iter().map(|r| one(false, r)).collect();
                if !m.profit.flows.is_empty() {
                    out.push((
                        "group",
                        say(lang, &text::flows_heading(), spt),
                        String::new(),
                        String::new(),
                        String::new(),
                    ));
                }
                out.extend(m.profit.flows.iter().map(|r| one(true, r)));
                out
            })
            .unwrap_or_default()
        })
    };
    let head = move |key: &str| catalogue::label(lang(), key, &[]);
    view! {
        <section id="market-profit" class="market-panel" hidden=move || !visible() aria-labelledby="market-profit-title">
            <h2 id="market-profit-title">{move || head("market.profit.title")}</h2>
            <div class="market-scroll" role="region" tabindex="0" aria-labelledby="market-profit-title">
                <table id="market-profit-table" class="market-table">
                    <caption>{move || head("market.profit.caption")}</caption>
                    <thead><tr>
                        <th scope="col">{move || head("market.profit.col.owner")}</th>
                        <th scope="col">{move || head("market.profit.col.state")}</th>
                        <th scope="col">{move || head("market.profit.col.position")}</th>
                        <th scope="col">{move || head("market.profit.col.pnl")}</th>
                    </tr></thead>
                    <tbody>{move || rows().into_iter().map(|(class, owner, state, position, pnl)| {
                        if class == "group" {
                            view! { <tr class="group"><th scope="rowgroup" colspan="4" data-cell="group">{owner}</th></tr> }.into_any()
                        } else {
                            view! { <tr class=class><th scope="row" data-cell="owner">{owner}</th><td data-cell="state">{state}</td><td data-cell="position">{position}</td><td data-cell="pnl">{pnl}</td></tr> }.into_any()
                        }
                    }).collect_view()}</tbody>
                </table>
            </div>
        </section>
    }
}

/// "Halt trading", "Resume trading" and "Move the model price" (RFC 015 rule 16): interventions of
/// the market's own kinds, applied at the next instant, which the interventions list shows and
/// which can be kept as scheduled changes.
#[component]
fn Actions(shared: Shared) -> impl IntoView {
    let i18n = use_i18n();
    let rev = shared.rev;
    let sv = StoredValue::new_local(shared);
    let lang = move || lang_of(i18n.get_locale());
    let price_ref = NodeRef::<leptos::html::Input>::new();
    let present = move || {
        rev.track();
        sv.with_value(|s| s.read(|vm| vm.market_world().is_some()).unwrap_or(false))
    };
    let has_flow = move || {
        rev.track();
        sv.with_value(|s| s.read(|vm| vm.has_model_flow()).unwrap_or(false))
    };
    let help = move || {
        rev.track();
        let currency = sv
            .with_value(|s| s.read(|vm| vm.market_instrument().map(|i| i.currency)))
            .flatten()
            .unwrap_or_default();
        catalogue::label(lang(), "market.actions.help", &[("currency", currency)])
    };
    let label = move |key: &str| catalogue::label(lang(), key, &[]);
    view! {
        <section id="market-actions" class="market-panel" hidden=move || !present() aria-labelledby="market-actions-title">
            <h2 id="market-actions-title">{move || label("market.actions.title")}</h2>
            <div class="buttons">
                <button type="button" id="market-halt" on:click=move |_| sv.with_value(|s| s.update(|vm| { vm.set_trading(true); }))>{move || label("market.actions.halt")}</button>
                <button type="button" id="market-resume" on:click=move |_| sv.with_value(|s| s.update(|vm| { vm.set_trading(false); }))>{move || label("market.actions.resume")}</button>
            </div>
            <form id="market-price-form" hidden=move || !has_flow() on:submit=|ev| ev.prevent_default()>
                <label>{move || label("market.actions.price")}
                    <input type="text" id="market-price" node_ref=price_ref autocomplete="off" inputmode="decimal"/>
                </label>
                <button type="button" id="market-price-go" on:click=move |_| {
                    let written = price_ref.get().map(|i| i.value()).unwrap_or_default();
                    sv.with_value(|s| s.update(|vm| { vm.set_model_price(&written); }));
                    if let Some(i) = price_ref.get() { i.set_value(""); }
                }>{move || label("market.actions.price.go")}</button>
            </form>
            <p class="help" id="market-actions-help">{help}</p>
        </section>
    }
}
