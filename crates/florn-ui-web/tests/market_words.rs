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
    for (k, v) in &p.values {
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
    say(12, "+12 lots (long)", "+12 ロット（ロング）");
    say(-3, "-3 lots (short)", "-3 ロット（ショート）");
    say(0, "0 lots (flat)", "0 ロット（ポジションなし）");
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
    assert_eq!(render(JA, &text::lots(12)), "12 ロット");
    assert_eq!(render(EN, &text::volume(1 << 24)), "≈16777216 lots");
    assert_eq!(render(JA, &text::volume(1 << 24)), "≈16777216 ロット");
}

#[test]
fn a_faulted_row_says_faulted_and_its_time_in_both_languages() {
    assert_eq!(render(EN, &text::faulted(150)), "faulted at tick 150");
    assert_eq!(render(JA, &text::faulted(150)), "ティック 150 でフォールト");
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
