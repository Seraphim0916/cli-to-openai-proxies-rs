<div align="center">

# cli-to-openai-proxies-rs

<img src="docs/hero.zh-CN.png" alt="cli-to-openai-proxies 在回环接口上，把 OpenAI 风格 chat completions 请求中的模型名映射到本地的命令行程序" width="820"/>

[![license](https://img.shields.io/badge/license-MIT-blue)](LICENSE)
![rust](https://img.shields.io/badge/rust-edition%202024-orange)
![platform](https://img.shields.io/badge/platform-unix-lightgrey)

[English](README.md) · [繁體中文](README.zh-TW.md) · **简体中文** · [日本語](README.ja.md) · [한국어](README.ko.md)

</div>

## cli-to-openai-proxies-rs 是什么？

cli-to-openai-proxies-rs 是面向 Unix 的回环 HTTP 适配器。每个 profile 把一个模型名映射到一个本地可执行文件和一组参数，让使用 OpenAI chat completions 协议的客户端，可以直接与同一台机器上的命令行程序对话。服务器只实现该协议的纯文本子集，并且绝不会自己执行工具请求。

## 快速上手

这个示例不需要监听端口、不需要模型账号，也不需要网络连接。它让一个请求走过与 HTTP 服务器相同的路由器，并用 `/bin/cat` 充当真正的 CLI。

```sh
# 1. 构建（Rust 2024 edition）
cargo build --locked

# 2. 把 `claude` 这个 profile 指向本地的 echo
export PROXY_CONFIG="$PWD/example.toml"
export PROXY_CLAUDE_PROGRAM=/bin/cat PROXY_CLAUDE_ARGS='[]'

# 3. 不打开端口，直接发送一个请求
echo '{"model":"claude","messages":[{"role":"user","content":"Hello"}]}' |
  target/debug/cli-to-openai-proxies-rs --once
```

不带任何参数运行，就会在 `127.0.0.1` 上提供 HTTP 服务，默认端口是 8080。

> 本机上的调用方可以用你的用户权限运行配置好的程序，所以请只搭配可信的客户端和可执行文件。真正的 CLI profile 可能会把数据发送给服务提供商，并产生费用。

## 启动方式与环境变量

```text
cli-to-openai-proxies-rs [--once]
```

| 参数 | 说明 |
|---|---|
| *（不带参数）* | 在 `127.0.0.1` 的 `PROXY_PORT` 端口提供 HTTP 服务。 |
| `--once` | 从 stdin 读取一个 chat completions 请求，把响应写到 stdout 后退出。状态码不是成功时，退出码为非 0。 |

| 变量 | 默认值 | 说明 |
|---|---|---|
| `PROXY_CONFIG` | 内置设置 | TOML 配置文件的路径。 |
| `PROXY_PORT` | `8080` | HTTP 监听端口。 |
| `PROXY_<NAME>_PROGRAM` | — | 覆盖某个 profile 的程序；`<NAME>` 是 profile 名称的大写形式。 |
| `PROXY_<NAME>_ARGS` | — | 用 JSON 字符串数组覆盖该 profile 的参数。 |

## 配置

内置设置与 [example.toml](example.toml) 一致：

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

| 键 | 默认值 | 说明 |
|---|---|---|
| `concurrency` | `2` | 可以同时运行的请求数。 |
| `queue` | `4` | 可以排队等待槽位的调用方数量。 |
| `dedup_ms` | `2000` | 同一组 profile 和提示成功之后，多长时间内会被当作重复而拒绝。 |
| `timeout_ms` | `120000` | 每个请求的执行期限，从获得槽位之后开始计算。 |
| `profiles` | 四个内置 profile | 只要设置这个表，就会整体替换内置的 profile。 |

未知的键会被拒绝。

每个程序都会从 stdin 收到一份标注了角色的对话记录；如果某个参数整个就是 `{prompt}`，文本就会改为放进参数列表，这样其他进程可能看得到内容。参数按字面传递，不经过 shell。请根据你安装的 CLI 版本，选择会输出纯 UTF-8 文本的参数。

## HTTP API

| 方法 | 路径 | 结果 |
|---|---|---|
| GET | `/health` | 进程健康状态。 |
| GET | `/v1/models` | 已配置的 profile。 |
| GET | `/v1/usage` | 本地的 `started`、`completed`、`failed`、`active` 请求计数。 |
| POST | `/v1/chat/completions` | JSON 响应；带 `stream: true` 时改用 server-sent events。 |

请求必须包含 `model`（profile 名称）和非空的 `messages` 数组。每条消息有字符串类型的 `role`（`system`、`developer`、`user`、`assistant` 或 `tool`）和字符串类型的 `content`。可选的 `tools` 会一并写入对话记录。

**工具调用。** 解析器会从程序的输出中识别一个或多个 `<tool_call>{"name":"lookup","arguments":{"x":1}}</tool_call>` 块，即使标签或 UTF-8 字符被拆在两次读取之间也能识别。这些块会以 `tool_calls` 返回，结束原因是 `tool_calls`。格式不正确的块则保留在文本中。

**流式输出。** SSE 依次发送增量内容、结束原因和 `[DONE]`。流式过程中失败时，会先发送一条错误事件，再发送 `[DONE]`。

| 状态码 | 含义 |
|---|---|
| `400` | `messages` 为空，或使用了不支持的角色。 |
| `404` | 没有这个模型。 |
| `409` | 同一组 profile 和提示重复了：前一个还在运行，或距离成功还不到 `dedup_ms`。 |
| `429` | 队列已满。响应带有 `Retry-After: 1`。 |
| `502` | 程序无法启动，或运行失败。 |
| `504` | 超过执行期限。 |

图片、采样参数、费用估算和自动执行工具，都不在这个接口的范围内。

## 上限与清理

- 两个信号量分别限制运行中的请求数和排队的调用方数量。
- 在正常的并发量下，近期记录最多保留 4096 条摘要。失败的请求可以立即重试。
- 客户端断开或超时的时候，子进程会被丢弃，它所在的 Unix 进程组也会被终止。自行脱离进程组的程序不在这个机制的管辖范围内。
- 每次调用的输出上限是 8 MiB。程序的 stderr 会被丢弃。

## 开发

```sh
cargo test --locked
```

测试覆盖内存中的请求、进程清理和解析器，使用本地的测试替身，不绑定任何端口。这个 crate 禁用 `unsafe`。

## 许可证

MIT 许可证，详见 [LICENSE](LICENSE)。
