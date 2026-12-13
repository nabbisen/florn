//! The market's validation (RFC 015 rules 1 to 7, 9, 10 and 19; PR-64): each code from a
//! scenario built for it, each end of every range one beyond and one within, and the money cases
//! of RFC 015 section 10. The codes of an agent's module are in `market_contract.rs`; the
//! instant's bound is not here yet.
use std::collections::BTreeMap;

use florn_conformance::host;
use florn_control::{Notification, Severity, Value};
use florn_host::domain::Domain;
use florn_host::{FaultPolicy, domain};
use florn_model::{HostMaxima, Manifest};

/// A venue and one flow on one session; each test changes what it is about.
#[derive(Clone)]
struct Deck {
    domains: &'static str,
    tie: &'static str,
    end: &'static str,
    market: String,
    instrument: String,
    session: String,
    flow: String,
    more: String,
}

const INSTRUMENT: &str = r#"
id = 1
name = "ACME"
currency = "CR"
price-step = "0.01CR"
min-price = "0.01CR"
max-price = "1000.00CR"
model-price = "100.00CR"
"#;

fn deck() -> Deck {
    Deck {
        domains: r#"["core", "market"]"#,
        tie: "by-seed",
        end: "10000ns",
        market: "bar-span = \"100ns\"".into(),
        instrument: INSTRUMENT.into(),
        session: "latency = \"5ns\"".into(),
        flow: "mean-gap = \"10ns\"".into(),
        more: String::new(),
    }
}

impl Deck {
    /// The instrument with the line of `key` replaced; an empty value removes it.
    fn instrument(mut self, key: &str, value: &str) -> Self {
        let line = |l: &&str| l.split(" = ").next() == Some(key);
        let mut lines: Vec<String> = self
            .instrument
            .lines()
            .filter(|l| !line(l))
            .map(str::to_string)
            .collect();
        if !value.is_empty() {
            lines.push(format!("{key} = {value}"));
        }
        self.instrument = lines.join("\n");
        self
    }
    fn market(mut self, table: &str) -> Self {
        self.market = table.into();
        self
    }
    fn session(mut self, attrs: &str) -> Self {
        self.session = attrs.into();
        self
    }
    fn flow(mut self, config: &str) -> Self {
        self.flow = config.into();
        self
    }
    fn more(mut self, text: &str) -> Self {
        self.more.push_str(text);
        self
    }

    fn text(&self) -> String {
        format!(
            r#"florn = 1
name = "m"
domains = {domains}

[time]
tick = "1ns"
end = "{end}"

[order]
tie = "{tie}"

[seed]
root = 1

[market]
{market}

[[market.instruments]]
{instrument}

[[actors]]
id = 1
name = "venue"
kind = "builtin"
builtin = "market/venue"
ports = [{{ id = 0, name = "s1", type = "market/session" }}]

[[actors]]
id = 2
name = "noise"
kind = "builtin"
builtin = "market/flow"
ports = [{{ id = 0, name = "s", type = "market/session" }}]
[actors.config]
{flow}

[[connections]]
id = 100
name = "s1"
type = "market/session"
ports = ["venue.s1", "noise.s"]
[connections.attrs]
{session}
{more}
"#,
            domains = self.domains,
            end = self.end,
            tie = self.tie,
            market = self.market,
            instrument = self.instrument,
            flow = self.flow,
            session = self.session,
            more = self.more,
        )
    }

    fn manifest(&self) -> Manifest {
        let text = self.text();
        Manifest::parse(&text, &HostMaxima::native())
            .unwrap_or_else(|e| panic!("{:?}\n{text}", e.codes()))
    }

    fn notes(&self) -> Vec<Notification> {
        let manifest = self.manifest();
        let domains = host::domains().instantiate(&manifest).expect("the domains");
        domain::validate(&domains, &manifest)
    }

    fn codes(&self) -> Vec<String> {
        self.notes().into_iter().map(|n| n.code).collect()
    }

    /// The one note there is, which has this code: its parameters as text.
    #[track_caller]
    fn only(&self, code: &str) -> BTreeMap<String, String> {
        let notes = self.notes();
        let codes: Vec<&str> = notes.iter().map(|n| n.code.as_str()).collect();
        assert_eq!(codes, [code], "{}", self.text());
        notes[0].check().unwrap_or_else(|e| panic!("{code}: {e:?}"));
        params(&notes[0])
    }

    #[track_caller]
    fn accepted(&self) {
        assert_eq!(self.codes(), [] as [&str; 0], "{}", self.text());
    }
}

fn params(n: &Notification) -> BTreeMap<String, String> {
    n.params
        .iter()
        .map(|(k, v)| {
            let text = match v {
                Value::Name(s) | Value::Text(s) | Value::Enum(s) | Value::Code(s) => s.clone(),
                Value::Count(c) => c.to_string(),
                Value::Identity(i) => i.to_string(),
                Value::Quantity(number, unit) => format!("{number} {unit}"),
                other => format!("{other:?}"),
            };
            (k.clone(), text)
        })
        .collect()
}

