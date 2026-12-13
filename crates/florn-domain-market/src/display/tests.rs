use super::*;

/// A `bar` report: start, open, high, low, close, volume, trades.
fn bar(start: u64, prices: [i64; 4], volume: u64, trades: u64) -> Vec<u8> {
    let mut out = start.to_le_bytes().to_vec();
    for p in prices {
        out.extend_from_slice(&p.to_le_bytes());
    }
    out.extend_from_slice(&volume.to_le_bytes());
    out.extend_from_slice(&trades.to_le_bytes());
    out
}

const VENUE: Identity = 1;

#[test]
fn a_bar_is_its_four_prices_and_its_volume_at_the_indexes_after_the_trades_fields() {
    let payload = bar(5_000, [10_000, 10_050, 9_990, 10_020], 12, 4);
    assert_eq!(
        display_series(Some(VENUE), VENUE, BAR_CHANNEL, &payload),
        [
            (6, 10_000.0),
            (7, 10_050.0),
            (8, 9_990.0),
            (9, 10_020.0),
            (10, 12.0),
            (11, 4.0)
        ]
    );
}

#[test]
fn a_price_below_zero_keeps_its_sign() {
    let payload = bar(0, [-5, -1, -9, -2], 1, 1);
    let got = display_series(Some(VENUE), VENUE, BAR_CHANNEL, &payload);
    assert_eq!(got[..4], [(6, -5.0), (7, -1.0), (8, -9.0), (9, -2.0)]);
}

#[test]
fn another_actor_another_channel_or_no_venue_draws_nothing() {
    let payload = bar(0, [1, 1, 1, 1], 1, 1);
    assert!(display_series(Some(VENUE), 2, BAR_CHANNEL, &payload).is_empty());
    assert!(display_series(Some(VENUE), VENUE, 1, &payload).is_empty());
    assert!(display_series(None, VENUE, BAR_CHANNEL, &payload).is_empty());
}

#[test]
fn a_short_report_gives_the_fields_it_has_and_never_a_guess() {
    let payload = bar(0, [1, 2, 3, 4], 5, 6);
    // Cut inside the volume: the four prices are there, the volume and the count are not.
    let got = display_series(Some(VENUE), VENUE, BAR_CHANNEL, &payload[..44]);
    assert_eq!(got.len(), 4);
    assert!(display_series(Some(VENUE), VENUE, BAR_CHANNEL, &[]).is_empty());
}

#[test]
fn a_volume_beyond_two_to_the_24th_is_the_nearest_float_and_the_front_end_marks_it() {
    // 2^24 + 1 lots is not an f32: the value the display carries is 2^24, which is why RFC 017
    // rule 3 writes "≈" before a volume from 2^24 on.
    let payload = bar(0, [1, 1, 1, 1], (1 << 24) + 1, 1);
    let got = display_series(Some(VENUE), VENUE, BAR_CHANNEL, &payload);
    assert_eq!(got[4].1 as f32, (1u64 << 24) as f32);
}
