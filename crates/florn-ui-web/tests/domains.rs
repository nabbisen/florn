//! The application's Host does not hold the market yet, so it refuses a market scenario: it
//! never loads one that would do nothing (RFC 015 rule 1; RFC 008 rule 1).
use florn_model::{HostMaxima, Manifest};

const MARKET: &str = r#"florn = 1
name = "m"
domains = ["core", "market"]

[time]
tick = "1ns"
end = "10ns"

[order]
tie = "by-seed"

[seed]
root = 1
"#;

#[test]
fn a_market_scenario_is_domain_unknown() {
    let manifest = Manifest::parse(MARKET, &HostMaxima::native()).expect("a manifest");
    let refused = florn_ui_web::domains::domains()
        .instantiate(&manifest)
        .err()
        .expect("refused");
    assert_eq!(refused.code, "domain.unknown");
}
