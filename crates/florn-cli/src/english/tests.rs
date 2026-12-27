use super::*;
use florn_control::{At, CATALOGUE, Ends, ParamType, Scope};

/// Every code has a sentence whose placeholders are exactly its parameters (RFC 007 rule 15).
#[test]
fn the_table_covers_the_catalogue_exactly() {
    assert_eq!(TABLE.len(), CATALOGUE.len());
    assert_eq!(CLAUSE_SENTENCES.len(), florn_control::CLAUSES.len());
    for e in CATALOGUE {
        let w = what(e.name).unwrap_or_else(|| panic!("{} has no sentence", e.name));
        // The sentence and its clauses name the parameters between them.
        let mut whole = w.to_string();
        for (code, param) in florn_control::CLAUSES {
            if *code == e.name {
                let key = format!("{code}.when.{param}");
                let clause = what(&key).unwrap_or_else(|| panic!("{key} has no sentence"));
                assert!(clause.contains(&format!("{{{param}}}")), "{key}");
                assert!(clause.ends_with('.'), "{key}: a whole sentence");
                whole.push_str(clause);
            }
        }
        let mut placeholders: Vec<String> = Vec::new();
        let mut rest = whole.as_str();
        while let Some(i) = rest.find('{') {
            let j = rest[i..].find('}').expect("closed placeholder") + i;
            placeholders.push(rest[i + 1..j].to_string());
            rest = &rest[j + 1..];
        }
        let mut params: Vec<String> = e.params.iter().map(|(n, _)| n.to_string()).collect();
        placeholders.sort();
        placeholders.dedup();
        params.sort();
        assert_eq!(placeholders, params, "{}", e.name);
        assert!(w.ends_with('.'), "{}: a whole sentence", e.name);
    }
}

#[test]
fn an_unknown_code_is_rendered_with_its_code_and_parameters() {
    let n = florn_control::Notification::new(
        "future.code",
        florn_control::Severity::Info,
        florn_control::Scope::run(),
        florn_control::Ends::Nothing,
    )
    .with("x", Value::Count(7));
    let text = render(&n);
    assert!(
        text.contains("unknown message") && text.contains("future.code") && text.contains("7"),
        "{text}"
    );
}

#[test]
fn values_are_formatted_by_type() {
    assert_eq!(format_value(&Value::Count(10_000_000)), "10,000,000");
    assert_eq!(format_value(&Value::Bytes(4 * 1024 * 1024)), "4 MiB");
    assert_eq!(format_value(&Value::Bytes(1536)), "1.5 KiB");
    assert_eq!(format_value(&Value::Bytes(12)), "12 B");
    assert_eq!(
        format_value(&Value::Quantity("5".into(), "ms".into())),
        "5ms"
    );
    assert_eq!(
        format_value(&Value::Instant(At {
            tick: 12_345,
            microstep: 3
        })),
        "tick 12,345 (+3)"
    );
    assert_eq!(
        format_value(&Value::Enum("end-reached".into())),
        "end reached"
    );
    let n = florn_control::Code::RunEnded.notification(
        florn_control::Scope::run(),
        vec![Value::Enum("end-reached".into())],
    );
    assert_eq!(render(&n), "The run ended: end reached.");
    assert_eq!(line(&n), "info: run.ended: The run ended: end reached.");
}

#[test]
fn a_replay_that_lacks_what_it_needs_says_the_trace_or_the_payload_bytes() {
    // RFC 013 rule 20: a record can hold its trace and lack some payloads, so the sentence says
    // "or"; and the five outcomes' codes each have a sentence naming what they count.
    let n = florn_control::Notification::new(
        "replay.needs-payloads",
        florn_control::Severity::Error,
        florn_control::Scope::run(),
        florn_control::Ends::Nothing,
    )
    .with("side", florn_control::Value::Enum("recorded".into()));
    let text = render(&n);
    assert!(text.contains("the trace or the payload bytes of"), "{text}");
    assert!(!text.contains("trace and the payloads"), "{text}");
}

/// A count's clause follows the sentence only when the count is above zero (RFC 007 4.8).
#[test]
fn a_counts_clause_is_said_only_above_zero() {
    let sum = |defaults: u64| {
        render(
            &florn_control::Notification::new(
                "market.sum-maximum",
                florn_control::Severity::Error,
                florn_control::Scope::file("s"),
                florn_control::Ends::Command,
            )
            .with("key", Value::Name("max-resting".into()))
            .with("found", Value::Count(20_100))
            .with("maximum", Value::Count(20_000))
            .with("defaults", Value::Count(defaults)),
        )
    };
    let whole = "Over all the market's sessions, max-resting comes to 20,100; \
                 at most 20,000 is allowed.";
    assert_eq!(sum(0), whole);
    assert_eq!(
        sum(1_201),
        format!("{whole} Summed values held at their default: 1,201.")
    );
}

#[test]
fn an_instant_is_said_with_the_word_tick_once() {
    // A Tick parameter is written "tick N" by itself: no sentence may say the word before it.
    for e in CATALOGUE {
        let mut n = Notification::new(e.name, e.severity, Scope::default(), Ends::Nothing);
        for (name, ty) in e.params {
            let v = match ty {
                ParamType::Tick => Value::Tick(12),
                ParamType::Instant => Value::Instant(At {
                    tick: 12,
                    microstep: 0,
                }),
                _ => continue,
            };
            n = n.with(name, v);
        }
        let text = render(&n);
        assert!(!text.contains("tick tick"), "{}: {text}", e.name);
    }
}
