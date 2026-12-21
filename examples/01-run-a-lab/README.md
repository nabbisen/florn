# 1. Run a lab

You will run one scenario twice, in the browser and from a terminal, and see that it is the same run: the same fingerprint, which the runner can check against a record the browser made.

Open a terminal in this folder (`examples/01-run-a-lab`). The `florn` command is the runner (see [the list of what you need](../README.md#what-you-need)).

## In the browser

1. Start the application: `florn app`, and open <http://127.0.0.1:8765/> ([Getting started](https://github.com/nabbisen/florn/blob/main/docs/src/getting-started.md) has the steps, and says what to do on Windows).
2. Under **Learning labs** choose **Motor control: a PID loop holds a speed**, and press **Run**. The lab opens as fast as possible, so the status line says "ended" a moment later. The plot shows the motor's speed rising, overshooting a little and settling at 100 rad/s; at one second a load is added and the speed dips and recovers.
3. Under **Files**, press **Export run record…**. The preview says what the file will hold: the run's inputs and its trace, never a payload unless you kept them. Save the file in this folder as `browser.florn-run`.

## From a terminal

```sh
florn run ../../scenarios/motor-lab.toml --modules ../../scenarios/modules --seed 1
sed -n '/^\[runs."motor-lab"\]/,/^$/p' ../../scenarios/digests.toml
florn replay motor-lab.florn-run ../../scenarios/motor-lab.toml --modules ../../scenarios/modules
```

The first command runs the same scenario with the seed `1`, and prints a summary. The line to look at is the `chain`: a fingerprint of everything that happened in the run, in order. It writes the run record `motor-lab.florn-run` in the folder you are in.

The second command prints what the project recorded for this scenario in `scenarios/digests.toml`, which the project's own checks compare on three kinds of computer. **The `chain` there is the one you got.** It is also the one the browser got, whatever the browser and the computer.

The third command replays the record: it runs the scenario again from the inputs the record holds, and compares the fingerprint at every point the record kept. It prints `replay = matched`.

Now replay the browser's record in the same way:

```sh
florn replay browser.florn-run ../../scenarios/motor-lab.toml --modules ../../scenarios/modules
```

It prints `replay = matched` too: a run made inside a web page, re-executed by a native program, with the same fingerprint. (This command is not in `commands.sh`: the file is the one you exported.)

## What this shows

The run does not depend on the computer, the browser or how fast it was paced: the same scenario at the same seed always gives the same chain. That is what the rest of the examples use: when you change something and the chain changes, the change is the reason.

**Next:** [2. Change one value](../02-change-one-value/README.md).
