<div align="center">

# cli-to-openai-proxies-rs

<img src="docs/hero.png" alt="cli-to-openai-proxies maps model names from an OpenAI-style chat completions request to local command-line programs on the loopback interface" width="820"/>

[![license](https://img.shields.io/badge/license-MIT-blue)](LICENSE)
![rust](https://img.shields.io/badge/rust-edition%202024-orange)
![platform](https://img.shields.io/badge/platform-unix-lightgrey)

**English** · [繁體中文](README.zh-TW.md) · [简体中文](README.zh-CN.md) · [日本語](README.ja.md) · [한국어](README.ko.md)

</div>

## What is cli-to-openai-proxies-rs?

cli-to-openai-proxies-rs is a loopback HTTP adapter for Unix. One profile maps a model name to a local executable and an argument vector, so a client that speaks the OpenAI chat completions protocol can talk to a command-line program on the same machine. The server implements a text-only subset of that protocol. It never runs a tool request itself.

## Quick start

This example needs no listener, no model account and no network connection. It passes one request through the same router as the HTTP server, with `/bin/cat` standing in for a real CLI.

```sh
# 1. Build (Rust 2024 edition)
cargo build --locked

# 2. Point the `claude` profile at a local echo
export PROXY_CONFIG="$PWD/example.toml"
export PROXY_CLAUDE_PROGRAM=/bin/cat PROXY_CLAUDE_ARGS='[]'

# 3. Send one request without opening a port
echo '{"model":"claude","messages":[{"role":"user","content":"Hello"}]}' |
  target/debug/cli-to-openai-proxies-rs --once
```

Run the executable without arguments to serve HTTP on `127.0.0.1`. The default port is 8080.

> Local callers can invoke the configured programs with your user privileges. Only use trusted clients and executables. Real CLI profiles may send data to providers and incur charges.

## Invocation and environment

```text
cli-to-openai-proxies-rs [--once]
```

| Argument | Meaning |
|---|---|
| *(none)* | Serve HTTP on `127.0.0.1` at `PROXY_PORT`. |
| `--once` | Read one chat completions request from stdin, write the response to stdout, and exit. A non-success status makes the exit code non-zero. |

| Variable | Default | Meaning |
|---|---|---|
| `PROXY_CONFIG` | built-in settings | Path to a TOML configuration file. |
| `PROXY_PORT` | `8080` | Port for the HTTP listener. |
| `PROXY_<NAME>_PROGRAM` | — | Override the program of the profile whose uppercase name is `<NAME>`. |
| `PROXY_<NAME>_ARGS` | — | Override that profile's arguments with a JSON string array. |

## Configuration

The built-in settings mirror [example.toml](example.toml):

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

| Key | Default | Meaning |
|---|---|---|
| `concurrency` | `2` | Requests that may run at once. |
| `queue` | `4` | Callers that may wait for a slot. |
| `dedup_ms` | `2000` | How long a successful profile and prompt pair is refused as a duplicate. |
| `timeout_ms` | `120000` | Execution deadline per request. It starts after admission. |
| `profiles` | four built-ins | Setting this table replaces the built-in profiles. |

Unknown keys are rejected.

Each program receives a role-labelled transcript on stdin unless an entire argument is `{prompt}`. That placeholder puts the text in the argument list instead, which may be visible to other processes. Arguments are passed literally, without a shell. Choose flags that produce plain UTF-8 output for your installed CLI version.

## HTTP API

| Method | Path | Result |
|---|---|---|
| GET | `/health` | Process health. |
| GET | `/v1/models` | Configured profiles. |
| GET | `/v1/usage` | Local `started`, `completed`, `failed` and `active` request counts. |
| POST | `/v1/chat/completions` | JSON completion, or server-sent events with `stream: true`. |

A request needs `model` (a profile name) and a non-empty `messages` array. Each message has a string `role` — `system`, `developer`, `user`, `assistant` or `tool` — and a string `content`. Optional `tools` are included in the transcript.

**Tool calls.** The parser recognizes repeated `<tool_call>{"name":"lookup","arguments":{"x":1}}</tool_call>` blocks in the program's output, even when a tag or a UTF-8 character crosses reads. They come back as `tool_calls` with the finish reason `tool_calls`. Malformed blocks stay in the text.

**Streaming.** SSE sends deltas, a finish reason and `[DONE]`. A stream failure sends an error event payload followed by `[DONE]`.

| Status | Meaning |
|---|---|
| `400` | Empty `messages`, or an unsupported role. |
| `404` | Unknown model. |
| `409` | Duplicate profile and prompt pair, while active or within `dedup_ms` of success. |
| `429` | Queue full. The response carries `Retry-After: 1`. |
| `502` | The program could not be launched or failed. |
| `504` | The execution deadline passed. |

Images, sampling controls, billing estimates and automatic tool execution are outside this interface.

## Limits and cleanup

- Two semaphores bound active requests and waiting callers.
- The recent history retains up to 4096 digests under normal concurrency. Failed requests can retry at once.
- A client disconnect or a timeout drops the child and kills its Unix process group. Programs that detach from the group are beyond this mechanism.
- Output is capped at 8 MiB per invocation. The program's stderr is discarded.

## Development

```sh
cargo test --locked
```

The tests cover in-memory requests, process cleanup and the parser. They use local fixtures and bind no ports. The crate forbids `unsafe` code.

## License

MIT. See [LICENSE](LICENSE).
