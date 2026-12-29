use super::*;

fn take(records: usize, tick: u64) -> Vec<Record> {
    let mut out: Vec<Record> = (0..records)
        .map(|i| Record::Sample {
            index: 0,
            actor: 0,
            value: 0.0,
            tick: i as u64,
        })
        .collect();
    out.push(Record::Instant {
        tick,
        run: 0,
        batch: 0,
    });
    out
}

fn closings(records: &[Record]) -> Vec<(u64, u16, u32)> {
    records
        .iter()
        .filter_map(|r| match *r {
            Record::Instant { tick, run, batch } => Some((tick, run, batch)),
            _ => None,
        })
        .collect()
}

#[test]
fn every_batch_has_the_next_number_of_its_display_run() {
    let mut n = Numbering::default();
    n.new_run();
    assert_eq!(closings(&n.number(take(0, 10))), [(10, 1, 0)]);
    assert_eq!(closings(&n.number(take(3, 20))), [(20, 1, 1)]);
    assert_eq!(n.position(), DisplayPosition { run: 1, batches: 2 });
    n.new_run();
    assert_eq!(closings(&n.number(take(1, 5))), [(5, 2, 0)]);
}

#[test]
fn a_long_take_is_several_batches_and_only_the_last_closes_with_the_instant_reached() {
    let mut n = Numbering::default();
    n.number(take(0, 7));
    let out = n.number(take(2 * BATCH_RECORDS + 1, 90));
    assert_eq!(out.len(), 2 * BATCH_RECORDS + 1 + 3);
    assert_eq!(closings(&out), [(7, 0, 1), (7, 0, 2), (90, 0, 3)]);
    let samples: Vec<u64> = out
        .iter()
        .filter_map(|r| match r {
            Record::Sample { tick, .. } => Some(*tick),
            _ => None,
        })
        .collect();
    assert_eq!(
        samples,
        (0..2 * BATCH_RECORDS as u64 + 1).collect::<Vec<_>>()
    );
    // A take of exactly one batch's records is one batch.
    assert_eq!(closings(&n.number(take(BATCH_RECORDS, 91))), [(91, 0, 4)]);
}

#[test]
fn nothing_is_numbered_while_the_display_is_off() {
    let mut n = Numbering::default();
    assert!(n.number(Vec::new()).is_empty());
    assert_eq!(n.position().batches, 0);
}
