<div align="center">

# cli-to-openai-proxies-rs

<img src="docs/hero.ja.png" alt="cli-to-openai-proxies はループバック上で、OpenAI 互換の chat completions リクエストのモデル名をローカルのコマンドラインプログラムに対応付ける" width="820"/>

[![license](https://img.shields.io/badge/license-MIT-blue)](LICENSE)
![rust](https://img.shields.io/badge/rust-edition%202024-orange)
![platform](https://img.shields.io/badge/platform-unix-lightgrey)

[English](README.md) · [繁體中文](README.zh-TW.md) · [简体中文](README.zh-CN.md) · **日本語** · [한국어](README.ko.md)

</div>

## cli-to-openai-proxies-rs とは？

cli-to-openai-proxies-rs は、Unix 向けのループバック HTTP アダプターです。1 つのプロファイルが、モデル名をローカルの実行ファイルと引数の並びに対応付けます。これにより、OpenAI の chat completions プロトコルを話すクライアントが、同じマシン上のコマンドラインプログラムと直接やり取りできます。サーバーが実装しているのは、このプロトコルのテキスト専用サブセットです。ツールリクエストをサーバー自身が実行することはありません。

## クイックスタート

この例では、リスナーもモデルのアカウントもネットワーク接続も必要ありません。HTTP サーバーと同じルーターにリクエストを 1 件通し、本物の CLI の代わりに `/bin/cat` を使います。

```sh
# 1. ビルド（Rust 2024 エディション）
cargo build --locked

# 2. `claude` プロファイルをローカルのエコーに向ける
export PROXY_CONFIG="$PWD/example.toml"
export PROXY_CLAUDE_PROGRAM=/bin/cat PROXY_CLAUDE_ARGS='[]'

# 3. ポートを開かずにリクエストを 1 件送る
echo '{"model":"claude","messages":[{"role":"user","content":"Hello"}]}' |
  target/debug/cli-to-openai-proxies-rs --once
```

引数なしで実行すると、`127.0.0.1` で HTTP を待ち受けます。既定のポートは 8080 です。

> ローカルの呼び出し元は、設定されたプログラムをあなたのユーザー権限で実行できます。信頼できるクライアントと実行ファイルだけを使ってください。実際の CLI プロファイルは、プロバイダーにデータを送信し、料金が発生することがあります。

## 起動方法と環境変数

```text
cli-to-openai-proxies-rs [--once]
```

| 引数 | 意味 |
|---|---|
| *（なし）* | `127.0.0.1` の `PROXY_PORT` で HTTP を待ち受けます。 |
| `--once` | stdin から chat completions リクエストを 1 件読み、応答を stdout に書いて終了します。成功以外のステータスの場合、終了コードは 0 以外になります。 |

| 変数 | 既定値 | 意味 |
|---|---|---|
| `PROXY_CONFIG` | 組み込みの設定 | TOML 設定ファイルのパス。 |
| `PROXY_PORT` | `8080` | HTTP リスナーのポート。 |
| `PROXY_<NAME>_PROGRAM` | — | プロファイルのプログラムを上書きします。`<NAME>` はプロファイル名を大文字にしたものです。 |
| `PROXY_<NAME>_ARGS` | — | そのプロファイルの引数を JSON の文字列配列で上書きします。 |

## 設定

組み込みの設定は [example.toml](example.toml) と同じ内容です。

```toml
concurrency = 2
queue = 4
dedup_ms = 2000
timeout_ms = 120000

[profiles.claude]
program = "claude"
args = ["-p"]

[profiles.codex]
program = "codex"
args = ["exec", "-"]

[profiles.gemini]
program = "gemini"
args = ["-p", "{prompt}"]

[profiles.agy]
program = "agy"
args = ["--print", "{prompt}"]
```

| キー | 既定値 | 意味 |
|---|---|---|
| `concurrency` | `2` | 同時に実行できるリクエスト数。 |
| `queue` | `4` | スロットの空きを待てる呼び出し元の数。 |
| `dedup_ms` | `2000` | 成功したプロファイルとプロンプトの組を、重複として拒否し続ける時間。 |
| `timeout_ms` | `120000` | リクエストごとの実行期限。受け付けられた時点から計測します。 |
| `profiles` | 組み込みの 4 つ | このテーブルを設定すると、組み込みのプロファイルはすべて置き換えられます。 |

未知のキーは拒否されます。

各プログラムには、ロールのラベルが付いた会話の記録が stdin で渡されます。ただし、引数のどれかが `{prompt}` だけで構成されている場合は、テキストが引数リストに入ります。この場合、ほかのプロセスから内容が見える可能性があります。引数はシェルを介さず、文字どおりに渡されます。インストールされている CLI のバージョンに合わせて、プレーンな UTF-8 を出力するフラグを選んでください。

## HTTP API

| メソッド | パス | 結果 |
|---|---|---|
| GET | `/health` | プロセスの稼働状態。 |
| GET | `/v1/models` | 設定されているプロファイル。 |
| GET | `/v1/usage` | ローカルで数えたリクエスト数（`started`、`completed`、`failed`、`active`）。 |
| POST | `/v1/chat/completions` | JSON の応答。`stream: true` の場合は server-sent events。 |

リクエストには `model`（プロファイル名）と、空でない `messages` 配列が必要です。各メッセージは、文字列の `role`（`system`、`developer`、`user`、`assistant`、`tool` のいずれか）と文字列の `content` を持ちます。`tools` は省略可能で、指定すると会話の記録に含められます。

**ツール呼び出し。** パーサーは、プログラムの出力に含まれる `<tool_call>{"name":"lookup","arguments":{"x":1}}</tool_call>` ブロックを、いくつあっても認識します。タグや UTF-8 の文字が読み取りの境界をまたいでいても問題ありません。認識したブロックは `tool_calls` として返され、終了理由は `tool_calls` になります。形式が正しくないブロックは、テキストとしてそのまま残ります。

**ストリーミング。** SSE では、差分、終了理由、`[DONE]` の順に送信します。ストリームの途中で失敗した場合は、エラーイベントのペイロードに続けて `[DONE]` を送ります。

| ステータス | 意味 |
|---|---|
| `400` | `messages` が空、または対応していないロール。 |
| `404` | 未知のモデル。 |
| `409` | プロファイルとプロンプトの組が重複している（実行中、または成功から `dedup_ms` 以内）。 |
| `429` | キューが満杯。応答に `Retry-After: 1` が付きます。 |
| `502` | プログラムを起動できない、またはプログラムが失敗した。 |
| `504` | 実行期限を過ぎた。 |

画像、サンプリングの制御、課金額の見積もり、ツールの自動実行は、このインターフェースの対象外です。

## 上限と後始末

- 2 つのセマフォが、実行中のリクエスト数と待機中の呼び出し元の数をそれぞれ制限します。
- 通常の同時実行数であれば、直近の履歴として最大 4096 件のダイジェストを保持します。失敗したリクエストはすぐに再試行できます。
- クライアントの切断やタイムアウトが起きると、子プロセスを破棄し、その Unix プロセスグループを kill します。グループから離脱するプログラムには、この仕組みは及びません。
- 出力は 1 回の呼び出しにつき 8 MiB までです。プログラムの stderr は破棄されます。

## 開発

```sh
cargo test --locked
```

テストは、インメモリのリクエスト、プロセスの後始末、パーサーを確認します。ローカルのフィクスチャを使い、ポートはバインドしません。このクレートは `unsafe` を禁止しています。

## ライセンス

MIT ライセンスです。[LICENSE](LICENSE) をご覧ください。
