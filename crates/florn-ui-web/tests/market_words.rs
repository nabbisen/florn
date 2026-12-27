//! The market's numbers as words (RFC 017 rule 4 and its test row "Money as text"), in both
//! languages, from the catalogue files the shell reads. The model returns a phrase, a key and the
//! values to put in it; this renders each the way the shell does (`catalogue::label` with the
//! phrase's key and values: the `label.<key>` sentence with its `{placeholders}` replaced) and holds the result to the words of
//! the rule. The numbers are the same in both languages and have no grouping.
use florn_control::message::{Amount, Scale};
use florn_ui_model::market::bars::Direction;
use florn_ui_model::market::profit::Profit;
use florn_ui_model::market::text::{self, Phrase};

const EN: &str = include_str!("../catalogue/en.json");
const JA: &str = include_str!("../catalogue/ja.json");

/// The text of a key in a catalogue file: `"key": "text",` on one line (the market's texts have no
/// escapes beyond the apostrophe of "the model's flow", which JSON does not escape).
fn lookup(file: &str, key: &str) -> String {
    let head = format!(" \"{key}\": \"");
    let line = file
        .lines()
        .find_map(|l| l.strip_prefix(head.as_str()))
        .unwrap_or_else(|| panic!("{key} is not in the catalogue"));
    let text = line.strip_suffix("\",").or(line.strip_suffix('"')).unwrap();
    assert!(
        !text.contains('\\'),
        "{key}: an escape the test does not read"
    );
    text.to_string()
}

/// A phrase as the shell writes it.
fn render(file: &str, p: &Phrase) -> String {
    let mut out = lookup(file, &format!("label.{}", p.key));
    // The values as the shell puts them in: a time is a tick written as an instant, at the lab's
    // tick of one nanosecond.
    for (k, v) in &p.said(1e-9) {
        out = out.replace(&format!("{{{k}}}"), v);
    }
    assert!(
        !out.contains('{'),
        "{}: a placeholder is left in {out}",
        p.key
    );
    out
}

fn money(value: i64) -> Amount {
    Amount {
        value,
        scale: Scale {
            digits: 1,
            places: 2,
        },
        unit: "CR".into(),
    }
}

#[test]
fn a_position_says_its_sign_and_a_word_in_both_languages_zero_included() {
    let say = |lots, en: &str, ja: &str| {
        assert_eq!(render(EN, &text::position(lots)), en);
        assert_eq!(render(JA, &text::position(lots)), ja);
    };
    say(12, "+12 lots (long)", "+12 ロット（買い持ち）");
    say(1, "+1 lot (long)", "+1 ロット（買い持ち）");
    say(-1, "-1 lot (short)", "-1 ロット（売り持ち）");
    say(-3, "-3 lots (short)", "-3 ロット（売り持ち）");
    say(0, "0 lots (flat)", "0 ロット（持ち高なし）");
}

#[test]
fn a_profit_says_its_sign_and_a_word_in_both_languages_zero_included() {
    let say = |steps, en: &str, ja: &str| {
        let p = Profit::Amount(money(steps));
        assert_eq!(render(EN, &text::profit(&p)), en);
        assert_eq!(render(JA, &text::profit(&p)), ja);
    };
    say(4_000, "+40.00 CR (gain)", "+40.00 CR（利益）");
    say(-1_250, "-12.50 CR (loss)", "-12.50 CR（損失）");
    say(0, "0.00 CR (even)", "0.00 CR（損益なし）");
}

#[test]
fn before_the_first_trade_it_is_no_price_yet_in_both_languages() {
    assert_eq!(
        render(EN, &text::profit(&Profit::NoPriceYet)),
        "no price yet"
    );
    assert_eq!(
        render(JA, &text::profit(&Profit::NoPriceYet)),
        "まだ価格なし"
    );
}

#[test]
fn a_quantity_is_a_whole_number_of_lots_with_the_word_and_a_big_volume_is_marked() {
    assert_eq!(render(EN, &text::lots(12)), "12 lots");
    assert_eq!(render(EN, &text::lots(1)), "1 lot");
    assert_eq!(render(JA, &text::lots(1)), "1 ロット");
    assert_eq!(render(JA, &text::lots(12)), "12 ロット");
    assert_eq!(render(EN, &text::volume(1 << 24, true)), "≈16777216 lots");
    assert_eq!(render(JA, &text::volume(1 << 24, true)), "≈16777216 ロット");
}

#[test]
fn a_faulted_row_says_faulted_and_its_time_in_both_languages() {
    assert_eq!(render(EN, &text::faulted(150)), "faulted at 150 ns");
    assert_eq!(render(JA, &text::faulted(150)), "150 ns でフォールト");
    // At the lab's tick a fault at one minute is not "tick 60000000000".
    assert_eq!(
        render(EN, &text::faulted(60_000_000_000)),
        "faulted at 60 s"
    );
}

#[test]
fn the_way_of_a_bar_is_a_word_and_not_only_a_shape() {
    let words = |file| {
        [Direction::Rise, Direction::Fall, Direction::Unchanged]
            .map(|d| render(file, &text::direction(d)))
    };
    assert_eq!(words(EN), ["rise", "fall", "unchanged"]);
    assert_eq!(words(JA), ["上昇", "下落", "変わらず"]);
}

