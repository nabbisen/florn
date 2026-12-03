//! A scheduled change that carries an intervention (RFC 015 finding C-1; RFC 004 rule 20 and section
//! 3.8; checklist B-61): `kind` names the intervention, the kind's domain reads it at load as a
//! request is read, and the change acts at the start of its tick by the path an intervention does.
//! A change without `kind` is the `link` or `source` intervention of its target's domain, and is the
//! same run and digest as the same change written with it.
use florn_admission::Admission;
use florn_conformance::circuit_scenarios::motor_loop;
use florn_conformance::host::{self, reports};
use florn_conformance::scenario::Scenario;
use florn_conformance::shipped;
use florn_conformance::test_domain::{self as td, CUT, END};
use florn_host::run::Seed;
use florn_host::{EndReason, HostError, Run};
use florn_kernel::Record;
use florn_model::manifest::{IDENTITY_SCHEDULED_CHANGES, hex_bytes};
use florn_model::{HostMaxima, Kind, Manifest};
use florn_platform::FixedPlatform;

/// The scenario's text with each `[[changes]]` table carrying `kind` straight after its `target`.
fn with_kind(text: &str, kind: &str) -> String {
    let mut out = String::new();
    let mut in_change = false;
    for line in text.lines() {
        out.push_str(line);
        out.push('\n');
        if line == "[[changes]]" {
            in_change = true;
        } else if in_change && line.starts_with("target = ") {
            out.push_str(&format!("kind = \"{kind}\"\n"));
            in_change = false;
        }
    }
    out
}

fn start_text(s: &Scenario, text: &str) -> Result<host::Host, HostError> {
    let manifest = Manifest::parse(text, &HostMaxima::native())
        .unwrap_or_else(|e| panic!("{:?}\n{text}", e.codes()));
    Run::new(
        host::engine(),
        Admission::default(),
        &mut FixedPlatform::default(),
        &host::domains(),
        manifest,
        &s.modules(),
        Seed::Given(s.seed),
        host::options(),
    )
}

fn run_text(s: &Scenario, text: &str) -> host::Host {
    let mut run = start_text(s, text).unwrap_or_else(|e| panic!("{e}\n{text}"));
    run.run_to_end();
    run
}

fn refused_codes(r: Result<host::Host, HostError>) -> Vec<String> {
    match r {
        Ok(_) => Vec::new(),
        Err(HostError::Domain(notes)) => notes.into_iter().map(|n| n.code).collect(),
        Err(other) => vec![other.to_string()],
    }
}

// ---------------------------------------------------------------------------------------------
// The 0.4 form and the form with `kind` are one run.
// ---------------------------------------------------------------------------------------------

#[test]
fn a_change_without_kind_and_with_it_give_one_digest_for_a_link() {
    let s = shipped::dv_triangle(100);
    let plain = s.text(&s.hashes());
    let kinded = with_kind(&plain, "link");
    assert_ne!(plain, kinded);
    let (a, b) = (run_text(&s, &plain), run_text(&s, &kinded));
    assert_eq!(a.chain_hex(), b.chain_hex());
    assert_eq!(a.records(), b.records());
}

#[test]
fn a_change_without_kind_and_with_it_give_one_digest_for_a_source() {
    let s = motor_loop();
    let plain = s.text(&s.hashes());
    assert!(
        plain.contains("world:circuit"),
        "the scenario has a change of the world"
    );
    let kinded = with_kind(&plain, "source");
    assert_ne!(plain, kinded);
    let (a, b) = (run_text(&s, &plain), run_text(&s, &kinded));
    assert_eq!(a.chain_hex(), b.chain_hex());
}

#[test]
fn a_change_without_kind_and_the_form_it_is_read_as_have_one_scenario_hash() {
    // "A 0.4 change without `kind` and the same change with it load to one digest" (RFC 015 section
    // 10): the link of a connection and the source of a world are hashed as the change that names
    // none, so the hash of a scenario of 0.4 does not move and writing the kind does not move it.
    for (s, kind) in [
        (shipped::dv_triangle(100), "link"),
        (motor_loop(), "source"),
    ] {
        let text = s.text(&s.hashes());
        let m = Manifest::parse(&text, &HostMaxima::native()).expect("loads");
        assert!(m.changes.iter().all(|c| c.kind.is_none()));
        let kinded =
            Manifest::parse(&with_kind(&text, kind), &HostMaxima::native()).expect("loads");
        assert!(
            kinded
                .changes
                .iter()
                .all(|c| c.kind.as_deref() == Some(kind))
        );
        assert_eq!(m.scenario_hash(), kinded.scenario_hash(), "{kind}");
    }
}

