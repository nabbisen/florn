# Examples: a learning path

Four walkthroughs, in order. Each is a folder with a `README.md` (English) and a `README.ja.md` (日本語), and each starts where the one before ends.

| | What you do | You learn |
|---|---|---|
| [1. Run a lab](./01-run-a-lab/README.md) | Run a shipped scenario in the browser and from a terminal, and replay the browser's record natively | The digest: the same run gives the same fingerprint everywhere |
| [2. Change one value](./02-change-one-value/README.md) | Change a number in a scenario, then a seed | What a digest depends on, and what it does not |
| [3. Write an agent](./03-write-an-agent/README.md) | Build a small market agent as a crate of your own and run it in the market | The guest library, `admit`, and putting your module in a scenario |
| [4. Go back and branch](./04-go-back-and-branch/README.md) | Stop a run at a moment, continue it, and try a different future | Checkpoints, going back, and branching |

Every page has a Japanese twin, `README.ja.md` next to `README.md`, and so has this one: [日本語](./README.ja.md).

## What you need

- **The `florn` runner** from the release page (<https://github.com/nabbisen/florn/releases/latest>): the file for your system, made executable (`chmod +x`). The pages write the command as `florn`, so put the file in a folder on your `PATH` under that name, or write its path where a page says `florn`.
- **The shipped scenarios and modules.** They are the `scenarios` folder of the download `florn-app-<version>.tar.gz`, and of a checkout of the repository. This folder, `examples`, sits beside it in both, so every page reaches them as `../../scenarios`.
- A web browser, for the parts that use the application (`florn app` starts it; see [Getting started](https://github.com/nabbisen/florn/blob/main/docs/src/getting-started.md)).
- For example 3 only: Rust (<https://rustup.rs>) and `rustup target add wasm32-unknown-unknown`.

**Run a page's commands from its own folder.** The terminal commands of each page are the file `commands.sh` of the same folder, one command to a line, and what they print is `expected.txt`. The repository's checks run every example and compare (`ci/check-examples.sh`), so that what a page shows is what the runner does.

## The model's honesty

The market of examples 2 and 3 is a seeded model, not a real market: its prices are in an invented currency and nothing here predicts any real price.
