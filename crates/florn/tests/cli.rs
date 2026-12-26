//! The headless runner end to end (RFC 005 rule 31; AC-005; AUTO-001, AUTO-002): `admit` on a
//! module without a manifest and on a guest; `run` prints the chain and writes the record; the
//! record `replay`s to a match and a second `run` with the same seed prints the same chain;
//! `probe` prints the capacity.
use std::path::{Path, PathBuf};
use std::process::Command;

use florn_test_guests::{Guest, ScenarioSpec, actor};

fn florn() -> Command {
    Command::new(env!("CARGO_BIN_EXE_florn"))
}

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("florn-run-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn write_scenario(d: &Path) -> (PathBuf, PathBuf) {
    let spec = ScenarioSpec {
        end: 3_000,
        tie: "by-seed",
        actors: vec![actor(1, Guest::Pinger, 1), actor(2, Guest::Echo, 1)],
        connections: vec![vec![(1, 0), (2, 0)]],
        seed: 5,
    };
    let scenario = d.join("two.toml");
    std::fs::write(&scenario, spec.text()).unwrap();
    let modules = d.join("modules");
    std::fs::create_dir_all(&modules).unwrap();
    for (name, bytes) in spec.modules() {
        std::fs::write(modules.join(format!("{name}.wasm")), bytes).unwrap();
    }
    (scenario, modules)
}

fn value<'a>(stdout: &'a str, key: &str) -> Option<&'a str> {
    stdout
        .lines()
        .find_map(|l| l.strip_prefix(&format!("{key} = ")))
}

