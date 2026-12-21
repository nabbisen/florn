florn run ../../scenarios/motor-lab.toml --modules ../../scenarios/modules --seed 1 --checkpoint-at 1000000000 --checkpoint-out at-1s.florn-checkpoint | grep -E '^(seed|chain)'
florn resume at-1s.florn-checkpoint ../../scenarios/motor-lab.toml --modules ../../scenarios/modules | grep -E '^(seed|chain)'
sed 's/value = "100rad\/s"/value = "150rad\/s"/' ../../scenarios/motor-lab.toml > motor-lab-150.toml
florn resume at-1s.florn-checkpoint motor-lab-150.toml --modules ../../scenarios/modules; echo "exit code $?"
