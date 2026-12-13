//! What the market draws as series (RFC 017 rule 1; RFC 015 finding C-2 (a), (b)): the venue's
//! `bar` report, the open, the high, the low, the close, the volume and the count of trades of a span. Each is an
//! integer, and the display's `sample` record carries it as a float of 32 bits, which is the
//! integer itself below 2^24: the market bounds every price so (RFC 015 rule 6), and a volume
//! beyond is marked by the front end, never rounded in silence.
//!
//! The index of a series is the field's place among the fields the market draws, `s64` and `u64`,
//! counted in channel order and then field order, so that a front end computes it from the layouts
//! it holds: the `trade` report's five fields come first (0 to 4), then the `bar`'s seven (5 to
//! 11: the span's start, the four prices, the volume and the count of trades). The start is not a
//! series: a bar's start is its report's tick less the span. The count is one (PR-72), so that the
//! table beside the chart can say it for a bar beyond the kept records; it is a number a table
//! shows and the chart does not draw.
use florn_kernel::Identity;

use crate::live::BAR_CHANNEL;

/// A `bar` report's drawn fields: the series index and the field's byte offset in the report.
/// Open, high, low and close are `s64` (prices in steps), the volume and the count `u64`.
const BAR: [(u8, usize, bool); 6] = [
    (6, 8, true),
    (7, 16, true),
    (8, 24, true),
    (9, 32, true),
    (10, 40, false),
    (11, 48, false),
];

/// The series of a report the venue committed: none for any other actor or channel.
/// What the display carries (the trait's float): **this file is the one place the market's code names
/// a float**, the display conversion of RFC 015 finding C-2 (b). Nothing else of the crate may.
pub(crate) type Shown = f64;

pub(crate) fn display_series(
    venue: Option<Identity>,
    actor: Identity,
    channel: u32,
    payload: &[u8],
) -> Vec<(u8, Shown)> {
    if venue != Some(actor) || channel != BAR_CHANNEL {
        return Vec::new();
    }
    BAR.iter()
        .filter_map(|&(index, offset, signed)| {
            let bytes: [u8; 8] = payload.get(offset..offset + 8)?.try_into().ok()?;
            let value = if signed {
                i64::from_le_bytes(bytes) as f64
            } else {
                u64::from_le_bytes(bytes) as f64
            };
            Some((index, value))
        })
        .collect()
}

#[cfg(test)]
mod tests;