#[test]
fn any_other_kind_is_part_of_what_is_hashed() {
    let hash = |kind: &str, target: &str| {
        let text = kit(&change(40, target, kind, "enabled = false"), "");
        Manifest::parse(&text, &HostMaxima::native())
            .expect("loads")
            .scenario_hash()
    };
    assert_ne!(hash("node", "a1"), hash("signal", "a1"));
    assert_ne!(hash("cut", "w100"), hash("end", "w100"));
    // A `link` of a connection is the kind-less change; of anything else it is not.
    assert_ne!(hash("link", "a1"), hash("source", "a1"));
}

#[test]
fn a_change_that_carries_a_kind_and_an_empty_payload_would_do_nothing_and_is_refused() {
    // RFC 004 rule 20: a change that would do nothing is refused, `kind` or no `kind`.
    let s = shipped::dv_triangle(100);
    let text = s.text(&s.hashes());
    let name = Manifest::parse(&text, &HostMaxima::native())
        .expect("loads")
        .connections[0]
        .name
        .clone();
    let empty = format!(
        "{text}\n[[changes]]\nat = \"100ns\"\ntarget = \"{name}\"\nkind = \"link\"\n[changes.payload]\n"
    );
    assert_eq!(
        refused_codes(start_text(&s, &empty)),
        vec!["change.unsupported"]
    );
    let text = kit(&change(40, "w100", CUT, ""), "");
    assert_eq!(
        refused_codes(td::try_start(&text, host::options())),
        vec!["change.unsupported"]
    );
}

/// The codes and places of a scenario's refusals.
fn refusals(r: Result<host::Host, HostError>) -> Vec<(String, florn_control::Scope)> {
    match r {
        Ok(_) => Vec::new(),
        Err(HostError::Domain(notes)) => notes.into_iter().map(|n| (n.code, n.scope)).collect(),
        Err(other) => panic!("a domain refusal, not: {other}"),
    }
}

#[test]
fn one_mistake_gives_one_code_at_one_field_whatever_the_form() {
    // RFC 004 rule 20: one change written two ways is refused alike, and with the more specific
    // code where the domain's RFC names one. `control.invalid` is a request's, not a load's.
    let triangle = shipped::dv_triangle(100);
    let link = Manifest::parse(&triangle.text(&triangle.hashes()), &HostMaxima::native())
        .expect("loads")
        .connections[0]
        .name
        .clone();
    let motor = motor_loop();
    let setpoint = Manifest::parse(&motor.text(&motor.hashes()), &HostMaxima::native())
        .expect("loads")
        .actor(3)
        .expect("the set point")
        .name
        .clone();
    let named = |payload: &str| format!("actor = \"{setpoint}\"\n{payload}");
    let mistakes: [(&Scenario, &str, &str, String); 7] = [
        (&triangle, &link, "link", "speed = 3".into()),
        (&triangle, &link, "link", "enabled = 3".into()),
        (&triangle, &link, "link", String::new()),
        (
            &motor,
            "world:circuit",
            "source",
            named("bogus = \"1rad/s\""),
        ),
        (&motor, "world:circuit", "source", named("value = true")),
        (
            &motor,
            "world:circuit",
            "source",
            "actor = \"nobody\"\nvalue = \"1rad/s\"".into(),
        ),
        (&motor, "world:circuit", "source", String::new()),
    ];
    for (s, target, kind, payload) in mistakes {
        let change = |kind_line: String| {
            format!(
                "{}\n[[changes]]\nat = \"100ns\"\ntarget = \"{target}\"\n{kind_line}[changes.payload]\n{payload}\n",
                s.text(&s.hashes())
            )
        };
        let plain = refusals(start_text(s, &change(String::new())));
        let kinded = refusals(start_text(s, &change(format!("kind = \"{kind}\"\n"))));
        assert!(!plain.is_empty(), "{kind} {payload}");
        assert!(
            plain.iter().all(|(code, _)| code != "control.invalid"),
            "{plain:?}"
        );
        assert_eq!(plain, kinded, "{kind}: {payload}");
        if payload.is_empty() {
            let codes: Vec<&str> = plain.iter().map(|(code, _)| code.as_str()).collect();
            assert_eq!(codes, ["change.unsupported"], "{kind}: an empty payload");
        }
    }
}

