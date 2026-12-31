//! The shell's catalogues (RFC 007 rules 14 to 17; checklist C20): English and Japanese each
//! hold one sentence per code of the catalogue with the same placeholders, and one text per
//! value of every enumeration; nothing more, nothing less. The labels of the interface are
//! checked at compile time by `leptos_i18n`; the codes' sentences, rendered at run time, are
//! checked here.
use std::collections::BTreeSet;

use florn_control::catalogue::ENUMERATIONS;
use florn_control::{CATALOGUE, ParamType};

/// A flat JSON object of strings: `{"key": "text", ...}`, with the escapes JSON allows.
fn flat_json(text: &str) -> Vec<(String, String)> {
    let mut chars = text.chars();
    let mut strings = Vec::new();
    while let Some(c) = chars.next() {
        if c != '"' {
            continue;
        }
        let mut s = String::new();
        loop {
            match chars.next() {
                Some('"') | None => break,
                Some('\\') => match chars.next() {
                    Some('n') => s.push('\n'),
                    Some('t') => s.push('\t'),
                    Some('u') => {
                        let hex: String = (0..4).filter_map(|_| chars.next()).collect();
                        if let Some(ch) =
                            u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32)
                        {
                            s.push(ch);
                        }
                    }
                    Some(other) => s.push(other),
                    None => break,
                },
                Some(ch) => s.push(ch),
            }
        }
        strings.push(s);
    }
    strings
        .as_chunks::<2>()
        .0
        .iter()
        .map(|p| (p[0].clone(), p[1].clone()))
        .collect()
}

fn placeholders(s: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut rest = s;
    while let Some(i) = rest.find('{') {
        let after = &rest[i + 1..];
        let Some(j) = after.find('}') else { break };
        out.insert(after[..j].to_string());
        rest = &after[j + 1..];
    }
    out
}

