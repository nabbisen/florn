# Getting started

florn runs small programs (called actors) in a simulated world, one event after another, in an order that never changes: a network of routers, or a circuit with a controller. Run the same thing twice and you get the same result, on any computer and in any browser. You can watch it, step through it, go back, and change something while it runs.

Pick one of three ways in. You do not need to install Rust for the first two.

| I want to… | Path | You need |
|---|---|---|
| Try it, with pictures | [1. The learning labs in your browser](#1-the-learning-labs-in-your-browser) | A download and a web browser |
| Run a scenario from a terminal | [2. A scenario from the command line](#2-a-scenario-from-the-command-line) | A download (Linux or a Mac with an Apple chip) |
| Build it, or write my own program for it | [3. From source, and your own guests](#3-from-source-and-your-own-guests) | Rust |

All downloads are on the release page: <https://github.com/nabbisen/florn/releases/latest>.

## 1. The learning labs in your browser

1. On the release page, download the runner for your computer:

   | Your computer | File |
   |---|---|
   | Linux, Intel or AMD 64-bit | `florn-0.5.0-x86_64-unknown-linux-gnu` |
   | Linux, ARM 64-bit | `florn-0.5.0-aarch64-unknown-linux-gnu` |
   | Mac with an Apple chip | `florn-0.5.0-aarch64-apple-darwin` |

   There is no Windows file in this release: on Windows, follow the note after step 3.
2. Make it executable, in the folder where you saved it (for the Linux x86-64 file; use your file's name):

   ```sh
   chmod +x florn-0.5.0-x86_64-unknown-linux-gnu
   ```

   On a Mac, if the system will not open the file because it does not know it, open System Settings, Privacy & Security, and choose "Open Anyway" for it, or run `xattr -d com.apple.quarantine florn-0.5.0-aarch64-apple-darwin`.
3. Start the application. The runner holds it inside:

   ```sh
   ./florn-0.5.0-x86_64-unknown-linux-gnu app
   ```

   You should see:

   ```text
   florn is at http://127.0.0.1:8765/  (Ctrl+C stops it)
   ```

   It answers only on your own computer. If the port is taken, add `--port 8766` (or another number) and use that number in the next step.

   **On Windows**, or if you prefer Python, download **`florn-app-0.5.0.tar.gz`** instead, unpack it (`tar -xzf florn-app-0.5.0.tar.gz`, then `cd florn-app-0.5.0`) and start the small server in the folder, with Python 3 (3.8 or newer): `py serve.py` (on Linux and macOS, `python3 serve.py`). It prints the same line and answers the same way.
4. While florn listens, that is, while the line `florn is at http://127.0.0.1:PORT/` is the last thing it printed and you have not pressed Ctrl+C, open <http://127.0.0.1:8765/> (with the port it printed) in Chrome, Edge, Firefox or Safari. The page is served by florn itself, so it is gone when florn stops: start florn again to open it again. The page shows the florn header and, under **Learning labs** at the left, a list of scenarios. The status line at the top right ends with "cross-origin isolated: yes".
5. In the list, choose **Motor control: a PID loop holds a speed**. (The list scrolls; the motor lab is the third.) A picture of a circuit appears: a voltage source, a motor, two constants and a controller called `pid`. Read the story shown for the lab: it says what to watch.
6. Press **Run**. The lab opens as fast as possible, so the status line says "ended" a moment later.
7. The plot at the lower right shows the whole run: the motor's speed rises, overshoots a little above 100, and settles at 100 rad/s, the speed the controller was asked for. At one second a load is added, and the speed dips a little and recovers.
8. Change the speed the controller is asked for. Press **Reset**; type `1s` in the **Go to a tick or a time** box and press **Go to…**: the run stops at one second. (A number alone is a count of ticks; a time takes its unit: `250ms`, `1.9s`.) Choose `sp` (the set point) in the **Actors** list at the left, type `150rad/s` in the box of the panel at the right (scroll the panel if you need to), press **Set**, and press **Run**. The speed climbs from 100 to 150. Use **日本語** at the top to switch the language at any time.
9. When you are done, press Ctrl+C in the terminal.

The other labs work the same way: **OSPF: a ring with a chord** and **BGP: a path chosen by policy** show routers learning routes and what happens when a link goes down. After your first visit the application also starts without a network connection and says "Available offline". The [learning lab](./lab.md) chapter walks through a lab in order, and [The browser interface](./interface.md) describes every part of the screen.

## 2. A scenario from the command line

The runner is a single program with no installer. You run a scenario file and it prints a fingerprint of the run.

1. On the release page, download the runner for your computer:

   | Your computer | File |
   |---|---|
   | Linux, Intel or AMD 64-bit | `florn-0.5.0-x86_64-unknown-linux-gnu` |
   | Linux, ARM 64-bit | `florn-0.5.0-aarch64-unknown-linux-gnu` |
   | Mac with an Apple chip | `florn-0.5.0-aarch64-apple-darwin` |

   There is no Windows file in this release. On Windows use path 1's Python server, or run the Linux file inside WSL.
2. Download `florn-app-0.5.0.tar.gz` too and unpack it (`tar -xzf florn-app-0.5.0.tar.gz`): its `scenarios` folder holds the shipped scenarios and the programs they use.
3. Make the runner executable, in the folder where you saved it (for the Linux x86-64 file; use your file's name):

   ```sh
   chmod +x florn-0.5.0-x86_64-unknown-linux-gnu
   ```

   On a Mac, if the system will not open the file because it does not know it, open System Settings, Privacy & Security, and choose "Open Anyway" for it, or run `xattr -d com.apple.quarantine florn-0.5.0-aarch64-apple-darwin`.
4. Run a scenario:

   ```sh
   ./florn-0.5.0-x86_64-unknown-linux-gnu run florn-app-0.5.0/scenarios/motor-loop.toml \
       --modules florn-app-0.5.0/scenarios/modules --seed 1
   ```

   It prints notes about what happened and then a summary. The line to look at is:

   ```text
   chain = 2def5bd5cc9bfd76d797f71e16fd53e21cc18adb5dd884a132f566beb6b8c462
   ```

   The **chain** is a fingerprint of everything that happened in the run, in order. The same scenario with the same seed gives the same chain on every computer and in every browser: that is what florn promises. The file `florn-app-0.5.0/scenarios/digests.toml` lists the chain each shipped scenario must give; for `motor-loop` it is the line above. The run also writes `motor-loop.florn-run`, a record you can replay with `florn replay`, or open in the browser (path 1: the **Files** panel).
5. Try another scenario from the folder: `echo-pair.toml`, `net-link-down.toml`, `rc-step.toml`. `florn help` lists the commands.

## 3. From source, and your own guests

You need Rust (<https://rustup.rs>). To install the runner:

```sh
cargo install florn
```

To write a program of your own (a **guest**: a router, a controller, a model of a device), add the WebAssembly target once, and read the [module author's chapter](./module-authors.md), which starts from a template:

```sh
rustup target add wasm32-unknown-unknown
```

To build the browser application from a checkout of the repository, and to run the project's own checks, see [Contributing](./contributing.md) and the end of [The browser interface](./interface.md).

## Then: the examples

When the first run works, the `examples` folder of the download (`florn-app-0.5.0/examples`, and [in the repository](https://github.com/nabbisen/florn/tree/main/examples)) is a path of four walkthroughs, each in English and in Japanese: run a lab and replay the browser's record natively, change one value and see what a digest depends on, write a market agent of your own and run it, and go back and branch. Their commands are run by the project's checks, so what they show is what the runner does.

## If something goes wrong

- **The page does not load, or says it cannot start.** Check that the terminal running `florn app` (or `serve.py`) is still open, and that the address has the port it printed.
- **"Address already in use".** Another program has port 8765: start with `./florn-0.5.0-x86_64-unknown-linux-gnu app --port 8766` (or `python3 serve.py --port 8766`) and open that port. The files the page keeps for you (saved scenarios, modules, runs) are kept for one address and port: at another port they are not shown, and they are not lost; start on 8765 again to see them. Open the page only while the terminal says that florn is listening.
- **"This florn was built from source and does not hold the browser application".** You installed the runner with `cargo install florn`, which does not include the application. Use the runner of the release page, or the `florn-app` bundle and its `serve.py`.
- **Nothing seems to happen after Run.** Look at the **Speed** menu: a slow pace is for watching, and **as fast as possible** is for getting to the end.
- **The plot shows only part of the run.** You moved or zoomed it. Press **Fit** above it for the whole run.
- **A file on the release page does not open.** The release notes list the SHA-256 of every asset; compare with `sha256sum <file>` (Linux), `shasum -a 256 <file>` (Mac) or `certutil -hashfile <file> SHA256` (Windows).

## See also

[The browser interface](./interface.md), [The learning lab](./lab.md), [For automation users](./automation.md) (the runner, run records, digests, replay), [Compatibility and versions](./compatibility.md), and the release notes of [0.5.0](./releases/0.5.0.md). The rules behind it are the RFCs in the repository's `rfcs/` folder.
