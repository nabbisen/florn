#!/usr/bin/env bash
# The browser application as a bundle (RFC 005 rule 35; PR-56b): the shell, the Host's worker
# module, the kit's page, the server a person starts (ci/serve.py), the shipped scenarios and the examples, in a
# folder named for the release, as a tarball with the SHA-256 of every file inside. The release
# workflow and the CI job that checks the bundle both run this script, so that the bundle a person
# downloads is the one that was checked.
#
#   ci/bundle.sh NAME            build the shell, then write florn-app-NAME.tar.gz and
#                                florn-app-NAME.files.sha256 in the repository's root
#   ci/bundle.sh NAME --no-build the same, with the shell already built (ci/build-shell.sh)
set -euo pipefail
cd "$(dirname "$0")/.."
name="${1:?usage: ci/bundle.sh NAME [--no-build]}"
[ "${2:-}" = "--no-build" ] || ci/build-shell.sh
folder="bundle/florn-app-${name}"
rm -rf "$folder"
mkdir -p "$folder"
cp -r crates/florn-ui-web/www/. "$folder/"
cp ci/serve.py "$folder/serve.py"
mkdir -p "$folder/scenarios"
cp scenarios/*.toml "$folder/scenarios/"
cp -r scenarios/modules "$folder/scenarios/"
# The examples (PR-74b): a learning path to read and run beside the scenarios, which they reach as
# ../../scenarios. The runner does not embed them and `florn app` does not serve them.
cp -r examples "$folder/examples"
find "$folder/examples" \( -name target -o -name '*.florn-run' -o -name '*.florn-checkpoint' -o -name Cargo.lock \) -prune -exec rm -rf {} +
(cd "$folder" && find . -type f | sort | xargs sha256sum) >"bundle/florn-app-${name}.files.sha256"
tar -C bundle -czf "florn-app-${name}.tar.gz" "florn-app-${name}"
cp "bundle/florn-app-${name}.files.sha256" .
