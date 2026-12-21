# 2. Change one value

You will change one number in a scenario and see the chain change, then change the seed and see it change again, and run each twice to see that nothing else matters.

Open a terminal in this folder (`examples/02-change-one-value`). The example before gave the chain of the motor lab at seed 1: `fa4bec8a…`.

```sh
sed 's/value = "100rad\/s"/value = "150rad\/s"/' ../../scenarios/motor-lab.toml > motor-lab-150.toml
florn run ../../scenarios/motor-lab.toml --modules ../../scenarios/modules --seed 1 | grep '^chain'
florn run motor-lab-150.toml --modules ../../scenarios/modules --seed 1 | grep '^chain'
florn run motor-lab-150.toml --modules ../../scenarios/modules --seed 1 | grep '^chain'
florn run ../../scenarios/market-lab.toml --modules ../../scenarios/modules --seed 1 | grep -E '^(seed|chain)'
florn run ../../scenarios/market-lab.toml --modules ../../scenarios/modules --seed 2 | grep -E '^(seed|chain)'
```

## What each line does

1. `sed` writes a copy of the motor lab, `motor-lab-150.toml`, in which the set point constant `sp` is `150rad/s` and not `100rad/s`. Nothing else is different. (Open the copy and look for `150rad/s`: it is the only line that changed.)
2. The original scenario, seed 1: the chain of example 1, `fa4bec8a…`.
3. The copy, seed 1: **another chain**, `77ec97a8…`. The set point is part of the scenario, and the scenario is an input of the run: another input, another run, another fingerprint.
4. The copy again, seed 1: **the same chain as the line before**. Nothing about running it, when, where or how often, is an input.
5. 6. The market lab, at seed 1 and at seed 2. The market has random parts (the flow of orders, the agents' choices), all drawn from the seed; the seed is an input too, and another seed is another run (`d92da9e1…` and `e88158e5…`).

## What does not change a chain

How fast the application paces a run (the **Speed** menu), which browser or computer runs it, whether you ran it in the browser or the terminal, how many times, and when. Try it: run the motor lab in the application at two different speeds, and replay each record as in example 1: both match.

## Try

- In the copy, change the load at one second (`value = "0.02Nm"` under `[[changes]]`) and run it. Another number, another chain.
- Run the market lab at seeds 3 and 4 and compare. Which of the two followers earns more is the market chapter's question; the chain only tells you whether two runs are the same run.
- Undo the change: write the original value back, and the original chain comes back. A chain is a fingerprint of the inputs and what they did, and has no memory.

**Next:** [3. Write an agent](../03-write-an-agent/README.md).
