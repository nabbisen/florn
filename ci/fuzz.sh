#!/bin/sh
# Run every fuzz target for the seconds given (RFC 006 rule 7). Needs the nightly toolchain and
# cargo-fuzz. Exits non-zero when a target crashes, when `cargo fuzz list` fails, or when it
# lists no target: a gate that cannot fail is not a gate. A crash leaves its input under
# fuzz/artifacts/<target>/, which CI uploads.
#
# Dictionaries: a file fuzz/dictionaries/<target>.dict is given to that target.
#
# Seeds: a fuzzer that starts from nothing spends its time on a format's grammar and seldom
# reaches a field (PR-34: the allocation of PR-32 was found in one of two seeded runs of 180
# seconds and in none of the unseeded). The manifest target starts from the shipped scenarios; the
# run.toml and record targets from files the runner makes of them (ci/fuzz-seeds.sh).
# Seeds are copied into the target's corpus directory, the one CI caches; never give a project
# directory as a second corpus argument, for libFuzzer writes new inputs to the first directory it
# is given. Seeds make a find likelier; they promise none. The runner is built when one of those
# two targets is about to run, or taken from $FLORN_RUNNER.
#
# The checkpoint target's seeds are made by the kit (`florn-conformance fuzz-seeds`, PR-55; built when
# the target is about to run, or taken from $FLORN_KIT) from
# its own small guests and from the circuit's plant with no guest: files of a few hundred KB. A
# checkpoint of the shipped modules holds every actor's memory and is 1.2 to 5 MB, and from such
# seeds the corpus the job caches grew by 350 MB in two minutes (PR-34a; RSS 752 MB, 83 runs a
# second), so those are not used. The module target starts from the shipped modules of
# scenarios/modules, which are valid and between 19 KB and 106 KB, and from the inputs that earlier runs
# found, kept under fuzz/seeds/module/ (a mutation of a shipped module whose contract section has a cycle
# of packages: PR-55).
#
# The market target starts from one message of each layout (fuzz/seeds/market/). The request target
# (PR-74a: what `florn app` reads from a browser) starts from requests of a browser and the forms
# its server refuses (fuzz/seeds/request/); the parser it fuzzes is the runner's own file, included by
# its path.
#
# Input length: 64 KiB, except for the run record, whose valid files reach 112 KiB (a seed longer
# than -max_len is cut off, and a cut ZIP is no file): 256 KiB; the checkpoint, whose seeds reach
# a few hundred KB: 512 KiB; the module, whose largest valid seed is 106 KB: 128 KiB; and the
# market's messages, the longest of them 64 bytes: 128 bytes; the request, whose limit is a head of
# 8,192 bytes: 16 KiB.
#
# RSS limit: every target runs under one (libFuzzer's default of 2048 MB lets an allocation of
# 1.9 GB, the size PR-32's parser bug asked for, go unseen). Measured over 60 seconds each on
# 2026-11-03 the largest peak of the eight targets was 645 MB (manifest; checkpoint 499, control
# 240, module 541, package 500, record 589, run_toml 515, trace 534), so 1024 leaves 1.6 times the
# largest and still reports an allocation of half a gigabyte or more as a finding. The restore target
# (PR-58) peaked at 541 MB over 60 seconds on 2026-12-02, the market target (PR-65) at 531 MB on
# 2026-12-05. Measure again
# when a target is added or its input length changes: run each with -print_final_stats=1 and read
# stat::peak_rss_mb.
#
# Usage: ci/fuzz.sh [seconds]
set -eu
seconds="${1:-60}"
rss_limit_mb=1024
cd "$(dirname "$0")/.."
targets=$(cargo +nightly fuzz list)
if [ -z "$targets" ]; then
  echo "FUZZ FAILURE: cargo fuzz list printed no target"
  exit 1
fi
log=$(mktemp)
seeds=""
checkpoint_seeds=""
trap 'rm -rf "$log" "$seeds" "$checkpoint_seeds"' EXIT
status=0
for target in $targets; do
  echo "== $target for ${seconds}s"
  dict=""
  if [ -f "fuzz/dictionaries/$target.dict" ]; then dict="-dict=$PWD/fuzz/dictionaries/$target.dict"; fi
  max_len=65536
  case "$target" in
    record) max_len=262144 ;;
    checkpoint) max_len=524288 ;;
    module) max_len=131072 ;;
    market) max_len=128 ;;
    request) max_len=16384 ;;
  esac
  case "$target" in
    manifest)
      mkdir -p "fuzz/corpus/$target"
      for seed in scenarios/*.toml; do
        [ "$(basename "$seed")" = digests.toml ] || cp "$seed" "fuzz/corpus/$target/"
      done
      ;;
    run_toml | record)
      if [ -z "$seeds" ]; then
        runner="${FLORN_RUNNER:-}"
        if [ -z "$runner" ]; then
          cargo build --locked --release -p florn
          runner="$PWD/target/release/florn"
        fi
        seeds=$(mktemp -d)
        ci/fuzz-seeds.sh "$runner" "$PWD/scenarios" "$seeds"
      fi
      mkdir -p "fuzz/corpus/$target"
      cp "$seeds/$target"/* "fuzz/corpus/$target/"
      ;;
    module)
      mkdir -p "fuzz/corpus/$target"
      cp scenarios/modules/*.wasm "fuzz/corpus/$target/"
      # What an earlier run found, kept as a seed for good (fuzz/seeds/<target>/).
      cp fuzz/seeds/module/* "fuzz/corpus/$target/"
      ;;
    market)
      # One well-formed message of each layout of RFC 015 rule 12.
      mkdir -p "fuzz/corpus/$target"
      cp fuzz/seeds/market/* "fuzz/corpus/$target/"
      ;;
    request)
      # Requests of a browser and the forms the server refuses (fuzz/seeds/request/).
      mkdir -p "fuzz/corpus/$target"
      cp fuzz/seeds/request/* "fuzz/corpus/$target/"
      ;;
    checkpoint)
      if [ -z "$checkpoint_seeds" ]; then
        kit="${FLORN_KIT:-}"
        if [ -z "$kit" ]; then
          cargo build --locked --release -p florn-conformance
          kit="$PWD/target/release/florn-conformance"
        fi
        checkpoint_seeds=$(mktemp -d)
        "$kit" fuzz-seeds --out "$checkpoint_seeds"
        if [ -z "$(ls "$checkpoint_seeds")" ]; then
          echo "SEED FAILURE: the kit made no checkpoint seed"
          exit 1
        fi
      fi
      mkdir -p "fuzz/corpus/$target"
      cp "$checkpoint_seeds"/* "fuzz/corpus/$target/"
      ;;
  esac
  # shellcheck disable=SC2086
  if cargo +nightly fuzz run "$target" -- -max_total_time="$seconds" -max_len="$max_len" -rss_limit_mb="$rss_limit_mb" -print_final_stats=1 $dict >"$log" 2>&1; then
    tail -3 "$log"
    # The peak, for the release notes and for the limit above (RFC 006 rule 7).
    grep -E "^stat::(number_of_executed_units|peak_rss_mb)" "$log" || true
  else
    rc=$?
    tail -40 "$log"
    echo "FUZZ FAILURE: $target exited $rc"
    status=1
  fi
done
exit "$status"
