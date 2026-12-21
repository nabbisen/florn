#!/usr/bin/env bash
# The examples run (PR-74b): every examples/NN-name/ holds the commands of its page in commands.sh, one
# line each, and what they print in expected.txt. This runs the commands with the runner given, from a
# scratch copy of the folder (so that nothing it writes lands in the checkout), and compares what they
# print on standard output with expected.txt. Also checked, with no runner: every command of
# commands.sh is a line of the example's README.md and of its README.ja.md, and each example has both.
#
#   ci/check-examples.sh RUNNER            run every example and compare
#   ci/check-examples.sh RUNNER --record   write expected.txt from what the commands print
#   ci/check-examples.sh --pages           only the check of the pages, no runner
#
# An example with a file `normalise` holds the hash of a module the reader builds, which differs from
# machine to machine: its output is compared with every 64-digit hexadecimal number replaced by <hash>
# (expected.txt holds it so). Example 3 builds a crate: it needs the wasm32-unknown-unknown target and
# the crate's two dependencies, which this script takes from this checkout instead of crates.io.
set -euo pipefail
cd "$(dirname "$0")/.."
root="$PWD"
mode=run
runner=""
case "${1:-}" in
  --pages) mode=pages ;;
  "") echo "usage: ci/check-examples.sh RUNNER [--record] | --pages" >&2; exit 2 ;;
  *) runner="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"; [ "${2:-}" = "--record" ] && mode=record ;;
esac
failed=0
fail() { echo "FAIL $*"; failed=1; }

dirs=$(find examples -mindepth 1 -maxdepth 1 -type d | sort)
count=$(echo "$dirs" | wc -l | tr -d ' ')
[ "$count" -eq 4 ] || fail "examples/ holds $count folders, not four"
for d in $dirs; do
  for f in README.md README.ja.md commands.sh expected.txt; do
    [ -f "$d/$f" ] || fail "$d has no $f"
  done
  # Every command of the script is a line of both pages, as the reader is shown it.
  missing=$(grep -v '^[[:space:]]*\(#\|$\)' "$d/commands.sh" | while IFS= read -r line; do
    for page in README.md README.ja.md; do
      grep -qxF -- "$line" "$d/$page" 2>/dev/null || echo "FAIL $d/$page lacks the command: $line"
    done
  done)
  if [ -n "$missing" ]; then echo "$missing"; failed=1; fi
  # A page links only files that are there.
  for page in README.md README.ja.md; do
    [ -f "$d/$page" ] || continue
    broken=$( { grep -o '\](\.\.\{0,1\}/[^)]*)' "$d/$page" || true; } | tr -d ']()' | sed 's/#.*//' | while read -r link; do
      [ -e "$d/$link" ] || echo "FAIL $d/$page links $link, which is not there"
    done)
    if [ -n "$broken" ]; then echo "$broken"; failed=1; fi
  done
done
[ -f examples/README.md ] && [ -f examples/README.ja.md ] || fail "examples/ lacks its README.md or README.ja.md"
for page in README.md README.ja.md; do
  [ -f "examples/$page" ] || continue
  broken=$( { grep -o '\](\.\{0,2\}/[^)]*)' "examples/$page" || true; } | tr -d ']()' | sed 's/#.*//' | while read -r link; do
    [ -e "examples/$link" ] || echo "FAIL examples/$page links $link, which is not there"
  done)
  if [ -n "$broken" ]; then echo "$broken"; failed=1; fi
done
# The crate that example 3 shows is the crate it builds: the first Rust block of each page is src/lib.rs.
for d in $dirs; do
  lib="$d/dip-buyer/src/lib.rs"
  [ -f "$lib" ] || continue
  for page in README.md README.ja.md; do
    [ -f "$d/$page" ] || continue
    awk '/^```rust$/ {on=1; next} /^```$/ && on {exit} on {print}' "$d/$page" | cmp -s - "$lib" || fail "$d/$page does not show $lib as it is"
  done
done

if [ "$mode" != pages ]; then
  scratch=$(mktemp -d)
  trap 'rm -rf "$scratch"' EXIT
  mkdir -p "$scratch/bin" "$scratch/examples"
  ln -s "$runner" "$scratch/bin/florn"
  ln -s "$root/scenarios" "$scratch/scenarios"
  export PATH="$scratch/bin:$PATH"
  # The scratch folder is outside the checkout, so cargo would not read rust-toolchain.toml there: name the
  # toolchain it pins, which is the one that has the wasm32 target.
  pinned=$(sed -n 's/^channel *= *"\(.*\)"/\1/p' rust-toolchain.toml)
  [ -z "$pinned" ] || export RUSTUP_TOOLCHAIN="$pinned"
  for d in $dirs; do
    name=$(basename "$d")
    cp -r "$d" "$scratch/examples/$name"
    work="$scratch/examples/$name"
    # The crate of example 3 depends on crates.io; here it depends on this checkout's.
    if [ -f "$work/dip-buyer/Cargo.toml" ]; then
      sed -i.bak "s|^florn-guest = .*|florn-guest = { path = \"$root/crates/florn-guest\" }|; s|^florn-guest-market = .*|florn-guest-market = { path = \"$root/crates/florn-guest-market\" }|" "$work/dip-buyer/Cargo.toml"
      rm -f "$work/dip-buyer/Cargo.toml.bak"
    fi
    got="$scratch/$name.out"
    (cd "$work" && bash commands.sh >"$got" 2>"$scratch/$name.err") || true
    if [ -f "$d/normalise" ]; then
      sed -E 's/[0-9a-f]{64}/<hash>/g' "$got" >"$got.n" && mv "$got.n" "$got"
    fi
    if [ "$mode" = record ]; then
      cp "$got" "$d/expected.txt"
      echo "recorded $d/expected.txt ($(wc -l <"$got") lines)"
    elif diff -u "$d/expected.txt" "$got" >"$scratch/$name.diff"; then
      echo "ok    $name"
    else
      fail "$name prints something else than expected.txt:"; cat "$scratch/$name.diff"; echo "-- standard error:"; head -20 "$scratch/$name.err"
    fi
  done
fi
[ "$failed" -eq 0 ] && echo "examples: ok" || { echo "examples: FAILED"; exit 1; }
