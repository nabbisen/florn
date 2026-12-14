//! The peak memory of a go-back with 50 agents (RFC 015 rule 14's budget, checklist B-69): the
//! move back to a kept checkpoint takes an undo copy of the run as it is before it restores, so
//! for a moment the Host holds the run twice. The case measures the process's peak above the
//! level before the move, and prints the checkpoint's size. It is alone in its file because the
//! peak is the whole process's.
//!
//! The peak is read from Linux's `/proc` (`VmHWM`, reset through `clear_refs`), so the file is
//! Linux's alone. PR-72 decided the bound: the peak above the level before the move is at most
//! one and a half times the checkpoint (the undo copy is one; the checkpoint's own image is
//! read in place), the measured 1.03 with 50 agents leaving the room that allocator slack and
//! the host's growth take. Two copies at once, the defect this guards, would be 2. The
//! browser's own go-back is measured in the page (`ci/browser/market.js`, M5).
#![cfg(target_os = "linux")]

mod market_kit;

use florn_conformance::host;
use florn_host::{Advance, Options};
use market_kit::*;

/// A field of `/proc/self/status` in kibibytes.
fn status(name: &str) -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .expect("the process's status")
        .lines()
        .find_map(|l| {
            l.strip_prefix(name)?
                .trim_start_matches(':')
                .split_whitespace()
                .next()?
                .parse()
                .ok()
        })
        .unwrap_or_else(|| panic!("no {name}"))
}

#[test]
fn a_go_back_with_50_agents_peaks_within_a_few_times_the_run() {
    const MS: u64 = 1_000_000;
    let agents = (0..50)
        .map(|i| {
            shipped(
                "taker",
                &format!("t{i}"),
                MS,
                &format!("period = \"{}ns\"\nsize = 1\n", (1 + i % 5) * MS),
            )
        })
        .collect();
    let mut m = market(agents);
    m.flow = true;
    m.flow_config = "mean-gap = \"1000000ns\"\n".to_string();
    m.end = 600 * MS;
    let options = Options {
        checkpoint_interval: 0,
        checkpoint_memory: u64::MAX,
        ..host::options()
    };
    let mut run = m.start_with(options);
    run.advance(Advance::ToTick(100 * MS));
    assert!(
        run.request_checkpoint() || {
            run.advance(Advance::OneInstant);
            !run.kept().is_empty()
        }
    );
    let kept = run
        .kept()
        .last()
        .expect("a checkpoint")
        .checkpoint()
        .clone();
    let size = kept.encode().len();
    let state = kept.domains.get("market").map_or(0, Vec::len);
    run.advance(Advance::ToTick(500 * MS));
    // Reset the peak to the level now, then move back.
    std::fs::write("/proc/self/clear_refs", "5").expect("the peak is reset");
    let before = status("VmRSS");
    run.restore_in_place(&kept).expect("restores");
    let peak = status("VmHWM");
    eprintln!(
        "go-back with 50 agents: checkpoint {size} bytes ({state} of the market's), resident {before} KiB before, peak {peak} KiB during ({} KiB above)",
        peak.saturating_sub(before)
    );
    assert!(
        peak.saturating_sub(before) <= (size as u64 / 1024) * 3 / 2,
        "the peak above the run's level is within one and a half times the checkpoint"
    );
    run.run_to_end();
}