#[test]
fn every_phrase_the_model_can_make_renders_in_both_languages_with_no_placeholder_left() {
    let phrases = [
        text::in_progress(),
        text::no_trade(),
        text::flows_heading(),
        text::halted(),
        text::itself("flow-a"),
    ];
    for p in &phrases {
        let (en, ja) = (render(EN, p), render(JA, p));
        assert!(!en.is_empty() && !ja.is_empty());
        assert_ne!(en, ja, "{}: a word with no translation", p.key);
    }
    assert!(render(EN, &text::itself("flow-a")).contains("flow-a"));
    assert!(render(JA, &text::itself("flow-a")).contains("flow-a"));
    assert_eq!(render(EN, &text::flows_heading()), "the model's flow");
}

/// The glossary's rows of the external design (§8): `English · English` over `日本語 · 日本語`.
fn glossary() -> Vec<(String, String)> {
    let doc = include_str!("../../../docs/src/external-design.md");
    let mut out = Vec::new();
    for line in doc
        .lines()
        .filter(|l| l.starts_with("| ") && l.contains(" · "))
    {
        let cells: Vec<&str> = line.trim_matches('|').split('|').map(str::trim).collect();
        if let [en, ja] = cells.as_slice() {
            let (en, ja): (Vec<_>, Vec<_>) = (
                en.split(" · ").map(str::to_string).collect(),
                ja.split(" · ").map(str::to_string).collect(),
            );
            if en.len() == ja.len() {
                out.extend(en.into_iter().zip(ja));
            }
        }
    }
    out
}

#[test]
fn the_japanese_of_the_market_uses_the_glossarys_one_translation_for_each_term() {
    // RFC 017 rule 11: one translation each, used everywhere (the external design's §8).
    let g = glossary();
    let term = |en: &str| {
        g.iter()
            .find(|(e, _)| e == en)
            .unwrap_or_else(|| panic!("{en} is in the glossary"))
            .1
            .clone()
    };
    for (key, en_term) in [
        ("market.position.long.other", "Long"),
        ("market.position.short.other", "Short"),
        ("market.position.flat", "Flat"),
        ("market.profit.gain", "Gain"),
        ("market.profit.loss", "Loss"),
        ("market.profit.even", "Even"),
        ("market.series.open", "Open"),
        ("market.series.high", "High"),
        ("market.series.low", "Low"),
        ("market.series.close", "Close"),
        ("market.series.volume", "Volume"),
        ("market.halted", "Halt"),
        ("market.actions.halt", "Halt"),
        ("market.ladder.title", "Order book"),
        ("market.ladder.spread", "Spread"),
        ("market.profit.title", "Profit and loss"),
        ("market.flows.heading", "Flow"),
        ("market.profit.col.owner", "Agent"),
        ("inspect.market.bids", "Bid"),
        ("inspect.market.asks", "Ask"),
        ("inspect.market.instrument", "Instrument"),
        ("inspect.market.last-price", "Last trade"),
        ("inspect.market.model-price", "Model price"),
        ("inspect.market.sessions", "Session"),
        ("inspect.word.venue", "Venue"),
        ("inspect.word.session", "Session"),
        ("inspect.word.flow", "Flow"),
        ("inspect.word.bid", "Bid"),
        ("inspect.word.ask", "Ask"),
    ] {
        let ja = lookup(JA, &format!("label.{key}"));
        assert!(
            ja.contains(&term(en_term)),
            "{key}: {ja} does not use {} for {en_term}",
            term(en_term)
        );
    }
}

#[test]
fn what_a_persons_action_did_is_said_in_words_in_both_languages() {
    let say = |kind, name: &str, value: &str, en: &str, ja: &str| {
        let p = text::change(kind, &[(name.to_string(), value.to_string())]).expect("the market's");
        assert_eq!(render(EN, &p), en);
        assert_eq!(render(JA, &p), ja);
    };
    say("trading", "state", "halted", "trading halted", "取引停止");
    say("trading", "state", "open", "trading resumed", "取引再開");
    say(
        "model-price",
        "price",
        "110.00CR",
        "model price moved to 110.00 CR",
        "モデル価格を 110.00 CR に変更",
    );
    assert!(text::change("link", &[]).is_none(), "another domain's");
}

#[test]
fn an_inspected_number_says_what_it_is_and_a_decoded_quantity_is_in_lots() {
    let said = |name, value| text::inspected(name, &money(value)).map(|p| render(EN, &p));
    assert_eq!(said("position", -3).as_deref(), Some("-3 lots (short)"));
    assert_eq!(said("max-order", 1).as_deref(), Some("1 lot"));
    assert_eq!(said("volume", 12).as_deref(), Some("12 lots"));
    assert_eq!(
        said("profit-and-loss", -1_250).as_deref(),
        Some("-12.50 CR (loss)")
    );
    // A price, cash and a count are written as they are.
    for name in ["last-price", "cash", "max-resting", "trades"] {
        assert_eq!(said(name, 5), None, "{name}");
    }
    let fields = [
        ("quantity", "4"),
        ("bid", "99.50 CR × 2"),
        ("dropped", "3"),
        ("ask", "none"),
    ]
    .map(|(k, v)| (k.to_string(), v.to_string()));
    let got = florn_ui_model::market::decode::said(&fields, |p| render(EN, p));
    let got: Vec<&str> = got.iter().map(|(_, v)| v.as_str()).collect();
    assert_eq!(got, ["4 lots", "99.50 CR × 2 lots", "3", "none"]);
}
