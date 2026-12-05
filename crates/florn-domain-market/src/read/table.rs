//! The `[market]` table and its instrument (RFC 015 rules 4, 5 and 6).

use florn_control::{Code, Scope, Value};
use florn_host::domain::quantity_whole;
use florn_host::{FaultPolicy, OtherDomain};
use florn_model::manifest::{ActorKind, DomainMap, DomainValue};
use florn_model::{Manifest, Param, Quantity};

use super::{Notes, Source, Time, is_taken, name, text, ticks_text, time, written};
use crate::money::{LARGEST_STEP, PriceStep, SMALLEST_STEP};
use crate::{FLOW, NAME};

/// The most price steps a price may be: every price is then drawn exactly by a 32-bit float on
/// the display path (rule 6).
const MAX_PRICE_STEPS: i64 = (1 << 24) - 1;

const KEYS: [&str; 3] = ["faulted-policy", "bar-span", "instruments"];
const INSTRUMENT_KEYS: [&str; 7] = [
    "id",
    "name",
    "currency",
    "price-step",
    "min-price",
    "max-price",
    "model-price",
];

/// The instrument (rule 4): prices in whole price steps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instrument {
    pub id: u32,
    pub name: String,
    pub currency: String,
    pub price_step: PriceStep,
    pub min_price: i64,
    pub max_price: i64,
    /// The flows' model price at start; a scenario without a flow may give none.
    pub model_price: Option<i64>,
}

pub(super) struct Table {
    pub faulted_policy: FaultPolicy,
    pub bar_span: u64,
    pub instrument: Option<Instrument>,
}

pub(super) fn read(scenario: &Manifest, others: &[OtherDomain], notes: &mut Notes) -> Table {
    let empty = DomainMap::new();
    let table = scenario.domain_tables.get(NAME).unwrap_or(&empty);
    unknown_keys(table, &KEYS, NAME, notes);

    let faulted_policy = match table.get("faulted-policy") {
        None => FaultPolicy::Drop,
        Some(DomainValue::Text(s)) if s == "drop" => FaultPolicy::Drop,
        Some(DomainValue::Text(s)) if s == "stop-run" => FaultPolicy::StopRun,
        Some(_) => {
            key_type(
                notes,
                "market.faulted-policy",
                "faulted-policy",
                "drop or stop-run",
            );
            FaultPolicy::Drop
        }
    };
    let bar_span = bar_span(scenario, table, notes);

    let mut instrument = None;
    match table.get("instruments") {
        Some(DomainValue::List(list)) if list.iter().all(|v| matches!(v, DomainValue::Map(_))) => {
            if list.len() != 1 {
                instrument_count(scenario, list.len() as u64, notes);
            }
            for (i, v) in list.iter().enumerate() {
                if let DomainValue::Map(map) = v {
                    let read = read_instrument(scenario, others, i, map, notes);
                    if list.len() == 1 {
                        instrument = read;
                    }
                }
            }
        }
        Some(_) => key_type(
            notes,
            "market.instruments",
            "instruments",
            "a list of instrument tables",
        ),
        None => instrument_count(scenario, 0, notes),
    }
    Table {
        faulted_policy,
        bar_span,
        instrument,
    }
}

fn instrument_count(scenario: &Manifest, found: u64, notes: &mut Notes) {
    notes.push(
        Code::MarketInstrumentCount,
        Scope::file(&scenario.name),
        vec![Value::Count(found), Value::Count(1)],
    );
}

fn unknown_keys(table: &DomainMap, known: &[&str], at: &str, notes: &mut Notes) {
    for key in table.keys() {
        if !known.contains(&key.as_str()) {
            notes.field(
                Code::MarketKeyUnknown,
                format!("{at}.{key}"),
                vec![name(key), text(known.join(", "))],
            );
        }
    }
}

fn key_type(notes: &mut Notes, field: &str, key: &str, expected: &str) {
    notes.field(Code::MarketKeyType, field, vec![name(key), text(expected)]);
}

fn key_range(
    notes: &mut Notes,
    field: &str,
    key: &str,
    found: (String, Source),
    ends: (String, String),
) {
    notes.field(
        Code::MarketKeyRange,
        field,
        vec![
            name(key),
            text(found.0),
            found.1.value(),
            text(ends.0),
            text(ends.1),
        ],
    );
}