#[test]
fn an_empty_request_would_do_nothing_and_is_refused_for_every_kind() {
    // RFC 004 rule 20: an input that does nothing is refused, as a change with no content is.
    let refused = |run: &mut host::Host, target: u32, kind: &str| {
        let content = florn_control::intervention_content(kind, &[]);
        let code = run
            .intervene_map(None, target, &content)
            .err()
            .map(|n| n.code);
        assert_eq!(code.as_deref(), Some("control.invalid"), "{kind}");
    };
    let triangle = shipped::dv_triangle(100);
    let mut run = start_text(&triangle, &triangle.text(&triangle.hashes())).expect("starts");
    refused(&mut run, 1001, "link");
    refused(&mut run, 2, "node");
    let motor = motor_loop();
    let mut run = start_text(&motor, &motor.text(&motor.hashes())).expect("starts");
    let world = Manifest::parse(&motor.text(&motor.hashes()), &HostMaxima::native())
        .expect("loads")
        .world_identity("circuit")
        .expect("the world");
    refused(&mut run, world, "source");
    refused(&mut run, 102, "signal");
    let mut run = td::try_start(&kit("", ""), host::options()).expect("starts");
    refused(&mut run, 100, CUT);
    refused(&mut run, 100, END);
}

// ---------------------------------------------------------------------------------------------
// A kind that is not a link or a source: acts at the start of its tick, by the intervention's path.
// ---------------------------------------------------------------------------------------------

fn kit(changes: &str, table: &str) -> String {
    td::text(
        "kinds",
        100,
        13,
        &format!(
            "{}{}{}{}{changes}\n[test]\n{table}\n",
            td::prober(1, 1),
            td::prober(2, 1),
            td::sink(3),
            td::wire(100, &[(1, 0), (2, 0), (3, 0)], "delay = \"1ns\"")
        ),
    )
}

fn change(at: u64, target: &str, kind: &str, payload: &str) -> String {
    format!(
        "\n[[changes]]\nat = \"{at}ns\"\ntarget = \"{target}\"\nkind = \"{kind}\"\n[changes.payload]\n{payload}\n"
    )
}

#[test]
fn a_change_of_another_kind_is_read_by_that_kinds_domain_and_acts_at_the_start_of_its_tick() {
    // `end` asks the domain to end the run: a kind that is neither a link nor a source.
    let text = kit(&change(40, "w100", END, "reason = \"actor-fault\""), "");
    let mut run = td::try_start(&text, host::options()).unwrap_or_else(|e| panic!("{e}"));
    run.run_to_end();
    assert_eq!(host::ended(&run), EndReason::ActorFault);
    // It is a change, not an intervention, in the trace: no intervention record, and the run ended
    // in the tick of the change.
    let records = run.records().unwrap();
    assert!(
        records
            .iter()
            .all(|r| !matches!(r, Record::Intervention { .. })),
        "no intervention was requested"
    );
    let last = records
        .iter()
        .filter_map(|r| match r {
            Record::Handled { key, .. } => Some(key.tick),
            _ => None,
        })
        .max()
        .unwrap();
    assert!(last <= 40, "{last}");
}

#[test]
fn a_kind_the_domains_do_not_have_is_refused_at_load_naming_the_field() {
    let text = kit(&change(40, "w100", "no-such-kind", "enabled = false"), "");
    let err = td::try_start(&text, host::options())
        .err()
        .expect("refused");
    let HostError::Domain(notes) = err else {
        panic!("a domain refusal")
    };
    assert_eq!(notes[0].code, "change.unsupported");
    assert_eq!(
        notes[0].scope,
        florn_control::Scope::field("changes[0].kind".to_string())
    );
}

#[test]
fn a_content_the_kind_refuses_is_refused_at_load_with_the_field_of_the_scenario() {
    // `cut` takes the attributes of a wire; `speed` is none of them.
    let text = kit(&change(40, "w100", CUT, "speed = 3"), "");
    let err = td::try_start(&text, host::options())
        .err()
        .expect("refused");
    let HostError::Domain(notes) = err else {
        panic!("a domain refusal")
    };
    assert_eq!(notes[0].code, "change.unsupported");
    assert_eq!(
        notes[0].scope,
        florn_control::Scope::field("changes[0].payload.speed".to_string())
    );
}

