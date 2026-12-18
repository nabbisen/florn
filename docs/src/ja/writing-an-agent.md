# エージェントを書く

マーケットのエージェントは、ワールド `florn:market/agent@0.1.0` のゲストです。ループを回すことも取引所に触れることもありません。送るものも聞くものも、すべて一つの `market/session` ポート上のメッセージで、どのメッセージもセッションのレイテンシーを往復それぞれにかけて届きます。`florn-guest-market`（リリース 0.5.0 で初めて公開）は、メッセージ、取引所の報告から自分の板を保ち送る前にメッセージを検査する `Session`、取引所のメッセージが届く `Agent` トレイト、ワールドとエクスポートを書く `agent!` マクロを提供します。最初にモデルの注意を読んでください。取引所とそのフローはシード付きのモデルで、実在の市場ではありません。ここでうまくいくエージェントは、実在の市場については何も示していません（[市場の章](./market.md)）。

テンプレートは[モジュール作者向け](../module-authors.md)のものと同じで、依存先の `florn-guest` を `florn-guest-market` に替えます（マクロのエクスポートが `florn-guest` の名前を使うので、並べて書きます）。ビルドも admit も同じです。出荷されている `taker` は、取引する最小のエージェントで、この章が読む例です。ソースは `crates/florn-guest-market/examples/taker.rs` で、キットのテストが、このページの写しがそれと等しいことを保ちます。

```rust
//! The taker (RFC 015 rule 14): every `period` ticks it sends a market order of `size` lots, on
//! the side its random stream says. The stream is the guest's own, drawn from the run's seed
//! (RFC 001 rule 31), so a run repeats and another seed trades differently.
// The example guests are WebAssembly modules; on another target the file is empty.
#![cfg(target_arch = "wasm32")]
#![cfg_attr(target_arch = "wasm32", no_std)]

use florn_guest_market::{ActorId, Agent, OrderKind, Session, Side, TimerId};

florn_guest_market::agent! {
    agent: Taker,
    kind: "taker",
    description: "Sends a market order every period, on the side its random stream says",
    params: [
        (period, "period", ticks, false, default = "10ms"),
        (size, "size", u64, false, default = 1),
    ],
    telemetry: [
        (1, "order", Taken, [(client_id, "client-id", u64), (buy, "buy", bool)]),
    ],
    resources: [("memory", "1MiB"), ("pending-timers", 1)]
}

struct Taker {
    period: u64,
    size: u64,
    random: florn_guest::Random,
}

impl Agent for Taker {
    fn init(_: ActorId, config: &[u8]) -> Self {
        let c = Config::decode(config);
        florn_guest::host::set_timer(0, c.period);
        Self {
            period: c.period,
            size: c.size,
            random: florn_guest::Random::host(),
        }
    }

    fn on_timer(&mut self, session: &mut Session, _: TimerId) {
        // The side is drawn at every timer, whether the order can be sent or not.
        let side = if self.random.below(2) == 0 {
            Side::Buy
        } else {
            Side::Sell
        };
        if let Ok(client_id) = session.send_order(side, OrderKind::Market, self.size) {
            Taken {
                client_id,
                buy: side == Side::Buy,
            }
            .report();
        }
        florn_guest::host::set_timer(0, self.period);
    }
}
```

**宣言が言うこと。** `kind` と `description` はマニフェストにあるエージェントの種類と一行の説明です。`params` は型と単位をもつ設定で（`period` は時間、`size` はロット数）、`Config::decode` が `Config` に読み込みます。`telemetry` は報告するもので、**整数、真偽値、テキストだけ**です。浮動小数点型のフィールドは `market.telemetry-float` で admit 時に拒否されます。市場の数は正確でなければならず、価格は呼値の数であって浮動小数点ではないからです。`resources` は必要とするものです。コアのワールドのモジュールを市場のセッションに置くと `market.not-agent` で拒否されます。モジュールはエージェントのワールド向けにビルドされていなければなりません。

