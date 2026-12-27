use super::*;

#[test]
fn entries_are_ordered_by_instant_and_filtered() {
    let mut t = Timeline::default();
    t.push_trace(
        0,
        &[
            TraceEntry::Handled {
                at: At {
                    tick: 5,
                    microstep: 0,
                },
                class: 2,
                origin: 1,
                seq: 1,
                target: 2,
                metered: 3,
                draws: 0,
                effects: 0,
                sends: Vec::new(),
                reports: Vec::new(),
            },
            TraceEntry::Fault {
                at: At {
                    tick: 7,
                    microstep: 0,
                },
                class: 1,
                origin: 3,
                seq: 1,
                actor: 3,
                code: "fault.budget".into(),
                parameter: 0,
                metered: 9,
            },
        ],
    );
    t.push_changes(
        &[ChangeSummary {
            at: 2,
            target: 100,
            payload: vec![("enabled".into(), "false".into())],
            kind: None,
        }],
        |_| true,
    );
    assert_eq!(t.entries[2].code, "link");
    assert_eq!(t.visible(), vec![2, 0, 1]);
    assert_eq!(t.entries[2].detail, "enabled=false");
    t.filter.actor = Some(2);
    assert_eq!(t.visible(), vec![0]);
    t.filter = Filter {
        kinds: vec![Kind::Fault],
        ..Filter::default()
    };
    assert_eq!(t.visible(), vec![1]);
    assert_eq!(t.entries[1].record, Some(1));
    t.clear_run();
    assert_eq!(t.entries.len(), 1);
}

#[test]
fn a_hidden_entry_is_a_code_and_the_pairs_of_its_detail_that_must_all_be_there() {
    let row = |code: &str, detail: &str| Entry {
        at: florn_control::At::default(),
        kind: Kind::Notice,
        class: 0,
        origin: 0,
        target: 0,
        code: code.into(),
        metered: 0,
        detail: detail.into(),
        params: Vec::new(),
        sends: Vec::new(),
        record: None,
        delivered: None,
    };
    let f = Filter {
        hide: vec![Hide {
            code: "x.y".into(),
            pairs: vec!["a=1".into(), "b=2".into()],
        }],
        ..Filter::default()
    };
    assert!(!f.admits(&row("x.y", "a=1 b=2")));
    assert!(!f.admits(&row("x.y", "b=2 c=3 a=1")));
    assert!(f.admits(&row("x.y", "a=1")), "one pair of two");
    assert!(f.admits(&row("x.z", "a=1 b=2")), "another code");
    assert!(f.admits(&row("x.y", "a=1 b=22")), "a pair is a whole word");
    assert!(
        Filter::default().admits(&row("x.y", "a=1 b=2")),
        "nothing hidden by default"
    );
}
