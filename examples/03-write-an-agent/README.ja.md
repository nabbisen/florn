# 3. エージェントを書く

自分のマーケットエージェントを小さなクレートとして書き、WebAssembly のモジュールとしてビルドし、admit して、マーケットの取引所のとなりにシナリオで置き、取引するようすを見ます。これはマーケットのモデルで、実在の市場ではありません。価格は架空の通貨で、ここでエージェントがすることは、実在のどんな価格についても何も示しません。

このフォルダー（`examples/03-write-an-agent`）でターミナルを開きます。Rust とターゲット（`rustup target add wasm32-unknown-unknown`）が必要です。

## クレート

`dip-buyer/` は単独のクレート（`dip-buyer/Cargo.toml` と `dip-buyer/src/lib.rs`）です。二つのゲストライブラリ `florn-guest` と `florn-guest-market` に依存する `cdylib` です。依存は crates.io の名前で書かれています（リリース 0.5.0 で初めて公開されます）：

```toml
florn-guest = "0.5.0"
florn-guest-market = "0.5.0"
```

リポジトリのチェックアウトでは、代わりにとなりのクレートへのパスにできます（`florn-guest = { path = "../../../crates/florn-guest" }`。`florn-guest-market` も同じ）。リポジトリのこのサンプルのチェックはそうしています。ファイルの終わりの `[workspace]` テーブルが、このクレートを独立したワークスペースにしています。

エージェントのすべては `src/lib.rs` です：

```rust
//! The dip buyer: a small market agent. It watches the last trade price, which it
//! hears a latency late, and buys `size` lots at market when the price is at or below
//! `buy-below`, and sells `size` lots when it is at or above `sell-above`, never able to hold
//! more than `limit` lots either way: it counts the orders it has sent that are not yet filled
//! (`worst_position`), not only the fills it has had (`position`). Prices are counts of price
//! steps (9990 is 99.90 at a step of 0.01). Every trade it sends it reports, with the price it
//! saw and its position as its fills have made it (`filled-position`).
//
// The module is WebAssembly; on another target this file is empty, so that `cargo build` and
// `cargo test` of the crate on your own computer do nothing.
#![cfg(target_arch = "wasm32")]
#![cfg_attr(target_arch = "wasm32", no_std)]

use florn_guest_market::{ActorId, Agent, MarketData, OrderKind, Session, Side};

florn_guest_market::agent! {
    agent: DipBuyer,
    kind: "dip-buyer",
    description: "Buys at market when the last price is at or below buy-below, sells when at or above sell-above",
    params: [
        (buy_below, "buy-below", u64, false, default = 9990),
        (sell_above, "sell-above", u64, false, default = 10010),
        (size, "size", u64, false, default = 1),
        (limit, "limit", u64, false, default = 20),
    ],
    telemetry: [
        (1, "trade", Traded, [(buy, "buy", bool), (price, "price", s64), (filled_position, "filled-position", s64)]),
    ],
    resources: [("memory", "1MiB")]
}

struct DipBuyer {
    buy_below: i64,
    sell_above: i64,
    size: u64,
    limit: i64,
}

impl Agent for DipBuyer {
    fn init(_: ActorId, config: &[u8]) -> Self {
        let c = Config::decode(config);
        Self {
            buy_below: c.buy_below as i64,
            sell_above: c.sell_above as i64,
            size: c.size,
            limit: c.limit as i64,
        }
    }

    fn on_market_data(&mut self, session: &mut Session, m: &MarketData) {
        let Some(last) = m.last else { return };
        // Where the agent could end if everything it has sent, and what rests on the book, filled
        // whole: `position()` has only the fills, and an order on its way is not in it yet.
        let (lowest, highest) = session.worst_position();
        let size = self.size as i64;
        let side = if last.price <= self.buy_below && highest + size <= self.limit {
            Side::Buy
        } else if last.price >= self.sell_above && lowest - size >= -self.limit {
            Side::Sell
        } else {
            return;
        };
        // The session checks the order against the venue's limits before it is sent.
        if session.send_order(side, OrderKind::Market, self.size).is_ok() {
            Traded {
                buy: side == Side::Buy,
                price: last.price,
                filled_position: session.position(),
            }
            .report();
        }
    }
}
```