/// `bar-span`, in whole ticks: at least one, before the end. The default of one second is held to
/// the same range: a run that ends within its first span would report no bar.
fn bar_span(scenario: &Manifest, table: &DomainMap, notes: &mut Notes) -> u64 {
    const FIELD: &str = "market.bar-span";
    let tick = scenario.time.tick;
    let default = DomainValue::Text("1s".into());
    let written_by_the_author = table.get("bar-span");
    let source = Source::of(written_by_the_author);
    let value = written_by_the_author.unwrap_or(&default);
    let ends = || {
        (
            ticks_text(1, tick),
            ticks_text(scenario.time.end.saturating_sub(1), tick),
        )
    };
    match time(value, tick) {
        Time::Ticks(n) if n >= 1 && n < scenario.time.end => return n,
        Time::Not => key_type(
            notes,
            FIELD,
            "bar-span",
            "a time in whole ticks, such as 1s",
        ),
        Time::Ticks(_) | Time::Outside => {
            key_range(notes, FIELD, "bar-span", (written(value), source), ends());
        }
    }
    1
}

/// A key of the instrument that must be there; says so when it is not.
fn required<'a>(
    map: &'a DomainMap,
    at: &str,
    key: &str,
    expected: &str,
    notes: &mut Notes,
) -> Option<&'a DomainValue> {
    let value = map.get(key);
    if value.is_none() {
        notes.field(
            Code::MarketKeyMissing,
            format!("{at}.{key}"),
            vec![name(key), text(expected)],
        );
    }
    value
}

/// A text of the given form: at most `most` characters, each allowed by `one`.
fn word(
    map: &DomainMap,
    at: &str,
    key: &str,
    expected: &str,
    most: usize,
    one: impl Fn(char) -> bool,
    notes: &mut Notes,
) -> Option<String> {
    match required(map, at, key, expected, notes)? {
        DomainValue::Text(s) if (1..=most).contains(&s.chars().count()) && s.chars().all(one) => {
            Some(s.clone())
        }
        _ => {
            key_type(notes, &format!("{at}.{key}"), key, expected);
            None
        }
    }
}

fn read_instrument(
    scenario: &Manifest,
    others: &[OtherDomain],
    index: usize,
    map: &DomainMap,
    notes: &mut Notes,
) -> Option<Instrument> {
    let at = format!("market.instruments[{index}]");
    unknown_keys(map, &INSTRUMENT_KEYS, &at, notes);

    let id = match required(map, &at, "id", "a whole number", notes) {
        Some(DomainValue::Integer(n)) => match u32::try_from(*n) {
            Ok(id) if id >= 1 => Some(id),
            _ => {
                key_range(
                    notes,
                    &format!("{at}.id"),
                    "id",
                    (n.to_string(), Source::AsWritten),
                    ("1".into(), u32::MAX.to_string()),
                );
                None
            }
        },
        Some(_) => {
            key_type(notes, &format!("{at}.id"), "id", "a whole number");
            None
        }
        None => None,
    };
    let shown = word(
        map,
        &at,
        "name",
        "1 to 16 characters of A to Z, 0 to 9 and -",
        16,
        |c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-',
        notes,
    );
    let currency = word(
        map,
        &at,
        "currency",
        "1 to 8 capital letters, such as CR",
        8,
        |c| c.is_ascii_uppercase(),
        notes,
    );
    if let Some(symbol) = &currency
        && is_taken(symbol, scenario, others)
    {
        notes.field(
            Code::MarketCurrency,
            format!("{at}.currency"),
            vec![name(symbol)],
        );
    }

    let step_value = required(map, &at, "price-step", "an amount, such as 0.01CR", notes);
    let min_value = required(map, &at, "min-price", "a price, such as 0.01CR", notes);
    let max_value = required(map, &at, "max-price", "a price, such as 1000.00CR", notes);
    // Without a currency and a step no price can be read; what they lack is said already.
    let currency = currency?;
    let step = price_step(&at, &currency, step_value?, notes)?;

    let price = |key: &str, v: &DomainValue, notes: &mut Notes| -> Option<i64> {
        let field = format!("{at}.{key}");
        let DomainValue::Text(s) = v else {
            notes.core(
                "manifest.type",
                &field,
                vec![
                    ("field", Param::Text(field.clone())),
                    ("expected", Param::Enum("quantity")),
                ],
            );
            return None;
        };
        match quantity_whole(&field, s, step.written()) {
            Ok(n) => Some(n),
            Err(n) => {
                notes.0.push(*n);
                None
            }
        }
    };
    let min = min_value.and_then(|v| price("min-price", v, notes));
    let max = max_value.and_then(|v| price("max-price", v, notes));
    let model = match map.get("model-price") {
        Some(v) => price("model-price", v, notes),
        None => {
            if scenario
                .actors
                .iter()
                .any(|a| matches!(&a.kind, ActorKind::Builtin(k) if k == FLOW))
            {
                notes.push(
                    Code::MarketModelPriceMissing,
                    Scope::file(&scenario.name),
                    vec![],
                );
            }
            None
        }
    };
    let bounds = Bounds {
        at: &at,
        step: &step,
        currency: &currency,
    };
    let (min, max) = bounds.check(min, max, notes)?;
    if let Some(model) = model
        && !(min..=max).contains(&model)
    {
        bounds.refuse("model-price", model, (min, max), notes);
    }
    Some(Instrument {
        id: id?,
        name: shown?,
        currency,
        price_step: step,
        min_price: min,
        max_price: max,
        model_price: model.filter(|m| (min..=max).contains(m)),
    })
}

