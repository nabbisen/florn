use super::*;
use crate::timeline::Entry;
use florn_control::At;

fn entry(kind: Kind) -> Entry {
    Entry {
        at: At {
            tick: 5,
            microstep: 0,
        },
        kind,
        class: 0,
        origin: 0,
        target: 0,
        code: String::new(),
        metered: 0,
        detail: String::new(),
        sends: Vec::new(),
        record: None,
    }
}

#[test]
fn the_default_shows_what_happened_to_the_market() {
    let f = default_filter();
    for kind in DEFAULT_KINDS {
        assert!(f.admits(&entry(kind)), "{kind:?}");
    }
}

#[test]
fn the_orders_and_the_venues_reports_are_a_filter_away() {
    let f = default_filter();
    for kind in ON_REQUEST {
        assert!(!f.admits(&entry(kind)), "{kind:?}");
    }
    // Asking for them is the timeline's own filter, as for any domain.
    let asked = Filter {
        kinds: ON_REQUEST.to_vec(),
        ..Filter::default()
    };
    assert!(asked.admits(&entry(Kind::Activation)));
}

#[test]
fn every_kind_of_the_timeline_is_either_shown_by_default_or_a_filter_away() {
    let all = [
        Kind::Activation,
        Kind::Fault,
        Kind::Intervention,
        Kind::Change,
        Kind::Event,
        Kind::Report,
        Kind::Notice,
    ];
    for k in all {
        assert!(
            DEFAULT_KINDS.contains(&k) != ON_REQUEST.contains(&k),
            "{k:?} is in one list and not both"
        );
    }
}