#[test]
fn both_catalogues_cover_every_code_and_enumeration_exactly() {
    let en = flat_json(include_str!("../catalogue/en.json"));
    let ja = flat_json(include_str!("../catalogue/ja.json"));
    let keys = |c: &[(String, String)]| c.iter().map(|(k, _)| k.clone()).collect::<BTreeSet<_>>();
    assert_eq!(keys(&en), keys(&ja), "the same keys in both languages");
    let mut expected = BTreeSet::new();
    for e in CATALOGUE {
        expected.insert(format!("code.{}", e.name));
    }
    for (code, param) in florn_control::CLAUSES {
        expected.insert(format!("code.{code}.when.{param}"));
    }
    for (set, values) in ENUMERATIONS {
        for v in *values {
            expected.insert(format!("enum.{set}.{v}"));
        }
    }
    // The labels the shell fills in at run time (`label.*`) are the same keys in both.
    let labels: BTreeSet<String> = keys(&en)
        .into_iter()
        .filter(|k| k.starts_with("label."))
        .collect();
    assert!(!labels.is_empty());
    // The words for the kind of a scheduled change, as the list before a run shows it: one for
    // each kind a domain of the product has, and for the core's `message`.
    let change_kinds: BTreeSet<String> = ["link", "message", "node", "signal", "source"]
        .iter()
        .map(|k| format!("change-kind.{k}"))
        .collect();
    // The learning labs' stories (`lab.<name>.title`, `.story`, `.try`): the same in both.
    let labs: BTreeSet<String> = keys(&en)
        .into_iter()
        .filter(|k| k.starts_with("lab."))
        .collect();
    assert!(labs.iter().any(|k| k == "lab.ospf-lab.story"));
    for k in &labs {
        assert!(
            k.ends_with(".title")
                || k.ends_with(".story")
                || k.ends_with(".try")
                || k.ends_with(".line")
                || k.ends_with(".speed"),
            "{k}: a lab key is a title, a line, a story, a try or the speed it opens at"
        );
    }
    // A lab's opening speed is a number, not a sentence: the same in both, one the Speed menu offers
    // (`shell::SPEEDS`; 0 is as fast as possible).
    for k in labs.iter().filter(|k| k.ends_with(".speed")) {
        let value = |c: &[(String, String)]| c.iter().find(|(x, _)| x == k).map(|(_, v)| v.clone());
        assert_eq!(value(&en), value(&ja), "{k}: the same speed in both");
        let n: u64 = value(&en).unwrap().trim().parse().expect("a number");
        assert!(
            [100, 1_000, 10_000, 100_000, 0].contains(&n),
            "{k}: a speed of the menu"
        );
    }
    let mut all = expected.clone();
    all.extend(labels.iter().cloned());
    all.extend(labs.iter().cloned());
    all.extend(change_kinds);
    assert_eq!(
        keys(&en),
        all,
        "one sentence per code, one text per enumeration value, the labels, the kinds of a change"
    );
    for k in &labels {
        let text = |c: &[(String, String)]| {
            c.iter()
                .find(|(x, _)| x == k)
                .map(|(_, v)| v.clone())
                .unwrap()
        };
        assert_eq!(
            placeholders(&text(&en)),
            placeholders(&text(&ja)),
            "{k}: the same placeholders"
        );
        // A label carries values, except the market's plain words (`rise`, `no price yet`), which
        // are the keys of the view model's phrases.
        let word = k.strip_prefix("label.").is_some_and(|k| {
            florn_ui_model::market::text::KEYS.contains(&k)
                // The market's headings, buttons and the inspector's words for its fields are
                // plain words too.
                || k.starts_with("market.")
                || k.starts_with("inspect.market.")
                || k.starts_with("inspect.word.")
                || k.starts_with("inspect.reason.")
                // The timeline's words for an event's class and a fault, and its line for an
                // intervention whose content the view was not told.
                || k.starts_with("class.")
                || k.starts_with("fault.")
                || k == "timeline.unknown-intervention"
                // Why an exported record has no trace: a whole sentence with nothing to put in.
                || k.starts_with("files.trace-left-out.")
                || k == "files.parent-left-out"
        });
        assert!(
            word || !placeholders(&text(&en)).is_empty(),
            "{k}: a label with values"
        );
    }
    for e in CATALOGUE {
        let key = format!("code.{}", e.name);
        let text = |c: &[(String, String)]| {
            c.iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| v.clone())
                .unwrap()
        };
        // The sentence and its clauses name the parameters between them.
        let (mut te, mut tj) = (text(&en), text(&ja));
        for (code, param) in florn_control::CLAUSES {
            if *code != e.name {
                continue;
            }
            let key = format!("code.{code}.when.{param}");
            let clause = |c: &[(String, String)]| {
                let v = c.iter().find(|(k, _)| *k == key).map(|(_, v)| v.clone());
                v.unwrap_or_else(|| panic!("{key}"))
            };
            assert!(clause(&en).contains(&format!("{{{param}}}")), "{key}");
            assert!(clause(&ja).contains(&format!("{{{param}}}")), "{key}");
            te.push_str(&clause(&en));
            tj.push_str(&clause(&ja));
        }
        assert_eq!(
            placeholders(&te),
            placeholders(&tj),
            "{}: the same placeholders",
            e.name
        );
        for p in placeholders(&te) {
            assert!(
                e.params.iter().any(|(n, _)| *n == p),
                "{}: {{{p}}} is no parameter",
                e.name
            );
        }
        for (_, ty) in e.params {
            if let ParamType::Enum(set) = ty {
                assert!(
                    ENUMERATIONS.iter().any(|(s, _)| s == set),
                    "{}: enumeration {set}",
                    e.name
                );
            }
        }
        assert!(!te.trim().is_empty() && !tj.trim().is_empty());
    }
}

/// The sentence that says which actors a draft could not take names them in both languages.
#[test]
fn the_sentence_about_dropped_actors_has_its_placeholder_in_both_languages() {
    for (name, text) in [
        ("en", include_str!("../catalogue/en.json")),
        ("ja", include_str!("../catalogue/ja.json")),
    ] {
        let line = text
            .lines()
            .find(|l| l.contains("\"label.authoring.dropped\""))
            .unwrap_or_else(|| panic!("{name}: the sentence exists"));
        assert!(line.contains("{actors}"), "{name}: {line}");
    }
}

#[test]
fn every_key_of_the_markets_phrases_is_a_label_in_both_languages() {
    let en = flat_json(include_str!("../catalogue/en.json"));
    let ja = flat_json(include_str!("../catalogue/ja.json"));
    let words = florn_ui_model::market::text::WORDS;
    for key in florn_ui_model::market::text::KEYS
        .into_iter()
        .chain(words.iter().map(|(_, _, key)| *key))
    {
        let label = format!("label.{key}");
        for (name, c) in [("en", &en), ("ja", &ja)] {
            assert!(
                c.iter().any(|(k, _)| *k == label),
                "{label} is missing in {name}"
            );
        }
    }
}