// ---------------------------------------------------------------------------------------------
// A `message` change.
// ---------------------------------------------------------------------------------------------

#[test]
fn a_message_change_delivers_its_bytes_to_the_port_at_the_start_of_its_tick() {
    let text = kit(
        &change(30, "a1", "message", "port = \"p0\"\npayload = \"c0ffee\""),
        "",
    );
    let mut run = td::try_start(&text, host::options()).unwrap_or_else(|e| panic!("{e}"));
    run.run_to_end();
    // The guest reports a frame it was handed on channel 1.
    let heard = reports(&run, 1, 1);
    assert!(
        heard
            .iter()
            .any(|(at, bytes)| at.tick == 30 && bytes.ends_with(&[0xc0, 0xff, 0xee])),
        "{heard:?}"
    );
    let key = run
        .records()
        .unwrap()
        .iter()
        .find_map(|r| match r {
            Record::Handled { key, target: 1, .. } if key.origin == IDENTITY_SCHEDULED_CHANGES => {
                Some(*key)
            }
            _ => None,
        })
        .expect("the change is a change in the trace");
    assert_eq!((key.tick, key.microstep), (30, 0));
}

#[test]
fn a_message_change_is_one_record_of_a_change_and_not_of_an_intervention() {
    let text = kit(
        &change(30, "a1", "message", "port = \"p0\"\npayload = \"00\""),
        "",
    );
    let mut run = td::try_start(&text, host::options()).unwrap_or_else(|e| panic!("{e}"));
    run.run_to_end();
    let from_interventions = run
        .records()
        .unwrap()
        .iter()
        .filter(|r| matches!(r, Record::Handled { key, .. } if key.origin == florn_model::manifest::IDENTITY_INTERVENTIONS))
        .count();
    assert_eq!(from_interventions, 0);
}

#[test]
fn a_message_change_is_refused_at_load_for_a_port_that_is_not_the_actors() {
    let text = kit(
        &change(30, "a1", "message", "port = \"nope\"\npayload = \"00\""),
        "",
    );
    let err = Manifest::parse(&text, &HostMaxima::native()).expect_err("refused");
    assert_eq!(err.codes(), vec!["reference.unresolved"]);
}

#[test]
fn a_message_change_must_have_a_port_and_a_payload_and_nothing_else() {
    for payload in [
        "payload = \"00\"",
        "port = \"p0\"",
        "port = \"p0\"\npayload = \"00\"\nextra = 1",
        "port = 0\npayload = \"00\"",
        "port = \"p0\"\npayload = 5",
    ] {
        let text = kit(&change(30, "a1", "message", payload), "");
        assert!(
            Manifest::parse(&text, &HostMaxima::native()).is_err(),
            "{payload}"
        );
    }
}

#[test]
fn the_payload_of_a_message_change_is_at_most_the_payload_maximum() {
    // The Host's maximum (RFC 003 rule 19) bounds the bytes, not the text: eight bytes are
    // sixteen digits. (The native maximum is beyond what a manifest of 4 MiB can hold in hex.)
    let host = HostMaxima {
        payload_bytes: 8,
        ..HostMaxima::native()
    };
    let load = |hex: &str| {
        let text = kit(
            &change(
                30,
                "a1",
                "message",
                &format!("port = \"p0\"\npayload = \"{hex}\""),
            ),
            "",
        );
        Manifest::parse(&text, &host)
    };
    assert!(load(&"ab".repeat(8)).is_ok(), "at the maximum");
    assert!(load("").is_ok(), "no bytes");
    let err = load(&"ab".repeat(9)).expect_err("beyond the maximum");
    assert_eq!(err.codes(), vec!["manifest.too-large"]);
    assert!(matches!(
        err.0[0].kind,
        Kind::ManifestTooLarge {
            what: "text-bytes",
            found: 9,
            maximum: 8
        }
    ));
    assert_eq!(
        err.0[0].field.as_deref(),
        Some("changes[0].payload.payload")
    );
}