#[track_caller]
fn says(found: &BTreeMap<String, String>, want: &[(&str, &str)]) {
    for (k, v) in want {
        assert_eq!(
            found.get(*k).map(String::as_str),
            Some(*v),
            "{k}: {found:?}"
        );
    }
}

#[test]
fn a_venue_and_a_flow_are_accepted_and_composed() {
    let deck = deck();
    deck.accepted();
    let manifest = deck.manifest();
    let mut market = florn_domain_market::MarketDomain::new(Vec::new());
    market.compose(&manifest, 1);
    let config = market.config().expect("composed");
    let instrument = config.instrument().expect("an instrument");
    assert_eq!(
        (
            instrument.min_price,
            instrument.max_price,
            instrument.model_price
        ),
        (1, 100_000, Some(10_000))
    );
    assert_eq!(instrument.price_step.number(10_050), "100.50");
    assert_eq!(config.bar_span(), 100);
    assert_eq!(market.faulted_policy(), FaultPolicy::Drop);
    let (_, limits) = config.sessions()[0];
    assert_eq!(
        (limits.latency, limits.max_order, limits.max_position),
        (5, 100, 1_000)
    );
    assert_eq!((limits.max_resting, limits.max_in_flight), (100, 16));
    let (_, flow) = config.flows()[0];
    assert_eq!(
        (flow.mean_gap, flow.max_offset, flow.max_size),
        (10, 10, 10)
    );
    assert_eq!((flow.market_orders_per_thousand, flow.max_walk), (100, 0));
    assert_eq!(
        market.classes(),
        [(9, "arrival"), (10, "report"), (11, "notice")]
    );
}

#[test]
fn the_faulted_policy_is_the_tables() {
    let manifest = deck()
        .market("bar-span = \"100ns\"\nfaulted-policy = \"stop-run\"")
        .manifest();
    let mut market = florn_domain_market::MarketDomain::new(Vec::new());
    market.compose(&manifest, 1);
    assert_eq!(market.faulted_policy(), FaultPolicy::StopRun);
}

#[test]
fn a_market_scenario_starts_and_reaches_its_end() {
    let mut run = florn_host::Run::new(
        host::engine(),
        host::admission(),
        &mut florn_platform::FixedPlatform::default(),
        &host::domains(),
        deck().manifest(),
        &BTreeMap::new(),
        florn_host::Seed::Given(1),
        host::options(),
    )
    .unwrap_or_else(|e| panic!("{e:?}"));
    run.run_to_end();
    assert_eq!(run.ended(), Some(florn_host::EndReason::EndReached));
}

#[test]
fn the_tables_keys_are_checked() {
    let p = deck()
        .market("bar-span = \"100ns\"\nfee = 1")
        .only("market.key-unknown");
    says(&p, &[("key", "fee")]);
    assert!(p["expected"].contains("faulted-policy"), "{p:?}");
    let p = deck()
        .instrument("lot-size", "1")
        .only("market.key-unknown");
    says(&p, &[("key", "lot-size")]);
    for bad in ["\"halt\"", "1"] {
        let p = deck()
            .market(&format!("bar-span = \"100ns\"\nfaulted-policy = {bad}"))
            .only("market.key-type");
        says(
            &p,
            &[("key", "faulted-policy"), ("expected", "drop or stop-run")],
        );
    }
    for key in [
        "id",
        "name",
        "currency",
        "price-step",
        "min-price",
        "max-price",
    ] {
        let p = deck().instrument(key, "").only("market.key-missing");
        says(&p, &[("key", key)]);
    }
    for (key, bad) in [
        ("id", "\"1\""),
        ("name", "\"acme\""),
        ("name", "\"A2345678901234567\""),
        ("name", "\"\""),
        ("currency", "\"cr\""),
        ("currency", "\"CREDITSXX\""),
    ] {
        let found = deck().instrument(key, bad).codes();
        assert_eq!(found, ["market.key-type"], "{key} = {bad}");
    }
    deck().instrument("name", "\"A-34567890123456\"").accepted();
    for bad in ["100", "\"much\""] {
        let p = deck().instrument("min-price", bad).only("manifest.type");
        says(&p, &[("expected", "quantity")]);
    }
}

#[test]
fn one_instrument_and_no_other_number() {
    let none = deck()
        .text()
        .replace("[[market.instruments]]", "[market.other]");
    assert!(none.contains("[market.other]"));
    let mut deck_two = deck();
    deck_two.instrument = format!("{INSTRUMENT}\n[[market.instruments]]\n{INSTRUMENT}");
    let p = deck_two.only("market.instrument-count");
    says(&p, &[("found", "2"), ("maximum", "1")]);
    let mut deck_none = deck();
    deck_none.market = "bar-span = \"100ns\"\ninstruments = []".into();
    deck_none.instrument = String::new();
    let text = deck_none.text().replace("[[market.instruments]]\n", "");
    let manifest = Manifest::parse(&text, &HostMaxima::native()).expect("parses");
    let domains = host::domains().instantiate(&manifest).expect("the domains");
    let notes = domain::validate(&domains, &manifest);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert_eq!(notes[0].code, "market.instrument-count");
    says(&params(&notes[0]), &[("found", "0")]);
    let text = text.replace("instruments = []", "instruments = 1");
    let manifest = Manifest::parse(&text, &HostMaxima::native()).expect("parses");
    let notes = domain::validate(
        &host::domains().instantiate(&manifest).expect("the domains"),
        &manifest,
    );
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert_eq!(notes[0].code, "market.key-type");
}