**価格と数量は整数です。** 価格は銘柄の呼値の数（呼値 0.01 CR のとき `10050` は 100.50 CR）、数量はロットの数で、ライブラリのどこにも浮動小数点はありません。各セッションが最初に受け取るメッセージは銘柄と制限（`min-price`、`max-price`、`max-order`、`max-position`、`max-resting`、`max-in-flight`）で、ライブラリは `Session::info` にそれを保ちます。価格を人に見せるときは、呼値を掛けて整数演算で桁を書きます。アプリケーションと同じです。

**送る前に検査します。** `Session::send_order` と `send_cancel` は、エージェントが知っている制限に対してメッセージを検査し、記帳して送ります。`would_send` は検査だけで、`Ok` か、取引所が出すであろう理由（`size-limit`、`price-range`、`resting-limit`、`position-limit`、`in-flight`）を返します。`_unchecked` 形式は検査せずに送り、制限をわざと破るエージェントのためのものです。検査は、送って聞いたことについては正確で、それ以外については慎重です。そして**追い越されることがあります**。メッセージは往復それぞれにレイテンシーがかかるので、メッセージが途中にあるあいだに、取引所が停止し、約定し、取り消すことがあります。そのあいだに約定で使い切られた注文の取消しは `order-unknown` で拒否され、どの検査でも防げません（ラボのマーケットメーカーが出会い、ストーリーがそう言います）。

**取引所の応答の順序。** 取引所は注文に起きたことを決まった順序で伝え、自分の注文を記帳するエージェントはそれに頼ります。約定してから残りが板に載る注文には、まず `filled` が約定ごとに価格の順に届き、そのあと残りの数量の `rested` が届きます。全部約定する注文には `filled` だけが届き、最後の `filled` の `remaining` は 0 です。取引所のテストの一つが両方を示します。`crates/florn-conformance/tests/market_venue.rs` の `a_buy_across_two_levels_is_told_to_each_side_in_order_and_published_once` です。二つのエージェントが 100.10 に 3 ロット、100.20 に 4 ロットの売りを置き、三つ目が 100.20 で 10 ロットの買いを送ります。買い手には、100.10 で 3 ロットの `filled`（残り 7）、100.20 で 4 ロットの `filled`（残り 3）、そして 3 ロットの `rested` の順に届きます。売り手にはそれぞれ残り 0 の `filled` が一つ届き、ティックのあとに全員へ `market-data` が一つ届きます。同じ注文の `rested` が `filled` より先に届くと思ってはいけません。

**市場データは状態をティックに一度サンプルしたものです。** あるティックの中で最良気配、数量、直近の約定、停止の旗のどれかが変わると、取引所は次のティックの始めに、そのティックの終わりの状態の `market-data` を全エージェントに一つ送ります。一つのティックでの 10 回の変化は一つのメッセージで、**一つのティックの中で始まって終わる停止は、データには現れません**。それを伝えるのは、拒否された注文の `halted` のリジェクトだけです。取引所が何かを拒否したかを知る必要があるエージェントは、市場データではなく `rejected` を読みます。

**`throttled` の通知には決まった位置がありません。** エージェントが一つのインスタントに取引所の `max-in-flight` を超えるメッセージを送ると、残りは送られず、取引所は `throttled` メッセージを一つ送ってそれを伝えます。そのメッセージが、そのインスタントの取引所のほかのメッセージの中のどこに来るかは、頼ってはいけません。何を送ったかを知る必要があるエージェントは、ライブラリが保つ自分の `Session`（`in_flight`、`not_sent`）を読みます。

**実行とテスト。** `scenarios/market-lab.toml` のように、モジュールを取引所の上にシナリオで置きます。各セッションのポートをもつ `market/venue` 組み込みアクターを一つ、各エージェントにはそのモジュールのアクターとポート、`latency` と制限をもつ接続、パラメーターを置きます。`florn admit` がマニフェストを示し、出荷されたシナリオの記録されたダイジェストが、実行が繰り返されることを示します。`market_listener`（聞くだけ）から `agent_fault`（トラップし、シナリオの方針で注文を捨てるか実行を止める）までの例の一覧は `crates/florn-guest-market/README.md` にあります。