#[test]
fn a_label_with_a_count_has_a_sentence_for_each_plural_form_in_both_languages() {
    // RFC 007 rules 15 and 16: "1 lots" and "1 interventions" are not written. A label that
    // carries a `{count}` or an `{n}` exists as `.one` and `.other`, in English and in Japanese
    // (which says the same in each), with the same placeholders in both forms.
    let en = flat_json(include_str!("../catalogue/en.json"));
    let ja = flat_json(include_str!("../catalogue/ja.json"));
    let mut counted = 0;
    for (name, c) in [("en", &en), ("ja", &ja)] {
        for (k, v) in c.iter().filter(|(k, _)| k.starts_with("label.")) {
            let has_count = {
                let p = placeholders(v);
                p.contains("count") || p.contains("n")
            };
            let form = k.ends_with(".one") || k.ends_with(".other");
            assert!(
                !form || has_count,
                "{name}: {k} is a plural form without a count"
            );
            // "0 lots (flat)" is only ever said for zero, which English writes in the plural.
            let zero_only = k == "label.market.position.flat";
            assert!(
                !has_count || form || zero_only,
                "{name}: {k} carries a count and has no plural forms"
            );
            if let Some(base) = k.strip_suffix(".one") {
                counted += 1;
                let other = c
                    .iter()
                    .find(|(x, _)| *x == format!("{base}.other"))
                    .unwrap_or_else(|| panic!("{name}: {k} has no .other"));
                assert_eq!(placeholders(v), placeholders(&other.1), "{name}: {base}");
            }
        }
    }
    assert!(counted >= 8, "the counted labels are there: {counted}");
}

/// The model is stated in four places (RFC 017 rule 9), in both languages, and the words are one
/// catalogue key's: the first paragraph of the market lab's story, the lab list's line for it, the
/// guide's market chapter, and the venue's and the flow's inspectors (one place). The inspector
/// reads the key itself; the others hold its text, so that a word changed in one is a test failing
/// until it is changed in all.
#[test]
fn the_market_lab_states_that_the_market_is_a_model_in_the_four_places() {
    let guides: [(&str, &str, &str); 2] = [
        (
            "en",
            include_str!("../catalogue/en.json"),
            include_str!("../../../docs/src/market.md"),
        ),
        (
            "ja",
            include_str!("../catalogue/ja.json"),
            include_str!("../../../docs/src/ja/market.md"),
        ),
    ];
    for (lang, file, guide) in guides {
        let c = flat_json(file);
        let get = |k: &str| {
            c.iter()
                .find(|(x, _)| x == k)
                .map(|(_, v)| v.clone())
                .unwrap_or_else(|| panic!("{lang}: no {k}"))
        };
        let statement = get("label.market.statement");
        assert!(!statement.is_empty());
        assert_eq!(
            get("lab.market-lab.line"),
            statement,
            "{lang}: the lab list's line"
        );
        assert_eq!(
            get("lab.market-lab.story").split("\n\n").next(),
            Some(statement.as_str()),
            "{lang}: the story's first paragraph"
        );
        assert!(
            guide.contains(&statement),
            "{lang}: the guide's market chapter"
        );
    }
    // The inspectors read the key, not a copy of its words.
    let inspector = include_str!("../src/shell/panels/inspector.rs");
    assert!(inspector.contains("\"market.statement\""));
    // And the lab list draws the line under the lab's title.
    assert!(include_str!("../src/shell/panels/labs.rs").contains("\"line\""));
}

/// The numbers the story of the market lab states are the ones `market_lab_story.rs` asserts of
/// the lab as shipped, written in both languages with the words around them.
#[test]
fn the_market_lab_story_states_the_numbers_the_lab_has() {
    for (lang, file) in [
        ("en", include_str!("../catalogue/en.json")),
        ("ja", include_str!("../catalogue/ja.json")),
    ] {
        let c = flat_json(file);
        let get = |k: &str| {
            c.iter()
                .find(|(x, _)| x == k)
                .map(|(_, v)| v.clone())
                .unwrap()
        };
        let story = get("lab.market-lab.story");
        for n in [
            "228",
            "629.53 CR",
            "667.73 CR",
            "38.20 CR",
            "100.00 CR",
            "110.00 CR",
            "99.51 CR",
            "110.08 CR",
        ] {
            assert!(story.contains(n), "{lang}: the story has {n}");
        }
        let try_it = get("lab.market-lab.try");
        for n in ["151s", "161s", "150", "140s", "151.01"] {
            assert!(try_it.contains(n), "{lang}: the try has {n}");
        }
    }
}
