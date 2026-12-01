//! A scheduled change is applied or refused, never ignored (RFC 004 rule 20, amended for release
//! 0.4.1; checklist B-57). Each case that used to be accepted and do nothing is refused at
//! validation with `change.unsupported` naming its field; a bad value keeps the domain's own
//! code, and a key the circuit names keeps the circuit's (RFC 012 rule 15).
use florn_conformance::shipped;
use florn_control::Value;
use florn_domain_circuit::{CircuitDomain, Limits};
use florn_domain_network::NetworkDomain;
use florn_host::domain::{self, Domain};
use florn_model::{HostMaxima, Manifest};

fn domains() -> Vec<Box<dyn Domain>> {
    vec![
        Box::new(NetworkDomain::new()),
        Box::new(CircuitDomain::new(Limits::native())),
    ]
}

/// The shipped scenario's text with `extra` appended: more `[[changes]]`.
fn with(scenario: &str, extra: &str) -> Vec<(String, String)> {
    let path = shipped::directory().join(format!("{scenario}.toml"));
    let mut text = std::fs::read_to_string(&path).unwrap();
    text.push_str(extra);
    let manifest = Manifest::parse(&text, &HostMaxima::native())
        .unwrap_or_else(|e| panic!("{scenario}: {:?}", e.codes()));
    domain::validate(&domains(), &manifest)
        .into_iter()
        .map(|n| (n.code, n.scope.field.unwrap_or_default()))
        .collect()
}

fn target_of(scenario: &str, extra: &str) -> String {
    let path = shipped::directory().join(format!("{scenario}.toml"));
    let mut text = std::fs::read_to_string(&path).unwrap();
    text.push_str(extra);
    let manifest = Manifest::parse(&text, &HostMaxima::native()).unwrap();
    let notes = domain::validate(&domains(), &manifest);
    let n = notes
        .iter()
        .find(|n| n.code == "change.unsupported")
        .expect("a refusal");
    match n.params.iter().find(|(k, _)| k == "target") {
        Some((_, Value::Name(t))) => t.clone(),
        other => panic!("the target: {other:?}"),
    }
}

fn refusal(code: &str, field: &str) -> Vec<(String, String)> {
    vec![(code.to_string(), field.to_string())]
}

#[test]
fn a_shipped_scenario_with_its_own_changes_is_not_refused() {
    for name in ["net-link-down", "rc-step", "motor-loop", "diode-clip"] {
        assert_eq!(with(name, ""), vec![], "{name}");
    }
}

#[test]
fn a_change_addressed_to_an_actor_is_refused_at_its_target() {
    let extra = "\n[[changes]]\nat = \"400ns\"\ntarget = \"a1\"\n[changes.payload]\nup = false\n";
    assert_eq!(
        with("net-link-down", extra),
        refusal("change.unsupported", "changes[2].target")
    );
    assert_eq!(target_of("net-link-down", extra), "a1");
}

#[test]
fn a_change_addressed_to_a_connection_no_domain_owns_is_refused_at_its_target() {
    let extra =
        "\n[[changes]]\nat = \"20ns\"\ntarget = \"c0\"\n[changes.payload]\nenabled = false\n";
    assert_eq!(
        with("echo-pair", extra),
        refusal("change.unsupported", "changes[0].target")
    );
    assert_eq!(target_of("echo-pair", extra), "c0");
}

#[test]
fn a_link_change_with_a_key_rule_9_does_not_name_is_refused_at_the_key() {
    let extra = "\n[[changes]]\nat = \"400ns\"\ntarget = \"c0\"\n[changes.payload]\ncolour = 1\n";
    assert_eq!(
        with("net-link-down", extra),
        refusal("change.unsupported", "changes[2].payload.colour")
    );
    assert_eq!(target_of("net-link-down", extra), "c0");
}

#[test]
fn a_link_change_with_a_bad_value_keeps_the_domains_own_code() {
    let extra = "\n[[changes]]\nat = \"400ns\"\ntarget = \"c0\"\n[changes.payload]\nmtu = 0\n";
    assert_eq!(
        with("net-link-down", extra),
        refusal("network.attr-type", "changes[2].payload.mtu")
    );
}

#[test]
fn a_link_change_with_nothing_in_it_and_a_change_to_the_network_s_world_are_refused() {
    let empty = "\n[[changes]]\nat = \"400ns\"\ntarget = \"c0\"\n[changes.payload]\n";
    assert_eq!(
        with("net-link-down", empty),
        refusal("change.unsupported", "changes[2].payload")
    );
    let world = "\n[[changes]]\nat = \"400ns\"\ntarget = \"world:network\"\n[changes.payload]\nenabled = false\n";
    assert_eq!(
        with("net-link-down", world),
        refusal("change.unsupported", "changes[2].target")
    );
    assert_eq!(target_of("net-link-down", world), "world:network");
}

#[test]
fn a_change_to_a_circuit_connection_is_refused_at_its_target() {
    let extra = "\n[[changes]]\nat = \"3ms\"\ntarget = \"in\"\n[changes.payload]\nv = \"1V\"\n";
    assert_eq!(
        with("rc-step", extra),
        refusal("change.unsupported", "changes[1].target")
    );
    assert_eq!(target_of("rc-step", extra), "in");
}

#[test]
fn a_circuit_world_change_with_a_key_its_actor_does_not_set_is_refused_at_the_key() {
    // RFC 012 rule 15 names the code of this case: `circuit.param-unknown`.
    let extra = "\n[[changes]]\nat = \"3ms\"\ntarget = \"world:circuit\"\n[changes.payload]\nactor = 1\nv = \"1V\"\nzz = 1\n";
    assert_eq!(
        with("rc-step", extra),
        refusal("circuit.param-unknown", "changes[1].payload.zz")
    );
    let wrong_key = "\n[[changes]]\nat = \"3ms\"\ntarget = \"world:circuit\"\n[changes.payload]\nactor = 1\ni = \"1A\"\n";
    assert_eq!(
        with("rc-step", wrong_key),
        refusal("circuit.param-unknown", "changes[1].payload.i")
    );
}