#[test]
fn the_ids_and_the_bar_spans_ranges() {
    deck().instrument("id", "1").accepted();
    deck().instrument("id", "4294967295").accepted();
    for bad in ["0", "4294967296"] {
        let p = deck().instrument("id", bad).only("market.key-range");
        says(
            &p,
            &[("found", bad), ("minimum", "1"), ("maximum", "4294967295")],
        );
    }
    deck().market("bar-span = \"1ns\"").accepted();
    deck().market("bar-span = \"9999ns\"").accepted();
    for bad in ["0ns", "10000ns", "-1ns", "1000000000000000000000s"] {
        let p = deck()
            .market(&format!("bar-span = \"{bad}\""))
            .only("market.key-range");
        says(
            &p,
            &[
                ("key", "bar-span"),
                ("found", bad),
                ("minimum", "1ns"),
                ("maximum", "9999ns"),
            ],
        );
    }
    for bad in ["\"1.5ns\"", "\"1m2\"", "5"] {
        let found = deck().market(&format!("bar-span = {bad}")).codes();
        assert_eq!(found, ["market.key-type"], "{bad}");
    }
}

/// A value the author never wrote is said to be the default, so that nobody looks for it.
#[test]
fn a_refused_default_says_that_it_is_the_default() {
    // The default of one second is held to the range: this run ends within it.
    let p = deck().market("").only("market.key-range");
    says(
        &p,
        &[
            ("key", "bar-span"),
            ("found", "1s"),
            ("source", "the-default"),
        ],
    );
    let p = deck().market("bar-span = \"1s\"").only("market.key-range");
    says(&p, &[("found", "1s"), ("source", "as-written")]);
    let mut long = deck().market("");
    long.end = "2s";
    long.accepted();
    // The largest size is the session's largest order, its default held to it too.
    let small = || deck().session("latency = \"5ns\"\nmax-order = 5");
    let p = small().only("market.param-range");
    says(
        &p,
        &[
            ("key", "max-size"),
            ("found", "10"),
            ("source", "the-default"),
            ("maximum", "5"),
        ],
    );
    let p = small()
        .flow("mean-gap = \"10ns\"\nmax-size = 10")
        .only("market.param-range");
    says(&p, &[("found", "10"), ("source", "as-written")]);
}

#[test]
fn money_is_converted_exactly() {
    let d = deck().instrument("model-price", "\"100.50CR\"");
    d.accepted();
    let mut market = florn_domain_market::MarketDomain::new(Vec::new());
    market.compose(&d.manifest(), 1);
    let instrument = market.config().unwrap().instrument().unwrap().clone();
    assert_eq!(instrument.model_price, Some(10_050));
    let p = deck()
        .instrument("model-price", "\"100.505CR\"")
        .only("quantity.not-whole-unit");
    says(&p, &[("unit", "0.01CR")]);
    deck()
        .instrument("model-price", "\"100.50USD\"")
        .only("quantity.unknown-unit");
    deck()
        .instrument("price-step", "\"0.01USD\"")
        .only("quantity.unknown-unit");
}

#[test]
fn a_currency_is_no_unit_of_the_core_or_of_a_declared_domain() {
    let in_currency = |c: &str| {
        deck()
            .instrument("currency", &format!("\"{c}\""))
            .instrument("price-step", &format!("\"0.01{c}\""))
            .instrument("min-price", &format!("\"0.01{c}\""))
            .instrument("max-price", &format!("\"1000{c}\""))
            .instrument("model-price", &format!("\"100{c}\""))
    };
    let p = in_currency("B").only("market.currency");
    says(&p, &[("symbol", "B")]);
    // A volt is a unit only where the circuit is declared.
    in_currency("V").accepted();
    let mut beside = in_currency("V");
    beside.domains = r#"["core", "market", "circuit"]"#;
    let codes = beside.codes();
    assert!(codes.contains(&"market.currency".to_string()), "{codes:?}");
    let mut credits = deck();
    credits.domains = r#"["core", "market", "circuit"]"#;
    let codes = credits.codes();
    assert!(!codes.contains(&"market.currency".to_string()), "{codes:?}");
}

#[test]
fn the_price_step_is_above_zero_and_one_an_inspection_holds() {
    let with = |step: &str| {
        deck()
            .instrument("price-step", &format!("\"{step}\""))
            .instrument("min-price", &format!("\"{step}\""))
            .instrument("max-price", &format!("\"{step}\""))
            .instrument("model-price", &format!("\"{step}\""))
    };
    with("0.000000000000000001CR").accepted();
    with("1000000000000000000CR").accepted();
    for bad in [
        "0CR",
        "-0.01CR",
        "0.0000000000000000001CR",
        "1000000000000000001CR",
        "2000000000000000000CR",
    ] {
        let p = deck()
            .instrument("price-step", &format!("\"{bad}\""))
            .only("market.key-range");
        says(
            &p,
            &[
                ("key", "price-step"),
                ("found", bad),
                ("minimum", "0.000000000000000001CR"),
                ("maximum", "1000000000000000000CR"),
            ],
        );
    }
}

