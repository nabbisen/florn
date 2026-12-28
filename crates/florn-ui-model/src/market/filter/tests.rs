use super::*;
use crate::timeline::{Entry, Timeline};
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
        params: Vec::new(),
        sends: Vec::new(),
        record: None,
        delivered: None,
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

/// A notice row as the timeline makes it from a notification: its code, and its parameters as
/// `key=value` pairs in the order the catalogue lists them.
fn notice(code: &str, detail: &str) -> Entry {
    Entry {
        code: code.into(),
        detail: detail.into(),
        params: Vec::new(),
        ..entry(Kind::Notice)
    }
}

const REJECTED: &str = "market.order-rejected";

#[test]
fn a_rejection_is_admitted_by_its_code() {
    let f = default_filter();
    for detail in [
        "actor=a client-id=3 request=order reason=halted",
        "actor=a client-id=0 request=unreadable reason=malformed",
        "actor=a client-id=4 request=order reason=position-limit",
        // A cancel refused for another reason than the order being gone is news.
        "actor=a client-id=5 request=cancel reason=halted",
    ] {
        assert!(f.admits(&notice(REJECTED, detail)), "{detail}");
    }
}

#[test]
fn a_cancel_of_an_order_that_is_gone_is_a_filter_away_with_the_orders() {
    // RFC 015 rule 14: unavoidable latency, not something that happened to the market.
    let gone = notice(
        REJECTED,
        "actor=a client-id=3 request=cancel reason=order-unknown",
    );
    assert!(!default_filter().admits(&gone));
    // Asking for the notices as a kind, with nothing hidden, shows it.
    let asked = Filter {
        kinds: vec![Kind::Notice],
        ..Filter::default()
    };
    assert!(asked.admits(&gone));
}

#[test]
fn only_that_code_and_that_pair_are_hidden() {
    let f = default_filter();
    // Another notice with the same words in its detail.
    assert!(f.admits(&notice(
        "market.throttled",
        "actor=a request=cancel reason=order-unknown"
    )));
    // A word that only contains a pair's value is not the pair.
    assert!(f.admits(&notice(
        REJECTED,
        "actor=a client-id=3 request=cancel reason=order-unknown-x"
    )));
    // Another warning of the market is shown as before.
    assert!(f.admits(&notice("market.agent-faulted", "actor=a cancelled=2")));
}

#[test]
fn the_persons_first_change_to_the_filter_shows_the_refused_cancels_too() {
    let refused = notice(REJECTED, "request=cancel reason=order-unknown");
    let changes: [fn(&mut Timeline); 2] =
        [|t| t.toggle_kind(Kind::Fault), |t| t.choose_actor(Some(0))];
    for change in changes {
        let mut t = Timeline {
            filter: default_filter(),
            ..Timeline::default()
        };
        assert!(!t.filter.admits(&refused), "left out by default");
        change(&mut t);
        assert!(t.filter.admits(&refused), "a filter away");
    }
    let mut t = Timeline {
        filter: default_filter(),
        ..Timeline::default()
    };
    t.toggle_kind(Kind::Activation);
    assert!(t.filter.kinds.contains(&Kind::Activation));
    assert!(
        t.filter.kinds.contains(&Kind::Notice),
        "the rest stays as shown"
    );
    t.toggle_kind(Kind::Activation);
    assert!(!t.filter.kinds.contains(&Kind::Activation));
}
