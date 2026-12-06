//! The application's Host holds the market (PR-69): a market scenario is admitted by it, as by
//! the runner's. Its views come with PR-71 and PR-72; before PR-69 it refused one with
//! `domain.unknown`, so as never to load a scenario that does nothing (RFC 015 rule 1; RFC 008
//! rule 1), and now the market trades.
use florn_model::{HostMaxima, Manifest};

/// The shipped scenario with a venue and a flow: the market's own table is read too.
const MARKET: &str = include_str!("../../../scenarios/market-quiet.toml");

#[test]
fn a_market_scenario_is_admitted() {
    let manifest = Manifest::parse(MARKET, &HostMaxima::native()).expect("a manifest");
    let domains = florn_ui_web::domains::domains()
        .instantiate(&manifest)
        .unwrap_or_else(|e| panic!("refused: {}", e.code));
    drop(domains);
}