上から読みます。**`agent!`** がモジュールを宣言します。`kind`、シナリオが設定できる**パラメーター**（名前、型、既定値）、報告する**テレメトリ**（`trade` の一チャンネルで、フィールドは整数と真偽値です。マーケットの数は正確だからです）、Host に求めるものです。**`init`** はパラメーターを受け取ります。すでに `Config` に読み込まれています。**`on_market_data`** は、取引所がマーケットの状態を送ってきたときに呼ばれます。エージェントはそこで決めて、送ります。**`session.send_order`** は、まず取引所の制限に照らして注文を検査し、通れば送ります。価格は呼び値の整数倍の数です。**どのポジションを検査しているか。** `session.position()` ではありません。それはエージェントの**約定**がもたらしたものだけで、途中にある注文（取引所がまだ答えておらず、答えが届くには遅延がかかります）は入っていません。それを検査するエージェントは、同じポジションのままもう一度送り、上限を超えてしまうことがあります。検査するのは **`session.worst_position()`** です。送ったもの、板に残っているものがすべて全量約定したときに行き着く、最も低いポジションと最も高いポジションで、買いは「最も高い位置に `size` を足して `limit` 以下」のときだけ、売りは「最も低い位置から `size` を引いて `-limit` 以上」のときだけ送ります。`trade` レポートがどちらの数かは名前でわかります。`filled-position` は、この注文の前に、約定がつくったポジションです。下の実行では、エージェントは 2 ロットの買いを五回して 10 で止まり、上限を超えません。実行の記録から、到達した最も高いポジションは 10、最も低いポジションは 0 です。モジュールにはループも、時計も、自前の乱数もありません。することはすべて、送られてきたものへの答えで、だから実行は正確に繰り返されます。

## ビルド、admit、実行

```sh
cargo build --release --target wasm32-unknown-unknown --manifest-path dip-buyer/Cargo.toml
florn admit dip-buyer/target/wasm32-unknown-unknown/release/dip_buyer.wasm
sed "s/PUT-THE-MODULES-HASH-HERE/$(florn admit dip-buyer/target/wasm32-unknown-unknown/release/dip_buyer.wasm | sed -n 's/^source = //p')/" market-dip.toml > my-market-dip.toml
florn run my-market-dip.toml --module dip-buyer/target/wasm32-unknown-unknown/release/dip_buyer.wasm --seed 1 | grep -E '^(handled|records|ended)'
sed 's/buy-below = 9995/buy-below = 0/; s/sell-above = 10005/sell-above = 999999/' my-market-dip.toml > my-market-quiet.toml
florn run my-market-quiet.toml --module dip-buyer/target/wasm32-unknown-unknown/release/dip_buyer.wasm --seed 1 | grep -E '^(handled|records|ended)'
```

1. クレートを WebAssembly に**ビルド**します。モジュールは `dip-buyer/target/wasm32-unknown-unknown/release/dip_buyer.wasm` です。
2. **admit** します。ランナーが Host と同じようにモジュールを検査し、マニフェストからわかったことを表示します。契約（`florn:market/agent@0.1.0`）、種別、ポート、既定値つきのパラメーター、テレメトリのチャンネル、そして二つのハッシュです。**`source`** はあなたのモジュールのバイト列のハッシュで、シナリオはこれでモジュールを指します。（あなたのものは、ほかの誰のものとも、私のものとも違います。同じソースが別のコンピューターや別の Rust では別のバイト列になりうるからです。ビルドは、どこで何を使って作られたかを記録に残します。このサンプルがハッシュではなく、実行のすることを比べるのは、そのためです。）
3. **ハッシュをシナリオに入れます。** `market-dip.toml` は、マーケットの取引所とそのフローに、あなたのモジュールのアクター `dip` を一つ加えたもので、`sha256 = "PUT-THE-MODULES-HASH-HERE"` という仮の行があります。`sed` コマンドが、その行にあなたのハッシュを入れた `my-market-dip.toml` を書きます。
4. **動かします。** `--module` でランナーにモジュールを渡します。シナリオは `buy-below = 9995`、`sell-above = 10005`（呼び値 0.01 で 99.95 と 100.05）、`limit = 10` ロットを設定しています。
5. **取引しないエージェントでもう一度動かします。** 同じシナリオで `buy-below = 0`、`sell-above = 999999` です。`handled`、Host が処理したイベントの数を比べます。**エージェントのいる実行は 25 多く処理しました。** エージェントの五回の注文と、それぞれが引き起こすことです。フローとシードは同じですが、エージェントの取引は、そのあとフローの注文がぶつかる板を変えるので、最初の取引から価格は違ってきます。同じ市場ではなく、同じ始まりの市場です。

## 試してみる

- エージェントの取引を増減します。`my-market-dip.toml` の `buy-below`、`sell-above`、`size`、`limit` を編集してもう一度動かします。シナリオを変えるのでチェーンは変わります（サンプル 2）。どれだけしたかは `handled` でわかります。
- エージェントを変えます。`src/lib.rs` を編集してもう一度ビルドし、`florn admit` をもう一度します。`source` のハッシュはバイト列とともに変わり、シナリオは新しいものを指さなければなりません（`sed` の行がもう一度やってくれます）。
- [エージェントを書く](https://github.com/nabbisen/florn/blob/main/docs/src/ja/writing-an-agent.md)で、セッションが知っていること、取引所の答える順序、制限を読んでください。アプリケーションでの見え方はマーケットの章にあります。

**次へ：** [4. 戻って分岐する](../04-go-back-and-branch/README.ja.md)
