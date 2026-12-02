//! The exact conversion of a quantity to a whole number of a step, made public for domains (RFC 015
//! finding C-8 and rule 5; checklist B-59): `quantity_whole(field, text, step)` gives what the core
//! gives an `Integer` parameter with a declared unit, and refuses with the same codes.
use florn_admission::config::quantity_whole;

fn whole(text: &str, step: &str) -> Result<i64, Box<florn_model::Kind>> {
    quantity_whole("instrument.price-step", text, step)
}

fn refused(text: &str, step: &str) -> (&'static str, Vec<String>) {
    let kind = whole(text, step).expect_err(text);
    let e = florn_model::Error::new(*kind);
    let params = e
        .params()
        .into_iter()
        .map(|(k, v)| format!("{k}={v:?}"))
        .collect();
    (e.code(), params)
}

#[test]
fn the_cases_of_rfc_015_section_10() {
    assert_eq!(whole("100.50CR", "0.01CR"), Ok(10050));
    assert_eq!(refused("100.505CR", "0.01CR").0, "quantity.not-whole-unit");
    assert_eq!(refused("100.50USD", "0.01CR").0, "quantity.unknown-unit");
}

#[test]
fn the_refusals_name_the_field_the_value_and_the_step() {
    let (code, params) = refused("100.505CR", "0.01CR");
    assert_eq!(code, "quantity.not-whole-unit");
    let all = params.join(" ");
    assert!(all.contains("instrument.price-step"), "{all}");
    assert!(all.contains("100.505"), "{all}");
    assert!(all.contains("0.01CR"), "{all}");
    let (code, params) = refused("100.50USD", "0.01CR");
    assert_eq!(code, "quantity.unknown-unit");
    let all = params.join(" ");
    assert!(
        all.contains("instrument.price-step") && all.contains("USD"),
        "{all}"
    );
}

#[test]
fn exact_where_a_float_is_not() {
    // 0.1 + 0.2 is not 0.3 as a float; as a decimal it is a whole number of 0.1 steps.
    assert_eq!(whole("0.3CR", "0.1CR"), Ok(3));
    assert_eq!(whole("0.30CR", "0.10CR"), Ok(3));
    assert_eq!(whole("1e2CR", "0.01CR"), Ok(10_000));
    assert_eq!(whole("1.0e-2CR", "0.01CR"), Ok(1));
    assert_eq!(whole("0CR", "0.01CR"), Ok(0));
    assert_eq!(whole("5CR", "5CR"), Ok(1));
    assert_eq!(whole("50CR", "5CR"), Ok(10));
    // 2^53 + 1 is not a float; it is a count here.
    assert_eq!(
        whole("9007199254740993CR", "1CR"),
        Ok(9_007_199_254_740_993)
    );
    assert_eq!(
        whole("9007199254740.993CR", "0.001CR"),
        Ok(9_007_199_254_740_993)
    );
}

#[test]
fn a_value_that_is_not_a_whole_number_of_steps_is_refused() {
    for text in ["0.005CR", "100.001CR", "0.015CR", "1e-3CR"] {
        assert_eq!(
            refused(text, "0.01CR").0,
            "quantity.not-whole-unit",
            "{text}"
        );
    }
    // A step that is not a power of ten.
    assert_eq!(whole("0.25CR", "0.05CR"), Ok(5));
    assert_eq!(refused("0.26CR", "0.05CR").0, "quantity.not-whole-unit");
    // No value is a whole number of zero steps, except that nothing is divided.
    assert_eq!(refused("1CR", "0CR").0, "quantity.not-whole-unit");
}

#[test]
fn a_sign_is_read_and_the_domain_checks_whether_it_may_be_negative() {
    assert_eq!(whole("-100.50CR", "0.01CR"), Ok(-10050));
    assert_eq!(whole("-0CR", "0.01CR"), Ok(0));
    assert_eq!(refused("-100.505CR", "0.01CR").0, "quantity.not-whole-unit");
    assert_eq!(refused("-100.50USD", "0.01CR").0, "quantity.unknown-unit");
}

