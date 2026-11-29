//! Seeds for the `checkpoint` fuzz target (RFC 006 rule 7; PR-55), made from the kit's own small
//! guests and the circuit's built-ins, so that every file is a few hundred KB.
//!
//! The shipped modules' memory makes a real checkpoint 1.2 to 5 MB, and from such seeds the corpus
//! the fuzz job caches grew by 350 MB in two minutes (PR-34a). The guests of `florn-test-guests`
//! have two pages of memory (128 KiB) and a scenario of the circuit without a guest has none: a
//! checkpoint of either is valid, holds every kind of section the format has (the kernel, the
//! actors' memory, globals and tables, the origins, the circuit's own state) and is small.
//!
//! `florn-conformance fuzz-seeds --out DIR` writes the files; `ci/fuzz.sh` copies them into the
//! target's corpus. A file larger than [`MAX_LEN`] would be cut off by the target's `-max_len` and
//! be no file at all, so it is not written.

use florn_host::{Advance, Options, Run, Seed};
use florn_platform::FixedPlatform;
use florn_test_guests::{Guest, ScenarioSpec, actor};

use crate::host;

/// The target's `-max_len` (ci/fuzz.sh): 512 KiB.
pub const MAX_LEN: usize = 512 * 1024;

/// The checkpoint seeds: a name and the bytes of a checkpoint file (the whole file, or one actor's
/// state, which the target decodes as well).
pub fn checkpoints() -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    // The core: guests with a stack, a table, globals and a timer, in a pair and in a ring.
    let specs = [
        (
            "pair",
            vec![actor(1, Guest::Pinger, 1), actor(2, Guest::Echo, 1)],
            vec![vec![(1, 0), (2, 0)]],
        ),
        (
            "ring",
            vec![
                actor(1, Guest::Pinger, 2),
                actor(2, Guest::Echo, 2),
                actor(3, Guest::Echo, 2),
            ],
            vec![
                vec![(1, 0), (2, 0)],
                vec![(2, 1), (3, 0)],
                vec![(3, 1), (1, 1)],
            ],
        ),
    ];
    for (name, actors, connections) in specs {
        let spec = ScenarioSpec {
            end: 400,
            tie: "by-identity",
            actors,
            connections,
            seed: 1,
        };
        for events in [0, 3, 40] {
            let engine = florn_engine_wasmtime::WasmtimeEngine::new(
                florn_engine_wasmtime::Limits::default(),
            )
            .expect("engine");
            let mut run = Run::new(
                engine,
                florn_admission::Admission::default(),
                &mut FixedPlatform::default(),
                &host::domains(),
                spec.manifest(),
                &spec.modules(),
                Seed::Given(1),
                Options::default(),
            )
            .expect("the kit's own scenario starts");
            for _ in 0..events {
                run.advance(Advance::OneEvent);
            }
            push(&mut out, &format!("{name}-{events}"), &mut run);
        }
    }
    // The circuit's: a plant with no guest, so the checkpoint is its state and nothing large
    // (RFC 012 rule 29).
    // `shipped`: no guest of the kit's own builds is needed, so that the fuzz job, which has no wasm32
    // toolchain, can run this.
    let rc = crate::circuit_scenarios::rc_step().shipped();
    for events in [0, 40, 400] {
        let mut run = host::start(&rc);
        for _ in 0..events {
            run.advance(Advance::OneEvent);
        }
        push(&mut out, &format!("rc-step-{events}"), &mut run);
    }
    out
}

fn push(
    out: &mut Vec<(String, Vec<u8>)>,
    name: &str,
    run: &mut Run<florn_engine_wasmtime::WasmtimeEngine>,
) {
    let checkpoint = run.checkpoint().expect("a checkpoint at the boundary");
    let bytes = checkpoint.encode();
    if bytes.len() <= MAX_LEN {
        out.push((format!("{name}.florn-checkpoint"), bytes));
    }
    // One actor's state: the target decodes it too.
    if let Some(state) = checkpoint.actors.values().next() {
        let bytes = state.encode();
        if bytes.len() <= MAX_LEN {
            out.push((format!("{name}.actor-state"), bytes));
        }
    }
}