#[test]
fn the_hexadecimal_reader_takes_pairs_of_digits_and_nothing_else() {
    assert_eq!(hex_bytes(""), Some(vec![]));
    assert_eq!(hex_bytes("00ff"), Some(vec![0, 255]));
    assert_eq!(hex_bytes("C0fFeE"), Some(vec![0xc0, 0xff, 0xee]));
    for bad in [
        "0", "abc", "0g", "0x00", " 00", "00 ", "0 0", "zz", "-1", "é0", "00\n",
    ] {
        assert_eq!(hex_bytes(bad), None, "{bad:?}");
    }
}

#[test]
fn a_message_change_to_a_builtin_is_refused_at_load_unless_its_domain_accepts_one() {
    let refused = |table: &str| {
        let text = kit(
            &change(30, "a3", "message", "port = \"p0\"\npayload = \"00\""),
            table,
        );
        refused_codes(td::try_start(&text, host::options()))
    };
    assert_eq!(refused(""), vec!["change.unsupported"]);
    assert!(refused("accept-message = true").is_empty());
}

#[test]
fn a_message_change_addressed_to_a_connection_is_refused_at_load() {
    let text = kit(
        &change(30, "w100", "message", "port = \"p0\"\npayload = \"00\""),
        "",
    );
    // The model cannot tell a connection from an actor by the kind: the Host refuses it.
    let codes = refused_codes(td::try_start(&text, host::options()));
    assert_eq!(codes, vec!["change.unsupported"]);
}

// ---------------------------------------------------------------------------------------------
// A kind placed for a later tick: the same run as the request.
// ---------------------------------------------------------------------------------------------

#[test]
fn an_intervention_for_a_later_tick_and_its_change_leave_the_actors_records_the_same() {
    // RFC 001 rule 34: a request for a later tick is placed there, at its start. Kept as a change
    // it is the same input at the same place, so no actor's record differs.
    let s = shipped::dv_triangle(100);
    let base = s.text(&s.hashes());
    // The scenario's own two changes at 1,000 and 2,000 are dropped for both runs, so that the
    // intervention and the change are the only difference.
    let without = base
        .split("\n[[changes]]")
        .enumerate()
        .map(|(i, part)| {
            if i == 0 {
                part.to_string()
            } else {
                // Keep what follows the table (the later connections), drop the change itself.
                let rest = part
                    .split_once("\n[[connections]]")
                    .map(|(_, r)| format!("\n[[connections]]{r}"));
                rest.unwrap_or_default()
            }
        })
        .collect::<String>();
    let kept = format!(
        "{without}\n[[changes]]\nat = \"1500ns\"\ntarget = \"c1001\"\nkind = \"link\"\n[changes.payload]\nenabled = false\n"
    );
    let name = Manifest::parse(&without, &HostMaxima::native())
        .expect("loads")
        .connections
        .iter()
        .find(|c| c.id == 1001)
        .map(|c| c.name.clone())
        .expect("the link");
    let kept = kept.replace("c1001", &name);
    let mut asked = start_text(&s, &without).unwrap_or_else(|e| panic!("{e}"));
    let content = florn_control::intervention_content(
        "link",
        &[("enabled".into(), florn_control::FieldValue::Boolean(false))],
    );
    asked
        .intervene_map(Some(1500), 1001, &content)
        .unwrap_or_else(|n| panic!("{}", n.code));
    asked.run_to_end();
    let changed = run_text(&s, &kept);
    for actor in [1, 2, 3] {
        assert_eq!(
            host::handled(&asked, actor)
                .into_iter()
                .map(|k| (k.tick, k.microstep, k.class))
                .collect::<Vec<_>>(),
            host::handled(&changed, actor)
                .into_iter()
                .map(|k| (k.tick, k.microstep, k.class))
                .collect::<Vec<_>>(),
            "actor {actor}"
        );
        assert_eq!(host::sends(&asked, actor), host::sends(&changed, actor));
    }
    // It is still a change and not an intervention in the trace: the digests differ.
    assert_ne!(asked.chain_hex(), changed.chain_hex());
}

#[test]
fn a_change_that_carries_a_kind_may_not_use_the_keys_the_host_frames_it_with() {
    for key in ["kind = \"x\"", "target = 3"] {
        let text = kit(
            &change(40, "w100", CUT, &format!("enabled = false\n{key}")),
            "",
        );
        let err = Manifest::parse(&text, &HostMaxima::native()).expect_err(key);
        assert_eq!(err.codes(), vec!["manifest.unknown-key"], "{key}");
    }
}
