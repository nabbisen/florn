florn run ../../scenarios/motor-lab.toml --modules ../../scenarios/modules --seed 1
sed -n '/^\[runs."motor-lab"\]/,/^$/p' ../../scenarios/digests.toml
florn replay motor-lab.florn-run ../../scenarios/motor-lab.toml --modules ../../scenarios/modules
