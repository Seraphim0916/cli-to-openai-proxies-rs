# CLI to OpenAI proxies

A loopback HTTP adapter for Unix. One profile maps a model name to a local
executable and an argument vector. The server implements a text-only subset of
the OpenAI chat completions protocol. It never runs a tool request itself.

## Try a local echo

Build with `cargo build --locked` using Rust 2024. This example runs without a
listener, model account or network connection. It passes a request through
the same router as the HTTP server.

```sh
export PROXY_CONFIG="$PWD/example.toml"
export PROXY_CLAUDE_PROGRAM=/bin/cat PROXY_CLAUDE_ARGS='[]'
echo '{"model":"claude","messages":[{"role":"user","content":"Hello"}]}' |
  target/debug/cli-to-openai-proxies-rs --once
```

Run the executable without arguments for HTTP on 127.0.0.1. The default port
is 8080. Set `PROXY_PORT` to change it. Local callers can invoke the configured
programs with your user privileges. Only use trusted clients and executables.
Real CLI profiles may send data to providers and incur charges.

## Profiles and requests

The built-in profiles mirror [example.toml](example.toml). Setting the
`profiles` table replaces the built-ins. Each program receives a role-labelled
transcript via stdin unless an entire argument is `{prompt}`. That placeholder
places text in the argument list, which may be visible to other processes.
Arguments are passed literally. Use `PROXY_<NAME>_PROGRAM` and
`PROXY_<NAME>_ARGS` (a JSON string array) to override an uppercase profile name.
Choose flags that produce plain UTF-8 output for your installed CLI version.

| Method | Path | Result |
|---|---|---|
| GET | `/health` | Process health |
| GET | `/v1/models` | Configured profiles |
| GET | `/v1/usage` | Local started, completed, failed and active request counts |
| POST | `/v1/chat/completions` | JSON completion or server-sent events with `stream: true` |

Use a nonempty `messages` array of string roles and content. Optional `tools`
are included in the transcript. The parser recognizes repeated
`<tool_call>{"name":"lookup","arguments":{"x":1}}</tool_call>` blocks even
when a tag or UTF-8 character crosses reads. Malformed blocks stay in the text.
SSE sends deltas, a finish reason and `[DONE]`. Stream failures use an error
event payload followed by `[DONE]`. Images, sampling controls, billing estimates
and automatic tool execution are outside this interface.

Two semaphores bound active requests and waiting callers. Overflow returns
429 with `Retry-After: 1`. Duplicate profile and prompt pairs return 409
while active or within `dedup_ms` of success. The recent history retains up to
4096 digests under normal concurrency. Failed requests can retry. The execution
deadline starts after admission. Disconnect or timeout drops the child and
kills its Unix process group. Programs that detach from the group are beyond
this mechanism. Output is capped at 8 MiB per invocation.

Run `cargo test --locked` for in-memory requests, process cleanup and parser
tests. They use local fixtures and bind no ports.
