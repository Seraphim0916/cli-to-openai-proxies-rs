<div align="center">

# cli-to-openai-proxies-rs

<img src="docs/hero.zh-TW.png" alt="cli-to-openai-proxies 在 loopback 介面上，把 OpenAI 風格 chat completions 請求裡的模型名稱對應到本機的命令列程式" width="820"/>

[![license](https://img.shields.io/badge/license-MIT-blue)](LICENSE)
![rust](https://img.shields.io/badge/rust-edition%202024-orange)
![platform](https://img.shields.io/badge/platform-unix-lightgrey)

[English](README.md) · **繁體中文** · [简体中文](README.zh-CN.md) · [日本語](README.ja.md) · [한국어](README.ko.md)

</div>

## cli-to-openai-proxies-rs 是什麼？

cli-to-openai-proxies-rs 是給 Unix 用的 loopback HTTP 轉接器。每個 profile 把一個模型名稱對應到一支本機執行檔和一組引數，讓會講 OpenAI chat completions 協定的用戶端，可以直接和同一台機器上的命令列程式對話。伺服器只實作這套協定的純文字子集，而且絕不會自己執行工具請求。

## 快速上手

這個範例不需要開監聽埠、不需要模型帳號，也不需要網路連線。它讓一個請求走過和 HTTP 伺服器相同的路由器，並用 `/bin/cat` 充當真正的 CLI。

```sh
# 1. 建置（Rust 2024 edition）
cargo build --locked

# 2. 把 `claude` 這個 profile 指到本機的 echo
export PROXY_CONFIG="$PWD/example.toml"
export PROXY_CLAUDE_PROGRAM=/bin/cat PROXY_CLAUDE_ARGS='[]'

# 3. 不開連接埠，直接送出一個請求
echo '{"model":"claude","messages":[{"role":"user","content":"Hello"}]}' |
  target/debug/cli-to-openai-proxies-rs --once
```

不帶任何引數執行，就會在 `127.0.0.1` 上提供 HTTP 服務，預設連接埠是 8080。

> 本機上的呼叫端可以用你的使用者權限執行設定好的程式，所以請只搭配可信任的用戶端和執行檔。真正的 CLI profile 可能會把資料送給供應商，並產生費用。

## 啟動方式與環境變數

```text
cli-to-openai-proxies-rs [--once]
```

| 引數 | 說明 |
|---|---|
| *（不帶引數）* | 在 `127.0.0.1` 的 `PROXY_PORT` 連接埠提供 HTTP 服務。 |
| `--once` | 從 stdin 讀一個 chat completions 請求，把回應寫到 stdout 後結束。狀態碼不是成功時，結束碼為非 0。 |

| 變數 | 預設值 | 說明 |
|---|---|---|
| `PROXY_CONFIG` | 內建設定 | TOML 設定檔的路徑。 |
| `PROXY_PORT` | `8080` | HTTP 監聽的連接埠。 |
| `PROXY_<NAME>_PROGRAM` | — | 覆寫某個 profile 的程式；`<NAME>` 是 profile 名稱的大寫。 |
| `PROXY_<NAME>_ARGS` | — | 用 JSON 字串陣列覆寫該 profile 的引數。 |

## 設定

內建設定和 [example.toml](example.toml) 一樣：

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

| 鍵 | 預設值 | 說明 |
|---|---|---|
| `concurrency` | `2` | 可以同時執行的請求數。 |
| `queue` | `4` | 可以排隊等槽位的呼叫端數量。 |
| `dedup_ms` | `2000` | 同一組 profile 和提示成功之後，多久之內會被當成重複而拒絕。 |
| `timeout_ms` | `120000` | 每個請求的執行期限，從取得槽位之後開始算。 |
| `profiles` | 四個內建 profile | 只要設定這個表格，就會整個取代內建的 profile。 |

不認得的鍵會被拒絕。

每支程式都會從 stdin 收到一份標了角色的對話紀錄；如果有某個引數整個就是 `{prompt}`，文字就會改放進引數列，這樣其他行程可能看得到內容。引數會照字面傳遞，不經過 shell。請依你安裝的 CLI 版本，挑選會輸出純 UTF-8 文字的旗標。

## HTTP API

| 方法 | 路徑 | 結果 |
|---|---|---|
| GET | `/health` | 行程健康狀態。 |
| GET | `/v1/models` | 已設定的 profile。 |
| GET | `/v1/usage` | 本機的 `started`、`completed`、`failed`、`active` 請求計數。 |
| POST | `/v1/chat/completions` | JSON 回應；帶 `stream: true` 時改用 server-sent events。 |

請求必須有 `model`（profile 名稱）和不是空的 `messages` 陣列。每則訊息有字串型別的 `role`（`system`、`developer`、`user`、`assistant` 或 `tool`）和字串型別的 `content`。選填的 `tools` 會一併寫進對話紀錄。

**工具呼叫。** 解析器會從程式的輸出裡辨識一個或多個 `<tool_call>{"name":"lookup","arguments":{"x":1}}</tool_call>` 區塊，就算標籤或 UTF-8 字元被拆在兩次讀取之間也認得出來。這些區塊會以 `tool_calls` 回傳，結束原因是 `tool_calls`。格式不對的區塊則留在文字裡。

**串流。** SSE 會依序送出增量內容、結束原因和 `[DONE]`。串流途中失敗時，會先送出一筆錯誤事件，再送 `[DONE]`。

| 狀態碼 | 意義 |
|---|---|
| `400` | `messages` 是空的，或用了不支援的角色。 |
| `404` | 沒有這個模型。 |
| `409` | 同一組 profile 和提示重複了：前一個還在執行，或距離成功還不到 `dedup_ms`。 |
| `429` | 佇列已滿。回應會帶 `Retry-After: 1`。 |
| `502` | 程式無法啟動，或執行失敗。 |
| `504` | 超過執行期限。 |

圖片、取樣參數、費用估算和自動執行工具，都不在這個介面的範圍內。

## 上限與清理

- 兩個號誌分別限制執行中的請求數和排隊的呼叫端數量。
- 在正常的並行量下，近期紀錄最多保留 4096 筆摘要。失敗的請求可以馬上重試。
- 用戶端斷線或逾時的時候，子行程會被捨棄，它所屬的 Unix 行程群組也會被終止。自己脫離群組的程式不在這個機制的管轄範圍內。
- 每次呼叫的輸出上限是 8 MiB。程式的 stderr 會被丟棄。

## 開發

```sh
cargo test --locked
```

測試涵蓋記憶體內的請求、行程清理和解析器，使用本機的測試替身，不會綁定任何連接埠。這個 crate 禁用 `unsafe`。

## 授權

MIT 授權，詳見 [LICENSE](LICENSE)。