#[test]
fn the_ends_of_a_signed_64_bit_count() {
    assert_eq!(whole("9223372036854775807CR", "1CR"), Ok(i64::MAX));
    assert_eq!(whole("-9223372036854775808CR", "1CR"), Ok(i64::MIN));
    // Whole, but beyond what a count holds: out of range, not "not whole".
    assert_eq!(
        refused("9223372036854775808CR", "1CR").0,
        "quantity.out-of-range"
    );
    assert_eq!(
        refused("-9223372036854775809CR", "1CR").0,
        "quantity.out-of-range"
    );
}

#[test]
fn a_number_beyond_what_the_exact_arithmetic_holds_is_refused_and_never_converted() {
    // 39 digits and a tiny step: the aligned value does not fit 128 bits.
    let big = format!("{}CR", "9".repeat(39));
    assert_eq!(refused(&big, "1e-30CR").0, "quantity.out-of-range");
    // A number the model itself refuses.
    assert_eq!(refused("1e1001CR", "1CR").0, "quantity.out-of-range");
    assert_eq!(
        refused(&format!("{}CR", "9".repeat(40)), "1CR").0,
        "quantity.out-of-range"
    );
}

#[test]
fn a_text_that_is_not_a_quantity_is_manifest_type() {
    // RFC 004 rule 24: a bare number carries no unit; a currency has no registered dimension to name,
    // so the refusal is the one for a text that is no quantity (`manifest.type`).
    for text in ["100.50", "", "CR", "1 CR", "abc", "--1CR", "+1CR", "1,5CR"] {
        assert_eq!(refused(text, "0.01CR").0, "manifest.type", "{text:?}");
    }
    // The step is the caller's, but a bad one is still a refusal and never a panic.
    for step in ["0.01", "", "CR", "-0.01CR"] {
        assert_eq!(refused("1CR", step).0, "manifest.type", "{step:?}");
    }
}

#[test]
fn the_integer_parameter_path_is_unchanged() {
    // `quantity_whole` and an `Integer` parameter with a declared unit share one conversion: the
    // same text gives the same count.
    use florn_admission::config::{NoUnits, encode_config};
    use florn_admission::manifest::parse_manifest;
    use florn_model::{DomainMap, DomainValue, TickLength};
    let m = parse_manifest(
        "florn-module = 1\nworld = \"w\"\nkind = \"k\"\n[[params]]\nname = \"p\"\ntype = \"integer\"\nunit = \"0.01CR\"\n",
    )
    .unwrap();
    for text in ["100.50CR", "0CR", "0.01CR", "7e2CR"] {
        let config: DomainMap = [("p".to_string(), DomainValue::Text(text.to_string()))]
            .into_iter()
            .collect();
        let bytes = encode_config(0, &m, &config, TickLength::Ns, &NoUnits).expect(text);
        let n = i64::from_le_bytes(bytes[..8].try_into().unwrap());
        assert_eq!(Ok(n), whole(text, "0.01CR"), "{text}");
    }
}

#[test]
fn the_integer_parameter_refuses_with_the_codes_of_quantity_whole() {
    // A whole count that does not fit is `quantity.out-of-range` on both paths, never "not whole"
    // (RFC 015 finding C-8, the review of PR-59); the other refusals are the same on both.
    use florn_admission::config::{NoUnits, encode_config};
    use florn_admission::manifest::parse_manifest;
    use florn_model::{DomainMap, DomainValue, TickLength};
    let m = parse_manifest(
        "florn-module = 1\nworld = \"w\"\nkind = \"k\"\n[[params]]\nname = \"p\"\ntype = \"integer\"\nunit = \"0.01CR\"\n",
    )
    .unwrap();
    for text in [
        "92233720368547758.08CR",
        "100.505CR",
        "100.50USD",
        "1e1001CR",
    ] {
        let config: DomainMap = [("p".to_string(), DomainValue::Text(text.to_string()))]
            .into_iter()
            .collect();
        let errors = encode_config(0, &m, &config, TickLength::Ns, &NoUnits).expect_err(text);
        let param_code = errors.0[0].code();
        assert_eq!(param_code, refused(text, "0.01CR").0, "{text}");
    }
    assert_eq!(
        refused("92233720368547758.08CR", "0.01CR").0,
        "quantity.out-of-range"
    );
    assert_eq!(whole("92233720368547758.07CR", "0.01CR"), Ok(i64::MAX));
}
