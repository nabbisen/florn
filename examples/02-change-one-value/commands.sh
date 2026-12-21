sed 's/value = "100rad\/s"/value = "150rad\/s"/' ../../scenarios/motor-lab.toml > motor-lab-150.toml
florn run ../../scenarios/motor-lab.toml --modules ../../scenarios/modules --seed 1 | grep '^chain'
florn run motor-lab-150.toml --modules ../../scenarios/modules --seed 1 | grep '^chain'
florn run motor-lab-150.toml --modules ../../scenarios/modules --seed 1 | grep '^chain'
florn run ../../scenarios/market-lab.toml --modules ../../scenarios/modules --seed 1 | grep -E '^(seed|chain)'
florn run ../../scenarios/market-lab.toml --modules ../../scenarios/modules --seed 2 | grep -E '^(seed|chain)'