#[test]
fn every_price_is_between_one_step_and_the_last_drawn_exactly() {
    // 2^24 - 1 steps of 0.01.
    deck().instrument("max-price", "\"167772.15CR\"").accepted();
    let p = deck()
        .instrument("max-price", "\"167772.16CR\"")
        .only("market.price-bounds");
    says(
        &p,
        &[
            ("field", "market.instruments[0].max-price"),
            ("value", "167772.16 CR"),
            ("minimum", "0.01 CR"),
            ("maximum", "167772.15 CR"),
        ],
    );
    for bad in ["0CR", "-1CR"] {
        let found = deck()
            .instrument("min-price", &format!("\"{bad}\""))
            .only("market.price-bounds");
        says(&found, &[("minimum", "0.01 CR"), ("maximum", "1000.00 CR")]);
    }
    // The least above the most.
    let p = deck()
        .instrument("min-price", "\"1000.01CR\"")
        .only("market.price-bounds");
    says(&p, &[("value", "1000.01 CR"), ("maximum", "1000.00 CR")]);
    let one = deck()
        .instrument("min-price", "\"100CR\"")
        .instrument("max-price", "\"100CR\"");
    one.accepted();
    deck()
        .instrument("max-price", "\"-1CR\"")
        .only("market.price-bounds");
    for outside in ["1000.01CR", "0CR"] {
        let p = deck()
            .instrument("model-price", &format!("\"{outside}\""))
            .only("market.price-bounds");
        says(&p, &[("field", "market.instruments[0].model-price")]);
    }
}

#[test]
fn the_model_price_may_be_either_end_and_a_currency_eight_letters() {
    for end in ["0.01CR", "1000.00CR"] {
        deck()
            .instrument("model-price", &format!("\"{end}\""))
            .accepted();
    }
    for (outside, quantity) in [("1000.01CR", "1000.01 CR"), ("0CR", "0.00 CR")] {
        let p = deck()
            .instrument("model-price", &format!("\"{outside}\""))
            .only("market.price-bounds");
        says(
            &p,
            &[
                ("value", quantity),
                ("minimum", "0.01 CR"),
                ("maximum", "1000.00 CR"),
            ],
        );
    }
    let mut eight = deck();
    eight.instrument = eight.instrument.replace("CR", "CREDITSX");
    eight.accepted();
}

#[test]
fn a_flow_needs_a_model_price() {
    deck()
        .instrument("model-price", "")
        .only("market.model-price-missing");
}

#[test]
fn a_sessions_attributes_each_end_of_each_range() {
    let with = |extra: &str| deck().session(&format!("latency = \"5ns\"\n{extra}"));
    for (key, least, most) in [
        ("max-order", 1u64, u64::from(u32::MAX)),
        ("max-position", 1, u64::from(u32::MAX)),
        ("max-resting", 1, 1_000),
        ("max-in-flight", 1, 1_000),
    ] {
        for within in [least, most] {
            // A largest order below the flow's default size is the flow's mistake.
            let mut d = with(&format!("{key} = {within}"));
            if key == "max-order" {
                d = d.flow("mean-gap = \"10ns\"\nmax-size = 1");
            }
            d.accepted();
        }
        for beyond in [least as i64 - 1, most as i64 + 1, -1] {
            let p = with(&format!("{key} = {beyond}")).only("market.attr-range");
            says(
                &p,
                &[
                    ("connection", "s1"),
                    ("key", key),
                    ("found", &beyond.to_string()),
                    ("minimum", &least.to_string()),
                    ("maximum", &most.to_string()),
                ],
            );
        }
        for bad in ["\"5\"", "true", "1.5"] {
            let p = with(&format!("{key} = {bad}")).only("market.attr-type");
            says(&p, &[("key", key)]);
        }
    }
}

#[test]
fn a_latency_is_a_tick_at_least_and_a_round_trip_ends_before_the_run() {
    deck().session("latency = \"1ns\"").accepted();
    // Twice 4,999 ticks is before the end at 10,000; twice 5,000 is not.
    deck().session("latency = \"4999ns\"").accepted();
    for bad in ["0ns", "5000ns", "-1ns", "10000000000000000000000s"] {
        let p = deck()
            .session(&format!("latency = \"{bad}\""))
            .only("market.attr-range");
        says(
            &p,
            &[
                ("key", "latency"),
                ("found", bad),
                ("minimum", "1ns"),
                ("maximum", "4999ns"),
            ],
        );
    }
    for bad in ["\"1.5ns\"", "5", "\"5CR\""] {
        let found = deck().session(&format!("latency = {bad}")).codes();
        assert_eq!(found, ["market.attr-type"], "{bad}");
    }
    let p = deck().session("").only("market.attr-missing");
    says(&p, &[("connection", "s1"), ("key", "latency")]);
    let p = deck()
        .session("latency = \"5ns\"\njitter = \"1ns\"")
        .only("market.attr-unknown");
    says(&p, &[("key", "jitter")]);
    deck()
        .session("latency = \"5ns\"\n[connections.attrs.per-port.\"venue.s1\"]\nlatency = \"1ns\"")
        .only("market.attr-unknown");
}

