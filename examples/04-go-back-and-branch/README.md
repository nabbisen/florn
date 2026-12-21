# 4. Go back and branch

You will stop the motor lab at a moment and continue it, go back past a change you made, and then try a different future from the same moment: a branch. The first half is in the browser, the second in a terminal.

## In the browser

Start the application (`florn app`) and choose **Motor control: a PID loop holds a speed**.

1. **Make a change.** Type `1s` in **Go to a tick or a time** and press **Go to…**: the run stops at one second. Choose `sp` (the set point) in the **Actors** list, type `150rad/s` in the box of the panel at the right and press **Set**, and press **Run**. The speed climbs from 100 to 150. The change is listed under **Interventions**, with the instant at which it was applied.
2. **Go back.** Type `0.5s` and press **Go to…**. The application says first that going back discards what came after, and what it will undo: your change. Confirm. The run is at half a second; the change is now listed as **Undone by going back**, with its instant, and two buttons: **Re-apply at its instant** and **Discard**. Press **Re-apply at its instant**, and run to the end: the same run as before. Press **Discard** instead, and the run goes on at 100.
3. **Branch.** Go to `2s`, and in the inspector press **Branch from here**. A new run starts from this instant with the inputs so far. The inspector says **Branched from** the parent run and the instant, the timeline marks it, and the parent's record is kept under **Files**, to export or replay. Now change the set point again, to `80rad/s`, and run: the branch has a future of its own, and the parent's is untouched.

(The journeys P1 and P2 of the repository's browser checks do these steps, on the network lab, in Chromium, Firefox and WebKit. The page above is not run step by step.)

## From a terminal

A checkpoint is a moment you can return to, in a file.

```sh
florn run ../../scenarios/motor-lab.toml --modules ../../scenarios/modules --seed 1 --checkpoint-at 1000000000 --checkpoint-out at-1s.florn-checkpoint | grep -E '^(seed|chain)'
florn resume at-1s.florn-checkpoint ../../scenarios/motor-lab.toml --modules ../../scenarios/modules | grep -E '^(seed|chain)'
sed 's/value = "100rad\/s"/value = "150rad\/s"/' ../../scenarios/motor-lab.toml > motor-lab-150.toml
florn resume at-1s.florn-checkpoint motor-lab-150.toml --modules ../../scenarios/modules; echo "exit code $?"
```

1. **Run and keep a moment.** Run the motor lab at seed 1 and write a checkpoint at tick `1000000000` (one second: the lab's tick is a nanosecond) in `at-1s.florn-checkpoint`. The chain is the one of the whole run, `fa4bec8a…`.
2. **Continue from it.** `resume` starts from the file and runs to the scenario's end. **Same seed, same chain** as the run that never stopped: a checkpoint loses nothing.
3. 4. Write the copy of the scenario with the set point at `150rad/s` (as in example 2), and try to resume the same checkpoint with it. The runner **refuses**: `checkpoint.mismatch`, with the two scenarios' hashes, and the exit code is 1 (the last line). A checkpoint belongs to the scenario that made it. The same moment with another future is not a resumed run: it is a **branch**, and a branch is made as in the browser, from an instant of a run, with a change after it.

## What this shows

Going back and continuing from a moment are exact: the same inputs always arrive at the same state. A change after a moment makes a different run, and the application says so (it names the parent and the instant). Nothing is lost on the way: the parent's record is kept.

That is the end of the path. The [automation chapter](https://github.com/nabbisen/florn/blob/main/docs/src/automation.md) describes the runner's commands and the run record; [For module authors](https://github.com/nabbisen/florn/blob/main/docs/src/module-authors.md), the guests; the [market chapter](https://github.com/nabbisen/florn/blob/main/docs/src/market.md), the third domain.

**Back to** [the list](../README.md).