#[test]
fn ac_005_admit_prints_the_refusal_or_the_manifest() {
    let d = dir("admit");
    // A valid guest of the core world without its two custom sections.
    let bare = d.join("bare.wasm");
    std::fs::write(&bare, wat::parse_str(Guest::Echo.wat()).unwrap()).unwrap();
    let out = florn()
        .args(["admit", bare.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains(
            "error: module.manifest-missing: The module has no contract identity section."
        ),
        "{err}"
    );
    assert!(
        err.contains("error: module.manifest-missing: The module has no florn manifest section."),
        "{err}"
    );
    let echo = d.join("echo.wasm");
    std::fs::write(&echo, Guest::Echo.bytes()).unwrap();
    let out = florn()
        .args(["admit", echo.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(value(&stdout, "contract"), Some("florn:core/guest@0.1.0"));
    assert_eq!(value(&stdout, "kind"), Some("echo"));
    assert!(
        stdout.contains("port-kind p: type core/port, 0 to 8"),
        "{stdout}"
    );
    assert!(stdout.contains("param period: u64, default 10"), "{stdout}");
    assert!(stdout.contains("channel 1: r"), "{stdout}");
    assert!(stdout.contains("needs memory = 131072"), "{stdout}");
    assert_eq!(value(&stdout, "admitted").map(str::len), Some(64));
    assert!(String::from_utf8_lossy(&out.stderr).contains("info: admission.result:"));
}

#[test]
fn run_replay_and_a_second_run_agree() {
    let d = dir("run");
    let (scenario, modules) = write_scenario(&d);
    let record = d.join("two.florn-run");
    let out = florn()
        .args([
            "run",
            scenario.to_str().unwrap(),
            "--modules",
            modules.to_str().unwrap(),
            "--seed",
            "5",
            "--out",
            record.to_str().unwrap(),
            "--trace",
        ])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let chain = value(&stdout, "chain").expect("chain").to_string();
    assert_eq!(chain.len(), 64);
    assert_eq!(value(&stdout, "seed"), Some("5"));
    assert_eq!(value(&stdout, "ended"), Some("end-reached"));
    assert!(record.is_file());
    // The same inputs, the same chain (AUTO-002).
    let again = florn()
        .args([
            "run",
            scenario.to_str().unwrap(),
            "--modules",
            modules.to_str().unwrap(),
            "--seed",
            "5",
            "--out",
            d.join("again.florn-run").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(
        value(&String::from_utf8_lossy(&again.stdout), "chain"),
        Some(chain.as_str())
    );
    // Without `--seed` the run is at the file's `[seed] root`, 5 here: the same chain, and the
    // seed is printed (RFC 004 section 3.3). Another seed, given, is another chain.
    let unseeded = florn()
        .args([
            "run",
            scenario.to_str().unwrap(),
            "--modules",
            modules.to_str().unwrap(),
            "--out",
            d.join("unseeded.florn-run").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    let unseeded = String::from_utf8_lossy(&unseeded.stdout);
    assert_eq!(value(&unseeded, "seed"), Some("5"));
    assert_eq!(value(&unseeded, "chain"), Some(chain.as_str()));
    seven_is_kept(&d, &scenario, &modules, &chain);
    // Replay the record: matched, exit 0.
    let replay = florn()
        .args([
            "replay",
            record.to_str().unwrap(),
            scenario.to_str().unwrap(),
            "--modules",
            modules.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    let rs = String::from_utf8_lossy(&replay.stdout);
    assert_eq!(
        replay.status.code(),
        Some(0),
        "{}\n{}",
        rs,
        String::from_utf8_lossy(&replay.stderr)
    );
    assert_eq!(value(&rs, "replay"), Some("matched"));
    assert_eq!(value(&rs, "chain"), Some(chain.as_str()));
    assert!(
        String::from_utf8_lossy(&replay.stderr)
            .contains("info: replay.matched: The replay matched the record at every one of")
    );
    // An altered module: its bytes hash to something the scenario does not reference.
    let mut echo = std::fs::read(modules.join("echo.wasm")).unwrap();
    echo.extend_from_slice(&[0, 1, 0]); // a custom section: valid, different bytes
    let altered = d.join("altered");
    std::fs::create_dir_all(&altered).unwrap();
    std::fs::write(altered.join("echo.wasm"), echo).unwrap();
    std::fs::copy(modules.join("pinger.wasm"), altered.join("pinger.wasm")).unwrap();
    let out = florn()
        .args([
            "run",
            scenario.to_str().unwrap(),
            "--modules",
            altered.to_str().unwrap(),
            "--seed",
            "5",
            "--out",
            d.join("x.florn-run").to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("missing module:"), "{err}");
    assert!(
        err.contains("echo.wasm hashes to")
            && err.contains("which the scenario does not reference"),
        "{err}"
    );
    // Missing modules are named.
    let out = florn()
        .args(["run", scenario.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("missing module:"));
}

/// A seed given stands: the run has it, and its checkpoint and its record keep it when they are
/// resumed and replayed, whatever the file says.
fn seven_is_kept(d: &Path, scenario: &Path, modules: &Path, of_five: &str) {
    let (record, checkpoint) = (d.join("seven.florn-run"), d.join("seven.florn-checkpoint"));
    let run = |args: &[&str]| {
        let out = florn().args(args).output().unwrap();
        assert_eq!(
            out.status.code(),
            Some(0),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let (s, m) = (scenario.to_str().unwrap(), modules.to_str().unwrap());
    let seven = run(&[
        "run",
        s,
        "--modules",
        m,
        "--seed",
        "7",
        "--out",
        record.to_str().unwrap(),
        "--checkpoint-at",
        "1000",
        "--checkpoint-out",
        checkpoint.to_str().unwrap(),
    ]);
    assert_eq!(value(&seven, "seed"), Some("7"));
    let chain = value(&seven, "chain").expect("a chain");
    assert_ne!(chain, of_five);
    let again = d.join("resumed.florn-run");
    let resumed = run(&[
        "resume",
        checkpoint.to_str().unwrap(),
        s,
        "--modules",
        m,
        "--out",
        again.to_str().unwrap(),
    ]);
    assert_eq!(value(&resumed, "chain"), Some(chain), "{resumed}");
    let replayed = run(&["replay", record.to_str().unwrap(), s, "--modules", m]);
    assert_eq!(value(&replayed, "replay"), Some("matched"));
    assert_eq!(value(&replayed, "chain"), Some(chain));
}

#[test]
fn probe_prints_the_capacity_and_bad_arguments_print_usage() {
    let out = florn()
        .args(["probe", "--instances", "12", "--memory", "1024"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(value(&stdout, "instances"), Some("12"));
    assert_eq!(value(&stdout, "memory"), Some("1024"));
    assert!(value(&stdout, "engine").unwrap().starts_with("wasmtime "));
    let out = florn().args(["dance"]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).starts_with("usage:"));
    let out = florn()
        .args(["run", "x.toml", "--seed", "abc"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
}

#[test]
fn a_diverged_replay_exits_with_2() {
    let d = dir("diverged");
    let (scen, modules) = write_scenario(&d);
    let record = d.join("a.florn-run");
    let out = florn()
        .args([
            "run",
            scen.to_str().unwrap(),
            "--modules",
            modules.to_str().unwrap(),
            "--seed",
            "5",
            "--out",
            record.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    // Alter one stored chain point and write the record back.
    let read = florn_host::record::read(&std::fs::read(&record).unwrap()).unwrap();
    let mut run = read.run.clone();
    let n = run.chain.len();
    assert!(n >= 1, "the end point is always stored");
    run.chain[n - 1].1[0] ^= 1;
    let bytes = florn_host::record::write(&florn_host::record::Contents {
        run: Some(run),
        trace: None,
        payloads: None,
        log: florn_host::DiagnosticLog::default(),
        readme: None,
    })
    .unwrap();
    let altered = d.join("altered.florn-run");
    std::fs::write(&altered, bytes).unwrap();
    let out = florn()
        .args([
            "replay",
            altered.to_str().unwrap(),
            scen.to_str().unwrap(),
            "--modules",
            modules.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(
        out.status.code(),
        Some(2),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        value(&String::from_utf8_lossy(&out.stdout), "replay"),
        Some("diverged")
    );
    assert!(String::from_utf8_lossy(&out.stderr).contains("replay.diverged"));
}

#[test]
fn help_prints_the_usage_and_exits_with_0() {
    let out = florn().arg("help").output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("florn run") && text.contains("exit codes"),
        "{text}"
    );
}

/// A number with an enormous exponent is refused with the field named, and the runner never
/// builds a text of the number's size (SEC-005; RFC 004 rules 23 and 39). Before the bound,
/// `end = "1e2000000000s"` made the runner ask for two gigabytes and abort. On Linux the runner
/// runs under a 1 GiB address-space limit, so that a regression aborts instead of passing on a
/// large machine; elsewhere the limit is not available and the outcome alone is checked.
#[test]
fn a_quantity_with_an_enormous_exponent_is_refused_under_a_memory_limit() {
    let d = dir("exponent");
    let (scenario, modules) = write_scenario(&d);
    let text = std::fs::read_to_string(&scenario).unwrap();
    let huge = text
        .lines()
        .map(|l| {
            if l.starts_with("end = ") {
                "end = \"1e2000000000s\"".to_string()
            } else {
                l.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        huge.contains("1e2000000000s"),
        "the scenario's end was replaced"
    );
    let path = d.join("huge.toml");
    std::fs::write(&path, huge).unwrap();

    let args = [
        "run",
        path.to_str().unwrap(),
        "--modules",
        modules.to_str().unwrap(),
    ];
    let mut cmd = if cfg!(target_os = "linux") {
        let mut c = Command::new("sh");
        c.args([
            "-c",
            "ulimit -v 1048576; exec \"$0\" \"$@\"",
            env!("CARGO_BIN_EXE_florn"),
        ]);
        c
    } else {
        florn()
    };
    let out = cmd.args(args).output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "refused, not aborted: {err}");
    assert!(
        err.contains("quantity.out-of-range") && err.contains("time.end"),
        "the code and the field are named: {err}"
    );
    assert!(
        err.len() < 2_000,
        "the message is bounded: {} bytes",
        err.len()
    );
}

/// Zero is a whole number of ticks in every tick length (RFC 004 rule 25): a run with `end = 0` is
/// a scenario, and it ends at once with `end-reached`; the two activations of `init` at tick 0 are
/// all it holds, as those of any run that ends before its first timer.
#[test]
fn a_run_with_an_end_of_zero_ends_at_once() {
    let d = dir("zero-end");
    let (scenario, modules) = write_scenario(&d);
    let text = std::fs::read_to_string(&scenario).unwrap();
    for end in ["0s", "0ns", "0.000ms"] {
        let zero = text
            .lines()
            .map(|l| {
                if l.starts_with("end = ") {
                    format!("end = \"{end}\"")
                } else {
                    l.to_string()
                }
            })
            .collect::<Vec<_>>()
            .join("\n");
        let path = d.join("zero.toml");
        std::fs::write(&path, zero).unwrap();
        let out = florn()
            .args([
                "run",
                path.to_str().unwrap(),
                "--modules",
                modules.to_str().unwrap(),
                "--out",
                d.join("zero.florn-run").to_str().unwrap(),
            ])
            .output()
            .unwrap();
        let (stdout, stderr) = (
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr),
        );
        assert_eq!(out.status.code(), Some(0), "{end}: {stderr}");
        assert_eq!(value(&stdout, "ended"), Some("end-reached"), "{end}");
        assert_eq!(value(&stdout, "handled"), Some("0"), "{end}");
        assert_eq!(value(&stdout, "records"), Some("2"), "{end}: the two inits");
    }
}