#[test]
fn a_flows_parameters_each_end_of_each_range() {
    let with = |extra: &str| deck().flow(&format!("mean-gap = \"10ns\"\n{extra}"));
    for (key, least, most) in [
        ("max-offset", 1i64, 1_000i64),
        ("max-size", 1, 100),
        ("market-orders-per-thousand", 0, 1_000),
        ("max-walk", 0, 1_000),
    ] {
        with(&format!("{key} = {least}")).accepted();
        with(&format!("{key} = {most}")).accepted();
        for beyond in [least - 1, most + 1] {
            let p = with(&format!("{key} = {beyond}")).only("market.param-range");
            says(
                &p,
                &[
                    ("actor", "noise"),
                    ("key", key),
                    ("found", &beyond.to_string()),
                    ("minimum", &least.to_string()),
                    ("maximum", &most.to_string()),
                ],
            );
        }
        let p = with(&format!("{key} = \"1\"")).only("market.param-type");
        says(&p, &[("key", key)]);
    }
    for within in ["1ns", "9223372036854775808ns"] {
        deck().flow(&format!("mean-gap = \"{within}\"")).accepted();
    }
    for bad in ["0ns", "9223372036854775809ns", "-1ns"] {
        let p = deck()
            .flow(&format!("mean-gap = \"{bad}\""))
            .only("market.param-range");
        says(
            &p,
            &[
                ("key", "mean-gap"),
                ("minimum", "1ns"),
                ("maximum", "9223372036854775808ns"),
            ],
        );
    }
    deck().flow("mean-gap = 10").only("market.param-type");
    let p = deck().flow("").only("market.param-missing");
    says(&p, &[("actor", "noise"), ("key", "mean-gap")]);
    let p = with("spread = 1").only("market.param-unknown");
    says(&p, &[("key", "spread")]);
}

/// A builtin of `kind` with these ports, after the venue and the flow.
fn builtin(id: u32, name: &str, kind: &str, ports: &str) -> String {
    format!(
        "\n[[actors]]\nid = {id}\nname = \"{name}\"\nkind = \"builtin\"\nbuiltin = \"{kind}\"\nports = [{ports}]\n"
    )
}

fn session_port(id: u32, name: &str) -> String {
    format!("{{ id = {id}, name = \"{name}\", type = \"market/session\" }}")
}

fn connection(id: u32, name: &str, ports: &str) -> String {
    format!(
        "\n[[connections]]\nid = {id}\nname = \"{name}\"\ntype = \"market/session\"\nports = [{ports}]\n[connections.attrs]\nlatency = \"5ns\"\n"
    )
}

#[test]
fn one_venue_that_takes_no_parameter() {
    let second = builtin(3, "other", "market/venue", "");
    let p = deck().more(&second).only("market.venue-count");
    says(&p, &[("found", "2")]);
    let text = deck()
        .text()
        .replace("builtin = \"market/venue\"", "builtin = \"market/flow\"");
    let manifest = Manifest::parse(&text, &HostMaxima::native()).expect("parses");
    let notes = domain::validate(
        &host::domains().instantiate(&manifest).expect("the domains"),
        &manifest,
    );
    let codes: Vec<&str> = notes.iter().map(|n| n.code.as_str()).collect();
    assert!(codes.contains(&"market.venue-count"), "{codes:?}");
    let text = deck().text().replace(
        "type = \"market/session\" }]\n\n[[actors]]\nid = 2",
        "type = \"market/session\" }]\n[actors.config]\nfee = 1\n\n[[actors]]\nid = 2",
    );
    let manifest = Manifest::parse(&text, &HostMaxima::native()).expect("parses");
    let notes = domain::validate(
        &host::domains().instantiate(&manifest).expect("the domains"),
        &manifest,
    );
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert_eq!(notes[0].code, "market.param-unknown");
    says(&params(&notes[0]), &[("actor", "venue"), ("key", "fee")]);
}

#[test]
fn a_session_has_the_venue_on_one_end_and_an_owner_on_the_other() {
    // Two flows.
    let flows = format!(
        "{}{}{}",
        builtin(3, "a", "market/flow", &session_port(0, "s")),
        builtin(4, "b", "market/flow", &session_port(0, "s")),
        connection(101, "s2", "\"a.s\", \"b.s\""),
    );
    let mut d = deck().more(&flows);
    d.flow = "mean-gap = \"10ns\"".into();
    let notes = d.notes();
    let wrong: Vec<_> = notes
        .iter()
        .filter(|n| n.code == "market.session-ports")
        .collect();
    assert_eq!(wrong.len(), 1, "{notes:?}");
    says(
        &params(wrong[0]),
        &[
            ("connection", "s2"),
            ("port", "s"),
            ("type", "market/session"),
        ],
    );
    // Three ports.
    let three = deck().text().replace(
        "ports = [\"venue.s1\", \"noise.s\"]",
        "ports = [\"venue.s1\", \"noise.s\", \"a.s\"]",
    );
    let three = format!(
        "{three}{}",
        builtin(3, "a", "market/flow", &session_port(0, "s"))
    )
    .replace("[actors.config]\n\n", "[actors.config]\n");
    let three = format!("{three}[actors.config]\nmean-gap = \"10ns\"\n");
    let manifest = Manifest::parse(&three, &HostMaxima::native()).expect("parses");
    let notes = domain::validate(
        &host::domains().instantiate(&manifest).expect("the domains"),
        &manifest,
    );
    let codes: Vec<&str> = notes.iter().map(|n| n.code.as_str()).collect();
    assert_eq!(codes, ["market.session-ports"]);
    says(&params(&notes[0]), &[("port", "s")]);
}

