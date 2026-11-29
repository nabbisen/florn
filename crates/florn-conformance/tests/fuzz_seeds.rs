//! The fuzz job's seeds for the checkpoint target (PR-55; RFC 006 rule 7): each is a file the
//! target's decoders read, none is larger than the target's `-max_len`, and between them they carry
//! the sections a checkpoint has, the circuit's state included.
use florn_conformance::seeds;
use florn_host::{ActorState, Checkpoint};

#[test]
fn every_checkpoint_seed_is_valid_and_within_the_targets_length() {
    let all = seeds::checkpoints();
    assert!(all.len() >= 12, "{} seeds", all.len());
    for (name, bytes) in &all {
        assert!(
            bytes.len() <= seeds::MAX_LEN,
            "{name}: {} bytes",
            bytes.len()
        );
        if name.ends_with(".florn-checkpoint") {
            assert!(Checkpoint::decode(bytes).is_some(), "{name} decodes");
        } else {
            assert!(ActorState::decode(bytes).is_some(), "{name} decodes");
        }
    }
}

#[test]
fn the_seeds_carry_actor_memory_and_the_circuits_state() {
    let all = seeds::checkpoints();
    let decoded = |prefix: &str| -> Vec<Checkpoint> {
        all.iter()
            .filter(|(n, _)| n.starts_with(prefix) && n.ends_with(".florn-checkpoint"))
            .map(|(_, b)| Checkpoint::decode(b).unwrap())
            .collect()
    };
    let pairs = decoded("pair-");
    assert!(
        pairs
            .iter()
            .all(|c| c.actors.len() == 2 && c.domains.is_empty())
    );
    let rc = decoded("rc-step-");
    assert!(!rc.is_empty());
    assert!(
        rc.iter().any(|c| c.domains.contains_key("circuit")),
        "a checkpoint of the plant holds the circuit's state"
    );
}

/// RFC 012 rule 29 and RFC 006 rule 7: the circuit's state in a checkpoint file is a parser of
/// untrusted bytes (the checkpoint's own decoder holds the domain's section as opaque bytes, and the
/// domain reads it at the restore). A state cut at every length, and with every byte set to every
/// value of a few, is refused or read; none is a panic.
#[test]
fn the_circuits_state_in_a_checkpoint_cut_or_flipped_is_refused_or_read_never_a_panic() {
    use florn_conformance::{circuit_scenarios, host};
    use florn_host::{Advance, Run};

    let s = circuit_scenarios::rc_step();
    let mut run = host::start(&s);
    for _ in 0..40 {
        run.advance(Advance::OneEvent);
    }
    let checkpoint = run.checkpoint().unwrap();
    let state = checkpoint.domains["circuit"].clone();
    assert!(state.len() > 100, "{} bytes of state", state.len());

    let restore = |bytes: Vec<u8>| {
        let mut c = checkpoint.clone();
        c.domains.insert("circuit".into(), bytes);
        Run::from_checkpoint(
            host::engine(),
            host::admission(),
            &mut florn_platform::FixedPlatform::default(),
            &host::domains(),
            s.manifest(),
            &s.modules(),
            &c,
            host::options(),
        )
        .is_ok()
    };
    assert!(restore(state.clone()), "the state as it was restores");
    let mut refused = 0;
    for len in 0..state.len() {
        if !restore(state[..len].to_vec()) {
            refused += 1;
        }
    }
    assert!(
        refused >= state.len() - 1,
        "a cut state is not a state: {refused} of {}",
        state.len()
    );
    for at in 0..state.len() {
        for value in [0x00, 0x01, 0x7f, 0xff] {
            let mut bytes = state.clone();
            bytes[at] = value;
            let _ = restore(bytes);
        }
    }
    // Trailing bytes are not part of the state.
    let mut longer = state.clone();
    longer.push(0);
    assert!(!restore(longer));
}

/// The fuzz job has the nightly toolchain and no wasm32 target (PR-55: the first dispatched run failed
/// there, the command having built the SDK's guests). The command runs with the kit's guest directory
/// pointing nowhere: it needs no guest of the kit's own builds.
#[test]
fn the_command_needs_no_guest_build() {
    let dir = std::env::temp_dir().join(format!("florn-fuzz-seeds-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_florn-conformance"))
        .args(["fuzz-seeds", "--out"])
        .arg(&dir)
        .env("FLORN_GUESTS", dir.join("nowhere"))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let files = std::fs::read_dir(&dir).unwrap().count();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(files >= 12, "{files} files");
}