/// `price-step`: a quantity in the instrument's currency, above zero.
fn price_step(at: &str, currency: &str, v: &DomainValue, notes: &mut Notes) -> Option<PriceStep> {
    let field = format!("{at}.price-step");
    let quantity = match v {
        DomainValue::Text(s) => Quantity::classify_signed(s).ok().map(|q| (s, q)),
        _ => None,
    };
    let Some((written, q)) = quantity else {
        notes.core(
            "manifest.type",
            &field,
            vec![
                ("field", Param::Text(field.clone())),
                ("expected", Param::Enum("quantity")),
            ],
        );
        return None;
    };
    if q.unit != currency {
        notes.core(
            "quantity.unknown-unit",
            &field,
            vec![
                ("field", Param::Text(field.clone())),
                ("unit", Param::Text(q.unit.clone())),
            ],
        );
        return None;
    }
    let step = PriceStep::new(written, &q);
    if step.is_none() {
        key_range(
            notes,
            &field,
            "price-step",
            (written.clone(), Source::AsWritten),
            (
                format!("{SMALLEST_STEP}{currency}"),
                format!("{LARGEST_STEP}{currency}"),
            ),
        );
    }
    step
}

struct Bounds<'a> {
    at: &'a str,
    step: &'a PriceStep,
    currency: &'a str,
}

impl Bounds<'_> {
    fn quantity(&self, steps: i64) -> Value {
        Value::Quantity(self.step.number(steps), self.currency.to_string())
    }

    fn refuse(&self, key: &str, value: i64, ends: (i64, i64), notes: &mut Notes) {
        let field = format!("{}.{key}", self.at);
        notes.field(
            Code::MarketPriceBounds,
            field.clone(),
            vec![
                text(field),
                self.quantity(value),
                self.quantity(ends.0),
                self.quantity(ends.1),
            ],
        );
    }

    /// Rule 6: `1 ≤ min-price ≤ max-price ≤ 2²⁴ − 1`, in price steps.
    fn check(&self, min: Option<i64>, max: Option<i64>, notes: &mut Notes) -> Option<(i64, i64)> {
        let (min, max) = (min?, max?);
        let max_fits = (1..=MAX_PRICE_STEPS).contains(&max);
        if !max_fits {
            self.refuse(
                "max-price",
                max,
                (min.clamp(1, MAX_PRICE_STEPS), MAX_PRICE_STEPS),
                notes,
            );
        }
        let top = if max_fits { max } else { MAX_PRICE_STEPS };
        let min_fits = (1..=top).contains(&min);
        if !min_fits {
            self.refuse("min-price", min, (1, top), notes);
        }
        (min_fits && max_fits).then_some((min, max))
    }
}
