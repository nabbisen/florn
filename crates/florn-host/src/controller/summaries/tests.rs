use super::*;
use florn_model::DomainValue as V;
use florn_model::manifest::DomainMap;

fn map(items: Vec<(&str, V)>) -> DomainMap {
    items.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

#[test]
fn a_nested_value_is_inline_toml_and_a_flat_one_is_bare() {
    let units = V::Map(map(vec![
        ("input", V::Text("rad/s".into())),
        ("error", V::Text("rad/s".into())),
    ]));
    assert_eq!(
        domain_value_text(&units),
        "{ error = \"rad/s\", input = \"rad/s\" }"
    );
    assert_eq!(domain_value_text(&V::Text("1ms".into())), "1ms");
    assert_eq!(domain_value_text(&V::Integer(-3)), "-3");
    assert_eq!(domain_value_text(&V::Boolean(true)), "true");
    assert_eq!(
        domain_value_text(&V::List(vec![V::Integer(1), V::Text("a".into())])),
        "[1, \"a\"]"
    );
    assert_eq!(domain_value_text(&V::Map(DomainMap::new())), "{}");
}

#[test]
fn a_table_body_is_a_line_for_each_key_in_key_order_and_an_empty_table_is_empty() {
    assert_eq!(table_body(&DomainMap::new()), "");
    let body = table_body(&map(vec![
        ("step", V::Text("10us".into())),
        ("method", V::Text("gear2".into())),
        ("max-iterations", V::Integer(50)),
        ("odd key", V::Boolean(false)),
    ]));
    assert_eq!(
        body,
        "max-iterations = 50\nmethod = \"gear2\"\n\"odd key\" = false\nstep = \"10us\"\n"
    );
}

#[test]
fn a_decimal_keeps_its_point_so_that_it_reads_back_as_a_decimal() {
    assert_eq!(toml_value(&V::Decimal("5".into())), "5.0");
    assert_eq!(toml_value(&V::Decimal("0.25".into())), "0.25");
    assert_eq!(toml_value(&V::Decimal("1e-9".into())), "1e-9");
}

#[test]
fn a_string_is_escaped_as_toml_reads_it() {
    assert_eq!(
        toml_string("a\"b\\c\nd\te\u{1}"),
        "\"a\\\"b\\\\c\\nd\\te\\u0001\""
    );
    assert_eq!(toml_key("plain-key_1"), "plain-key_1");
    assert_eq!(toml_key(""), "\"\"");
}

fn figures() -> SliceFigures {
    SliceFigures {
        handled: 100,
        swaps: 0,
        memory: 10,
        capacity: 1_000,
        dropped: 0,
        solver_us: 0,
        elapsed: 40_000,
    }
}

#[test]
fn the_solver_is_named_when_its_advance_events_are_more_than_half_of_the_slice() {
    let f = |solver_us| SliceFigures {
        solver_us,
        ..figures()
    };
    assert_eq!(limiting_factor(&f(0)), "actors");
    assert_eq!(
        limiting_factor(&f(20_000)),
        "actors",
        "half is not more than half"
    );
    assert_eq!(limiting_factor(&f(20_001)), "solver");
    assert_eq!(limiting_factor(&f(40_000)), "solver");
}

#[test]
fn the_other_factors_come_before_the_solver_in_the_order_the_host_knows_them() {
    let solver = SliceFigures {
        solver_us: 40_000,
        ..figures()
    };
    assert_eq!(limiting_factor(&solver), "solver");
    let dropped = SliceFigures {
        dropped: 1,
        ..solver
    };
    assert_eq!(limiting_factor(&dropped), "display");
    let memory = SliceFigures {
        memory: 900,
        dropped: 1,
        solver_us: 40_000,
        ..figures()
    };
    assert_eq!(limiting_factor(&memory), "memory");
    let swapping = SliceFigures {
        swaps: 50,
        memory: 900,
        dropped: 1,
        solver_us: 40_000,
        ..figures()
    };
    assert_eq!(limiting_factor(&swapping), "swapping");
    let few = SliceFigures {
        swaps: 49,
        ..swapping
    };
    assert_eq!(
        limiting_factor(&few),
        "memory",
        "49 swaps of 100 do not keep up"
    );
}
