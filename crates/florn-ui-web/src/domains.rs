//! The domains the application's Host holds (RFC 005 rule 32; RFC 008 rule 1), apart from the
//! worker so that a native test holds them too.
use florn_domain_circuit::{CircuitDomain, Limits as CircuitLimits};
use florn_domain_market::MarketDomain;
use florn_domain_network::NetworkDomain;
use florn_host::Domains;

/// The domains of the application's Host, with the browser's maxima. The market is among them
/// from PR-69: it trades, checkpoints and restores, so no scenario is loaded to do nothing; its
/// views in the application come with PR-71 and PR-72, and the lab list names no market lab
/// until PR-73.
pub fn domains() -> Domains {
    Domains::core()
        .with(NetworkDomain::new)
        .with(|| CircuitDomain::new(CircuitLimits::browser()))
        .with_others(MarketDomain::new)
        .with_composed(
            florn_domain_circuit::CPS_WORLD,
            &[
                (florn_domain_network::NAME, florn_domain_network::WORLD),
                (
                    florn_domain_circuit::NAME,
                    florn_domain_circuit::controllers::WORLD,
                ),
            ],
        )
}
