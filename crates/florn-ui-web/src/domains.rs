//! The domains the application's Host holds (RFC 005 rule 32; RFC 008 rule 1), apart from the
//! worker so that a native test holds them too.
use florn_domain_circuit::{CircuitDomain, Limits as CircuitLimits};
use florn_domain_network::NetworkDomain;
use florn_host::Domains;

/// The domains of the application's Host, with the browser's maxima. The market is not among
/// them: the application holds it from the unit that gives it its views, and until then a market
/// scenario is `domain.unknown`, never loaded to do nothing.
pub fn domains() -> Domains {
    Domains::core()
        .with(NetworkDomain::new)
        .with(|| CircuitDomain::new(CircuitLimits::browser()))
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
