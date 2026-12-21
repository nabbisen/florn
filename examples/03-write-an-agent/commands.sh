cargo build --release --target wasm32-unknown-unknown --manifest-path dip-buyer/Cargo.toml
florn admit dip-buyer/target/wasm32-unknown-unknown/release/dip_buyer.wasm
sed "s/PUT-THE-MODULES-HASH-HERE/$(florn admit dip-buyer/target/wasm32-unknown-unknown/release/dip_buyer.wasm | sed -n 's/^source = //p')/" market-dip.toml > my-market-dip.toml
florn run my-market-dip.toml --module dip-buyer/target/wasm32-unknown-unknown/release/dip_buyer.wasm --seed 1 | grep -E '^(handled|records|ended)'
sed 's/buy-below = 9995/buy-below = 0/; s/sell-above = 10005/sell-above = 999999/' my-market-dip.toml > my-market-quiet.toml
florn run my-market-quiet.toml --module dip-buyer/target/wasm32-unknown-unknown/release/dip_buyer.wasm --seed 1 | grep -E '^(handled|records|ended)'