#[test]
fn a_session_joins_session_ports_and_every_session_port_is_on_one() {
    // A port of the venue that leads nowhere.
    let text = deck().text().replace(
        "ports = [{ id = 0, name = \"s1\", type = \"market/session\" }]",
        &format!(
            "ports = [{}, {}]",
            session_port(0, "s1"),
            session_port(1, "s2")
        ),
    );
    let manifest = Manifest::parse(&text, &HostMaxima::native()).expect("parses");
    let notes = domain::validate(
        &host::domains().instantiate(&manifest).expect("the domains"),
        &manifest,
    );
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert_eq!(notes[0].code, "market.session-unconnected");
    says(&params(&notes[0]), &[("actor", "venue"), ("port", "s2")]);
}

/// The notes on `text`, whatever refuses it.
fn notes_on(text: &str) -> Vec<Notification> {
    let manifest = Manifest::parse(text, &HostMaxima::native())
        .unwrap_or_else(|e| panic!("{:?}\n{text}", e.codes()));
    let domains = host::domains().instantiate(&manifest).expect("the domains");
    domain::validate(&domains, &manifest)
}

/// One mistake, one message: a port the core cannot resolve is not also the market's to tell.
#[test]
fn a_port_the_core_refuses_is_told_once() {
    // On a session: no type of the market's but its session's is known, so a session's port of
    // another type is the core's, and neither its ends nor its count are spoken of.
    let text = deck().text().replacen(
        "ports = [{ id = 0, name = \"s\", type = \"market/session\" }]",
        "ports = [{ id = 0, name = \"s\", type = \"market/feed\" }]",
        1,
    );
    let notes = notes_on(&text);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert_eq!(notes[0].code, "reference.unresolved");
    // The refused port is also one too many on its session: still told once. A second owner
    // beside it is a mistake of its own, and is told in the same pass.
    let feed_port = "{ id = 0, name = \"x\", type = \"market/feed\" }";
    let idle =
        builtin(3, "idle", "market/flow", feed_port) + "[actors.config]\nmean-gap = \"10ns\"\n";
    let second = builtin(4, "second", "market/flow", &session_port(0, "s"))
        + "[actors.config]\nmean-gap = \"10ns\"\n";
    let joined = |deck: Deck, ports: &str| -> Vec<String> {
        let text = deck.text().replace(
            r#"ports = ["venue.s1", "noise.s"]"#,
            &format!("ports = [{ports}]"),
        );
        let mut codes: Vec<String> = notes_on(&text).into_iter().map(|n| n.code).collect();
        codes.sort();
        codes
    };
    assert_eq!(
        joined(deck().more(&idle), r#""venue.s1", "noise.s", "idle.x""#),
        ["reference.unresolved"]
    );
    assert_eq!(
        joined(
            deck().more(&idle).more(&second),
            r#""venue.s1", "noise.s", "idle.x", "second.s""#
        ),
        ["market.session-ports", "reference.unresolved"]
    );
    // On no session: a built-in's only port, and one beside its session's.
    let feed = "{ id = 0, name = \"x\", type = \"market/feed\" }";
    let alone = builtin(3, "idle", "market/flow", feed) + "[actors.config]\nmean-gap = \"10ns\"\n";
    assert_eq!(deck().more(&alone).codes(), ["reference.unresolved"]);
    let beside = deck().text().replace(
        "type = \"market/session\" }]\n\n[[actors]]\nid = 2",
        "type = \"market/session\" }, { id = 1, name = \"x\", type = \"market/feed\" }]\n\n[[actors]]\nid = 2",
    );
    let codes: Vec<String> = notes_on(&beside).into_iter().map(|n| n.code).collect();
    assert_eq!(codes, ["reference.unresolved"], "{beside}");
    // Another declared domain's port: an unknown type is the core's, a known one the market's.
    for (ty, code) in [
        ("network/bogus", "reference.unresolved"),
        ("network/interface", "module.port-type-unknown"),
    ] {
        let port = format!("{{ id = 0, name = \"x\", type = \"{ty}\" }}");
        let idle =
            builtin(3, "idle", "market/flow", &port) + "[actors.config]\nmean-gap = \"10ns\"\n";
        let mut with_network = deck().more(&idle);
        with_network.domains = r#"["core", "market", "network"]"#;
        assert_eq!(with_network.codes(), [code], "{ty}");
    }
}

#[test]
fn a_flow_has_one_session_port_and_a_builtin_no_other_type() {
    let none = builtin(3, "idle", "market/flow", "") + "[actors.config]\nmean-gap = \"10ns\"\n";
    let p = deck().more(&none).only("module.port-count");
    says(
        &p,
        &[("actor", "3"), ("found", "0"), ("min", "1"), ("max", "1")],
    );
    let other = builtin(
        3,
        "idle",
        "market/flow",
        "{ id = 0, name = \"x\", type = \"core/message\" }",
    ) + "[actors.config]\nmean-gap = \"10ns\"\n";
    let p = deck().more(&other).only("module.port-type-unknown");
    says(
        &p,
        &[("actor", "3"), ("port", "x"), ("type", "core/message")],
    );
}

/// A venue with `n` flows, each on a session of its own with `attrs`.
fn crowd(n: u32, attrs: &str) -> Vec<Notification> {
    uneven(n, |_| attrs.to_string())
}

/// As [`crowd`], each session with the attributes `attrs` gives it.
fn uneven(n: u32, attrs: impl Fn(u32) -> String) -> Vec<Notification> {
    let ports: Vec<String> = (0..n).map(|i| session_port(i, &format!("s{i}"))).collect();
    // These cases are of the sums: the instant's bound (RFC 016 rule 13), which crowds of this
    // size also pass, is held off by the largest `events-per-instant`.
    let mut text = deck()
        .text()
        .replace("[order]\n", "[order]\nevents-per-instant = 10000000\n");
    let start = text.find("[[actors]]").expect("the actors");
    text.truncate(start);
    text.push_str(&builtin(1, "venue", "market/venue", &ports.join(", ")));
    for i in 0..n {
        text.push_str(&builtin(
            2 + i,
            &format!("f{i}"),
            "market/flow",
            &session_port(0, "s"),
        ));
        text.push_str("[actors.config]\nmean-gap = \"10ns\"\n");
    }
    for i in 0..n {
        text.push_str(&connection(
            10_000 + i,
            &format!("c{i}"),
            &format!("\"venue.s{i}\", \"f{i}.s\""),
        ));
        text.push_str(&attrs(i));
    }
    let manifest =
        Manifest::parse(&text, &HostMaxima::native()).unwrap_or_else(|e| panic!("{:?}", e.codes()));
    domain::validate(
        &host::domains().instantiate(&manifest).expect("the domains"),
        &manifest,
    )
}

#[test]
fn the_sums_over_the_sessions_have_maxima() {
    for (n, attrs, key, maximum) in [
        (
            500,
            "max-resting = 1\nmax-in-flight = 1",
            "sessions",
            500u64,
        ),
        (20, "max-resting = 1000", "max-resting", 20_000),
        (5, "max-in-flight = 1000", "max-in-flight", 5_000),
    ] {
        let within = crowd(n, &format!("{attrs}\n"));
        assert!(within.is_empty(), "{key}: {within:?}");
        let beyond = crowd(n + 1, &format!("{attrs}\n"));
        assert_eq!(beyond.len(), 1, "{key}: {beyond:?}");
        assert_eq!(beyond[0].code, "market.sum-maximum");
        let p = params(&beyond[0]);
        says(&p, &[("key", key), ("maximum", &maximum.to_string())]);
        assert!(p["found"].parse::<u64>().unwrap() > maximum, "{p:?}");
    }
}

#[test]
fn a_sum_one_beyond_its_maximum_is_told_with_it() {
    for (full, key, maximum) in [(20, "max-resting", 20_000u64), (5, "max-in-flight", 5_000)] {
        // Full sessions up to the maximum, and one that adds a single one.
        let notes = uneven(full + 1, |i| {
            let one = if i < full { 1_000 } else { 1 };
            let (resting, in_flight) = match key {
                "max-resting" => (one, 1),
                _ => (1, one),
            };
            format!("max-resting = {resting}\nmax-in-flight = {in_flight}\n")
        });
        assert_eq!(notes.len(), 1, "{key}: {notes:?}");
        says(
            &params(&notes[0]),
            &[("key", key), ("found", &(maximum + 1).to_string())],
        );
    }
}

/// The review of PR-65: the message says how many of the summed values are defaults.
#[test]
fn a_sum_says_how_many_of_its_values_are_defaults() {
    // 201 sessions that write nothing: every summed value is the default.
    let notes = crowd(201, "");
    assert_eq!(notes.len(), 1, "{notes:?}");
    says(
        &params(&notes[0]),
        &[
            ("key", "max-resting"),
            ("found", "20100"),
            ("defaults", "201"),
        ],
    );
    notes[0].check().expect("as catalogued");
    // Twenty full sessions and eleven that write nothing: only the eleven are counted.
    let notes = uneven(31, |i| {
        let resting = if i < 20 { "max-resting = 1000\n" } else { "" };
        format!("{resting}max-in-flight = 1\n")
    });
    assert_eq!(notes.len(), 1, "{notes:?}");
    says(
        &params(&notes[0]),
        &[("found", "21100"), ("defaults", "11")],
    );
    // A value that was refused is held at the default, and counts as one.
    let notes = crowd(201, "max-resting = 0\n");
    let sum: Vec<_> = notes
        .iter()
        .filter(|n| n.code == "market.sum-maximum")
        .collect();
    assert_eq!((sum.len(), notes.len()), (1, 202), "{:?}", sum);
    says(&params(sum[0]), &[("defaults", "201")]);
    // Written values are none; the sessions' own sum has no defaults to count.
    let notes = crowd(501, "max-resting = 1\nmax-in-flight = 1\n");
    assert_eq!(notes.len(), 1, "{notes:?}");
    says(
        &params(&notes[0]),
        &[("key", "sessions"), ("defaults", "0")],
    );
}

#[test]
fn a_tie_by_identity_is_warned_of_and_refuses_nothing() {
    let mut d = deck();
    d.tie = "by-identity";
    let notes = d.notes();
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert_eq!(notes[0].code, "market.tie-by-identity");
    assert_eq!(notes[0].severity, Severity::Warning);
    notes[0].check().expect("as catalogued");
}

/// RFC 015 rule 10: every shipped market scenario states `tie = "by-seed"`, so none validates
/// with the warning. A fixed order would make the lower identity win every race, and a learner
/// must not learn that bias as if it were the market. (Found by the verifier of PR-70.)
#[test]
fn no_shipped_market_scenario_is_warned_of_a_tie_by_identity() {
    let mut market = 0;
    for shipped in florn_conformance::shipped::all() {
        let s = shipped.scenario;
        if !s.text(&s.hashes()).contains("\n[market]\n") {
            continue;
        }
        market += 1;
        let notes = florn_domain_market::MarketDomain::new(Vec::new()).validate(&s.manifest());
        let codes: Vec<&str> = notes.iter().map(|n| n.code.as_str()).collect();
        assert!(
            !codes.contains(&"market.tie-by-identity"),
            "{}: {codes:?}",
            s.name
        );
    }
    assert_eq!(market, 10, "the ten market scenarios");
}

#[test]
fn a_change_the_market_would_not_apply_is_refused() {
    for target in ["world:market", "s1"] {
        let change = format!(
            "\n[[changes]]\nat = \"100ns\"\ntarget = \"{target}\"\n[changes.payload]\nstate = \"halted\"\n"
        );
        let p = deck().more(&change).only("change.unsupported");
        says(&p, &[("target", target)]);
    }
}

#[test]
fn every_mistake_is_told_in_one_pass() {
    let mut d = deck()
        .instrument("name", "\"acme\"")
        .session("jitter = 1")
        .flow("max-walk = 2000");
    d.tie = "by-identity";
    assert_eq!(
        d.codes(),
        [
            "market.key-type",
            "market.attr-unknown",
            "market.attr-missing",
            "market.param-missing",
            "market.param-range",
            "market.tie-by-identity",
        ]
    );
}

/// No floating point in the market's code (RFC 015 section 10, Discreteness; FIN-012). The
/// display conversion of finding C-2 (b) is the one place: `src/display.rs` and its tests, which
/// name the float the display carries (PR-71); no other file may.
#[test]
fn the_market_crate_names_no_float() {
    fn read(dir: &std::path::Path, files: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("a directory") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                read(&path, files);
            } else if path.extension().is_some_and(|e| e == "rs") {
                files.push(path);
            }
        }
    }
    let mut files = Vec::new();
    read(
        std::path::Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../florn-domain-market/src"
        )),
        &mut files,
    );
    assert!(files.len() > 3, "{files:?}");
    let display = std::path::Path::new("display");
    let mut checked = 0;
    for file in files {
        // The display conversion: `display.rs` and the tests beside it in `display/`.
        let name = file.file_name().and_then(|n| n.to_str());
        let beside = file.parent().and_then(|p| p.file_name()) == Some(display.as_os_str());
        if name == Some("display.rs") || beside {
            continue;
        }
        checked += 1;
        let text = std::fs::read_to_string(&file).expect("text");
        for word in text.split(|c: char| !c.is_ascii_alphanumeric()) {
            let float =
                matches!(word, "f32" | "f64") || word.ends_with("f32") || word.ends_with("f64");
            assert!(!float, "{}: {word}", file.display());
        }
    }
    assert!(checked > 3, "the files other than the display conversion");
}

/// The list the market is given is the registry's, whole: each other domain it holds with the
/// units and the port types that domain registers.
#[test]
fn the_market_is_told_every_other_domain_of_the_registry() {
    let held = host::domains();
    let told = held.others("market");
    let others: Vec<&str> = held
        .names()
        .into_iter()
        .filter(|n| *n != "market")
        .collect();
    assert!(others.len() >= 2, "{others:?}");
    assert_eq!(told.iter().map(|o| o.name).collect::<Vec<_>>(), others);
    for other in told {
        let mut d = deck();
        let domains = format!(r#"["core", "market", "{}"]"#, other.name);
        d.domains = Box::leak(domains.into_boxed_str());
        let made = held.instantiate(&d.manifest()).expect("held");
        let one = made
            .iter()
            .find(|x| x.name() == other.name)
            .expect("declared");
        let symbols = |units: &[florn_host::UnitDef]| -> Vec<&str> {
            units.iter().map(|u| u.symbol).collect()
        };
        assert_eq!(
            symbols(&other.units),
            symbols(&one.units()),
            "{}",
            other.name
        );
        assert_eq!(other.port_types, one.port_types(), "{}", other.name);
    }
}
