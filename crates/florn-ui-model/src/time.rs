//! An instant and a number as the interface writes them (RFC 007 rule 19: numbers and unit symbols
//! are not translated). A time is the unit its size calls for, `50 µs`, `60 s`; the plots, the
//! status line and the market's words write every instant so.

/// A number as short as it can be written: at most four decimals, none of the trailing zeros, with
/// a point whatever the language.
pub fn number(v: f64) -> String {
    let t = format!("{v:.4}");
    let t = t.trim_end_matches('0').trim_end_matches('.');
    if t.is_empty() || t == "-0" {
        "0".to_string()
    } else {
        t.to_string()
    }
}

/// Seconds as time in the unit their size calls for (`50 µs`).
pub fn seconds_text(s: f64) -> String {
    let (v, unit) = if s == 0.0 || s >= 1.0 {
        (s, "s")
    } else if s >= 1e-3 {
        (s * 1e3, "ms")
    } else if s >= 1e-6 {
        (s * 1e6, "µs")
    } else {
        (s * 1e9, "ns")
    };
    // A time just under the next unit is not rounded up into it: `999999999ns` is not
    // `1000 ms`, a time that would read as one second.
    let text = if unit != "s" && number(v).parse::<f64>().is_ok_and(|n| n >= 1000.0) && v < 1000.0 {
        (5..=9)
            .map(|places| {
                let t = format!("{v:.places$}");
                t.trim_end_matches('0').trim_end_matches('.').to_string()
            })
            .find(|t| t.parse::<f64>().is_ok_and(|n| n < 1000.0))
            .unwrap_or_else(|| number(v))
    } else {
        number(v)
    };
    format!("{text} {unit}")
}

/// A tick as time, the run's tick being `seconds_per_tick` long.
pub fn time_text(tick: u64, seconds_per_tick: f64) -> String {
    seconds_text(tick as f64 * seconds_per_tick)
}

/// A duration as a scenario writes it (`1000000ns`, `20ms`, `1.5s`) in the unit its size calls for
/// (`1 ms`): none for a text that is not a number with one of the units `ns`, `us`, `µs`, `ms`, `s`.
pub fn duration_text(written: &str) -> Option<String> {
    let t = written.trim();
    let unit = t.find(|c: char| c.is_alphabetic() || c == 'µ')?;
    let (digits, unit) = t.split_at(unit);
    let per = match unit {
        "ns" => 1e-9,
        "us" | "µs" => 1e-6,
        "ms" => 1e-3,
        "s" => 1.0,
        _ => return None,
    };
    let n: f64 = digits.trim().parse().ok()?;
    (n >= 0.0).then(|| seconds_text(n * per))
}

#[cfg(test)]
mod tests;
