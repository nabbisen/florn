//! The market's two intervention kinds, `trading` and `model-price` (RFC 015 rule 16; RFC 016
//! rule 9): what each refuses, as a request and as a scheduled change, and what the model price
//! does. Written before the code.

mod market_kit;

use florn_conformance::host;
use florn_host::{Advance, HostError};
use market_kit::*;

fn quiet(flow: bool) -> Market {
    let mut m = market(vec![agent("a", 5, "")]);
    m.flow = flow;
    // A flow whose first timer is past the end of the run: these cases are about the price, not
    // about what a flow does with it (`market_flow`).
    m.flow_config = "mean-gap = \"5000ns\"\n".to_string();
    m
}

/// Each request: its target, kind, key and value, and the code and the field of its refusal.
#[test]
fn a_request_the_market_would_not_apply_is_refused() {
    let invalid = |field: &str| {
        (
            "control.invalid".to_string(),
            pairs(&[
                ("command", "intervene"),
                ("reason", "Enum(\"wrong-type\")"),
                ("field", field),
            ]),
        )
    };
    let key_type = (
        "market.key-type".to_string(),
        pairs(&[("key", "state"), ("expected", "halted or open")]),
    );
    let cases = [
        (
            false,
            WORLD,
            "trading",
            "speed",
            "x",
            invalid("content.speed"),
        ),
        (false, WORLD, "trading", "state", "closed", key_type),
        (false, 100, "trading", "state", "halted", invalid("target")),
        (
            false,
            VENUE,
            "trading",
            "state",
            "halted",
            invalid("target"),
        ),
        (
            false,
            WORLD,
            "model-price",
            "price",
            "101.00CR",
            invalid("kind"),
        ),
        (
            true,
            WORLD,
            "model-price",
            "cost",
            "101.00CR",
            invalid("content.cost"),
        ),
        (
            true,
            WORLD,
            "model-price",
            "price",
            "2000.00CR",
            (
                "market.price-bounds".to_string(),
                pairs(&[
                    ("field", "content.price"),
                    ("value", "Quantity(\"2000.00\", \"CR\")"),
                    ("minimum", "Quantity(\"0.01\", \"CR\")"),
                    ("maximum", "Quantity(\"1000.00\", \"CR\")"),
                ]),
            ),
        ),
    ];
    for (flow, target, kind, key, value, want) in cases {
        let mut run = quiet(flow).start();
        let got = run
            .intervene_map(None, target, &content(kind, key, value))
            .expect_err(value);
        assert_eq!(coded(&got), want, "{kind} {key} {value} to {target}");
    }
}

/// A scheduled change is refused at load, naming its field (RFC 004 rule 20).
#[test]
fn a_scheduled_change_is_refused_with_the_same_codes() {
    let refused = |flow, changes: String| {
        let mut m = quiet(flow);
        m.changes = changes;
        match host::try_start(&m.scenario(), host::options()) {
            Err(HostError::Domain(list)) => list.iter().map(coded).collect::<Vec<_>>(),
            Ok(_) => Vec::new(),
            Err(other) => panic!("{other}"),
        }
    };
    let codes = |list: Vec<(String, Vec<(String, String)>)>| {
        list.into_iter().map(|(c, _)| c).collect::<Vec<_>>()
    };
    assert_eq!(
        codes(refused(false, change(5, "trading", "speed", "x"))),
        ["change.unsupported"]
    );
    assert_eq!(
        codes(refused(false, change(5, "trading", "state", "closed"))),
        ["market.key-type"]
    );
    assert_eq!(
        codes(refused(
            false,
            change(5, "model-price", "price", "101.00CR")
        )),
        ["change.unsupported"]
    );
    let session = change(5, "trading", "state", "halted").replace("world:market", "a");
    assert_eq!(codes(refused(false, session)), ["change.unsupported"]);
    let outside = refused(true, change(5, "model-price", "price", "0CR"));
    assert_eq!(outside[0].0, "market.price-bounds");
    assert_eq!(
        outside[0].1[0],
        ("field".to_string(), "changes[0].payload.price".to_string())
    );
    assert_eq!(codes(outside), ["market.price-bounds"]);
}

/// The model price is set at its instant, and is the world's to say, not the venue's.
#[test]
fn the_model_price_is_set_by_a_shock_and_by_a_request() {
    let mut m = quiet(true);
    m.changes = change(50, "model-price", "price", "101.00CR");
    let mut run = m.start();
    run.advance(Advance::ToTick(50));
    assert_eq!(field(&run, WORLD, "model-price"), "100.00 CR");
    run.advance(Advance::ToTick(51));
    assert_eq!(field(&run, WORLD, "model-price"), "101.00 CR");
    run.intervene_map(None, WORLD, &content("model-price", "price", "99.50CR"))
        .expect("a price");
    run.run_to_end();
    assert_eq!(field(&run, WORLD, "model-price"), "99.50 CR");
    // It is not public: the agent was told the instrument and nothing else.
    assert_eq!(told(&run, 2), [(5, welcome())]);
    assert!(inspect(&run, VENUE).iter().all(|(n, _)| n != "model-price"));
}
