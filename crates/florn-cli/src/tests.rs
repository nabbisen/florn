use super::*;

/// RFC 005 rule 31, RFC 012 finding F-7: the runner's exit code follows the end reason, whatever
/// the reason is. Every value of the closed set `end-reason` but `end-reached` is a fault ending
/// (exit code 3), with `--to` or without; the two a domain can give among them.
#[test]
fn every_end_reason_but_the_end_is_a_fault_ending() {
    let reasons = florn_control::catalogue::enumeration("end-reason").expect("the set");
    assert!(reasons.contains(&"non-convergence") && reasons.contains(&"actor-fault"));
    for reason in reasons {
        for to_given in [false, true] {
            assert_eq!(
                ends_as_fault(Some(reason), to_given),
                reason != &"end-reached",
                "{reason} (--to {to_given})"
            );
        }
    }
}

#[test]
fn a_run_with_no_reason_is_judged_by_whether_it_was_asked_to_stop_early() {
    assert!(!ends_as_fault(None, true), "stopped by --to, no reason yet");
    assert!(
        ends_as_fault(None, false),
        "asked for to its end, and has none"
    );
}

#[test]
fn a_replay_prints_its_word_and_exits_as_rfc_013_rule_20_says() {
    // `matched` and `within-tolerance` are 0, `needs-payloads` is 1, `diverged` is 2; the first
    // record that differs is said in place of `replay.diverged` and is `diverged` too.
    for (codes, expected) in [
        (vec!["replay.matched"], Some(("matched", 0))),
        (
            vec!["replay.within-tolerance"],
            Some(("within-tolerance", 0)),
        ),
        (vec!["replay.exempt-only"], Some(("within-tolerance", 0))),
        (vec!["replay.diverged"], Some(("diverged", 2))),
        (vec!["replay.value-differs"], Some(("diverged", 2))),
        (vec!["replay.record-differs"], Some(("diverged", 2))),
        (vec!["replay.needs-payloads"], Some(("needs-payloads", 1))),
        (vec!["run.ended", "replay.matched"], Some(("matched", 0))),
        (vec!["run.ended"], None),
        (vec![], None),
    ] {
        assert_eq!(replay_result(&codes), expected, "{codes:?}");
    }
}

/// The runner holds the market (PR-69; it was `domain.unknown` until the market traded): a
/// shipped market scenario loads, runs to its end and gives records, as the kit's does.
#[test]
fn a_market_scenario_loads_and_runs_to_its_end() {
    let scenario = include_bytes!("../../../scenarios/market-quiet.toml");
    let args = parse_args(&["run".into(), "market-quiet.toml".into()]).expect("arguments");
    let mut c = controller(&args).expect("a Host");
    let (_, error) = send(
        &mut c,
        Message::Command(Command::LoadScenario {
            bytes: scenario.to_vec(),
        }),
    );
    assert!(!error, "the market scenario loads");
    let (_, error) = send(
        &mut c,
        Message::Command(Command::NewRun {
            seed: SeedChoice::Given(1),
            residency: florn_control::Residency::Resident,
        }),
    );
    assert!(!error, "the run starts");
    run_to_end(&mut c).expect("the run completes");
    let state = print_state(&mut c).expect("the state");
    assert_eq!(state.ended.as_deref(), Some("end-reached"));
    assert!(state.records > 0, "{} records", state.records);
}
