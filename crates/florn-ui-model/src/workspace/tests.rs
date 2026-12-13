use super::*;

fn domains(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| n.to_string()).collect()
}

#[test]
fn the_networks_workspace_stays_as_it_was() {
    for d in [&["core", "network"][..], &["core"], &[]] {
        let w = Workspace::of(&domains(d));
        assert_eq!(w.scenes, [SceneKind::Topology], "{d:?}");
        assert!(w.panels.is_empty(), "{d:?}");
        assert_eq!(w.drawn, Drawn::NONE);
        assert_eq!(w.reads, ["neighbour", "route", "peer"]);
    }
}

#[test]
fn a_scenario_that_declares_the_circuit_gets_the_schematic_and_the_plots() {
    let w = Workspace::of(&domains(&["core", "circuit"]));
    assert_eq!(w.scene(), SceneKind::Schematic);
    assert!(w.shows(PanelKind::Plots));
    assert_eq!(w.drawn, Drawn::CIRCUIT);
    assert!(
        w.reads.is_empty(),
        "its reports are series, not lines of the timeline"
    );
}

#[test]
fn a_scenario_of_both_keeps_the_topology_as_a_second_scene() {
    let w = Workspace::of(&domains(&["core", "network", "circuit"]));
    assert_eq!(w.scenes, [SceneKind::Schematic, SceneKind::Topology]);
}

#[test]
fn the_circuits_built_in_series_are_its_sensors_and_its_detector() {
    let names: Vec<&str> = Drawn::CIRCUIT.builtins.iter().map(|b| b.builtin).collect();
    assert_eq!(
        names,
        [
            "circuit/voltmeter",
            "circuit/ammeter",
            "circuit/dc-motor",
            "circuit/comparator"
        ]
    );
    assert_eq!(Drawn::CIRCUIT.kinds, [ValueKind::Real]);
    let channels: Vec<&str> = Drawn::CIRCUIT.channels.iter().map(|c| c.channel).collect();
    assert_eq!(channels, ["control"]);
}

#[test]
fn a_circuit_opens_as_fast_as_possible_and_a_network_at_the_pages_pace() {
    assert_eq!(Workspace::of(&domains(&["core", "circuit"])).pace, 0);
    assert_eq!(
        Workspace::of(&domains(&["core", "network", "circuit"])).pace,
        0,
        "a composed scenario has the circuit's tick"
    );
    assert_eq!(Workspace::of(&domains(&["core", "network"])).pace, 1_000);
    assert_eq!(Workspace::default().pace, 1_000);
}

#[test]
fn a_scenario_that_declares_the_market_gets_the_chart_the_ladder_and_the_table() {
    let w = Workspace::of(&domains(&["core", "market"]));
    assert_eq!(w.scene(), SceneKind::Market);
    assert_eq!(w.scenes, [SceneKind::Market, SceneKind::Topology]);
    assert!(w.shows(PanelKind::Ladder));
    assert!(w.shows(PanelKind::Profit));
    assert!(
        !w.shows(PanelKind::Plots),
        "bars are candles, not waveforms"
    );
    assert_eq!(w.drawn, Drawn::MARKET);
    assert!(
        w.reads.is_empty(),
        "the venue's reports are bars and trades, not lines of the timeline"
    );
    assert_eq!(w.pace, MARKET_PACE);
}

#[test]
fn the_markets_series_are_the_four_prices_the_volume_and_the_trades_of_a_bar() {
    let drawn: Vec<_> = Drawn::MARKET
        .builtins
        .iter()
        .map(|b| (b.builtin, b.channel, b.field, b.kind, b.index, b.offset))
        .collect();
    let venue = "market/venue";
    assert_eq!(
        drawn,
        [
            (venue, 2, "open", ValueKind::Signed, 6, 8),
            (venue, 2, "high", ValueKind::Signed, 7, 16),
            (venue, 2, "low", ValueKind::Signed, 8, 24),
            (venue, 2, "close", ValueKind::Signed, 9, 32),
            (venue, 2, "volume", ValueKind::Unsigned, 10, 40),
            (venue, 2, "trades", ValueKind::Unsigned, 11, 48),
        ]
    );
    assert_eq!(
        Drawn::MARKET.kinds,
        [ValueKind::Signed, ValueKind::Unsigned]
    );
    assert!(Drawn::MARKET.channels.is_empty(), "no guest draws a series");
}

#[test]
fn the_circuit_and_the_network_keep_their_workspaces_beside_the_market() {
    assert_eq!(
        Workspace::of(&domains(&["core", "circuit"])).drawn,
        Drawn::CIRCUIT
    );
    assert_eq!(
        Workspace::of(&domains(&["core", "network"])).drawn,
        Drawn::NONE
    );
}

#[test]
fn the_markets_two_views_switch_and_a_new_scenario_starts_on_the_chart() {
    let mut w = Workspace::of(&domains(&["core", "market"]));
    assert!(w.switchable());
    assert_eq!(w.scene(), SceneKind::Market);
    assert!(w.switch_scene());
    assert_eq!(w.scene(), SceneKind::Topology);
    assert!(w.switch_scene());
    assert_eq!(w.scene(), SceneKind::Market);
    // A workspace built for the next scenario is on the chart again.
    assert_eq!(
        Workspace::of(&domains(&["core", "market"])).scene(),
        SceneKind::Market
    );
}

#[test]
fn the_circuit_and_the_network_offer_no_second_view() {
    for d in [
        &["core", "circuit"][..],
        &["core", "circuit", "network"],
        &["core", "network"],
    ] {
        let mut w = Workspace::of(&domains(d));
        let first = w.scene();
        assert!(!w.switchable(), "{d:?}");
        assert!(!w.switch_scene(), "{d:?}");
        assert_eq!(w.scene(), first);
    }
}
