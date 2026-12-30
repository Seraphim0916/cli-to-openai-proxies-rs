<div align="center">

# cli-to-openai-proxies-rs

<img src="docs/hero.ko.png" alt="cli-to-openai-proxies는 루프백 인터페이스에서 OpenAI 스타일 chat completions 요청의 모델 이름을 로컬 명령줄 프로그램에 연결한다" width="820"/>

[![license](https://img.shields.io/badge/license-MIT-blue)](LICENSE)
![rust](https://img.shields.io/badge/rust-edition%202024-orange)
![platform](https://img.shields.io/badge/platform-unix-lightgrey)

[English](README.md) · [繁體中文](README.zh-TW.md) · [简体中文](README.zh-CN.md) · [日本語](README.ja.md) · **한국어**

</div>

## cli-to-openai-proxies-rs란?

cli-to-openai-proxies-rs는 Unix용 루프백 HTTP 어댑터입니다. 프로필 하나가 모델 이름을 로컬 실행 파일과 인자 목록에 연결합니다. 그래서 OpenAI chat completions 프로토콜을 쓰는 클라이언트가 같은 머신의 명령줄 프로그램과 바로 대화할 수 있습니다. 서버는 이 프로토콜의 텍스트 전용 부분집합만 구현합니다. 도구 요청을 서버가 직접 실행하는 일은 없습니다.

## 빠른 시작

이 예제에는 리스너도, 모델 계정도, 네트워크 연결도 필요 없습니다. HTTP 서버와 같은 라우터로 요청 하나를 통과시키며, 실제 CLI 대신 `/bin/cat`을 사용합니다.

```sh
# 1. 빌드 (Rust 2024 에디션)
cargo build --locked

# 2. `claude` 프로필이 로컬 에코를 가리키게 합니다
export PROXY_CONFIG="$PWD/example.toml"
export PROXY_CLAUDE_PROGRAM=/bin/cat PROXY_CLAUDE_ARGS='[]'

# 3. 포트를 열지 않고 요청 하나를 보냅니다
echo '{"model":"claude","messages":[{"role":"user","content":"Hello"}]}' |
  target/debug/cli-to-openai-proxies-rs --once
```

인자 없이 실행하면 `127.0.0.1`에서 HTTP를 제공합니다. 기본 포트는 8080입니다.

> 로컬 호출자는 설정된 프로그램을 사용자 권한으로 실행할 수 있습니다. 신뢰할 수 있는 클라이언트와 실행 파일만 사용하세요. 실제 CLI 프로필은 제공업체로 데이터를 보내고 요금이 발생할 수 있습니다.

## 실행 방법과 환경 변수

```text
cli-to-openai-proxies-rs [--once]
```

| 인자 | 의미 |
|---|---|
| *(없음)* | `127.0.0.1`의 `PROXY_PORT` 포트에서 HTTP를 제공합니다. |
| `--once` | stdin에서 chat completions 요청 하나를 읽고 응답을 stdout에 쓴 뒤 종료합니다. 성공이 아닌 상태 코드면 종료 코드가 0이 아닙니다. |

| 변수 | 기본값 | 의미 |
|---|---|---|
| `PROXY_CONFIG` | 내장 설정 | TOML 설정 파일의 경로. |
| `PROXY_PORT` | `8080` | HTTP 리스너의 포트. |
| `PROXY_<NAME>_PROGRAM` | — | 프로필의 프로그램을 덮어씁니다. `<NAME>`은 프로필 이름을 대문자로 쓴 것입니다. |
| `PROXY_<NAME>_ARGS` | — | 해당 프로필의 인자를 JSON 문자열 배열로 덮어씁니다. |

## 설정

내장 설정은 [example.toml](example.toml)과 같습니다.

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

| 키 | 기본값 | 의미 |
|---|---|---|
| `concurrency` | `2` | 동시에 실행할 수 있는 요청 수. |
| `queue` | `4` | 슬롯을 기다릴 수 있는 호출자 수. |
| `dedup_ms` | `2000` | 성공한 프로필·프롬프트 쌍을 중복으로 보고 거부하는 시간. |
| `timeout_ms` | `120000` | 요청별 실행 기한. 요청이 받아들여진 뒤부터 계산합니다. |
| `profiles` | 내장 프로필 4개 | 이 테이블을 설정하면 내장 프로필이 통째로 대체됩니다. |

알 수 없는 키는 거부됩니다.

각 프로그램은 역할이 표시된 대화 내용을 stdin으로 받습니다. 다만 인자 하나가 통째로 `{prompt}`이면 텍스트가 인자 목록에 들어가며, 이 경우 다른 프로세스에서 내용이 보일 수 있습니다. 인자는 셸을 거치지 않고 글자 그대로 전달됩니다. 설치된 CLI 버전에 맞게 일반 UTF-8 텍스트를 출력하는 플래그를 고르세요.

## HTTP API

| 메서드 | 경로 | 결과 |
|---|---|---|
| GET | `/health` | 프로세스 상태. |
| GET | `/v1/models` | 설정된 프로필. |
| GET | `/v1/usage` | 로컬에서 센 요청 수(`started`, `completed`, `failed`, `active`). |
| POST | `/v1/chat/completions` | JSON 응답. `stream: true`이면 server-sent events. |

요청에는 `model`(프로필 이름)과 비어 있지 않은 `messages` 배열이 필요합니다. 각 메시지에는 문자열 `role`(`system`, `developer`, `user`, `assistant`, `tool` 중 하나)과 문자열 `content`가 있습니다. 선택 항목인 `tools`는 대화 내용에 함께 포함됩니다.

**도구 호출.** 파서는 프로그램 출력에 여러 번 나올 수 있는 `<tool_call>{"name":"lookup","arguments":{"x":1}}</tool_call>` 블록을 인식합니다. 태그나 UTF-8 문자가 읽기 경계에 걸쳐 있어도 인식합니다. 인식된 블록은 `tool_calls`로 반환되고 종료 사유는 `tool_calls`가 됩니다. 형식이 잘못된 블록은 텍스트에 그대로 남습니다.

**스트리밍.** SSE는 델타, 종료 사유, `[DONE]`을 차례로 보냅니다. 스트림 도중 실패하면 오류 이벤트 페이로드를 보낸 다음 `[DONE]`을 보냅니다.

| 상태 코드 | 의미 |
|---|---|
| `400` | `messages`가 비어 있거나 지원하지 않는 역할입니다. |
| `404` | 알 수 없는 모델입니다. |
| `409` | 프로필·프롬프트 쌍이 중복되었습니다(실행 중이거나 성공 후 `dedup_ms` 이내). |
| `429` | 대기열이 가득 찼습니다. 응답에 `Retry-After: 1`이 붙습니다. |
| `502` | 프로그램을 실행하지 못했거나 프로그램이 실패했습니다. |
| `504` | 실행 기한이 지났습니다. |

이미지, 샘플링 제어, 요금 추정, 도구 자동 실행은 이 인터페이스의 범위 밖입니다.

## 제한과 정리

- 세마포어 두 개가 실행 중인 요청 수와 대기 중인 호출자 수를 각각 제한합니다.
- 일반적인 동시성에서는 최근 기록으로 다이제스트를 최대 4096개까지 보관합니다. 실패한 요청은 바로 다시 시도할 수 있습니다.
- 클라이언트 연결이 끊기거나 시간이 초과되면 자식 프로세스를 버리고 해당 Unix 프로세스 그룹을 종료합니다. 그룹에서 스스로 분리되는 프로그램에는 이 방식이 미치지 않습니다.
- 출력은 호출당 8 MiB로 제한됩니다. 프로그램의 stderr는 버려집니다.

## 개발

```sh
cargo test --locked
```

테스트는 인메모리 요청, 프로세스 정리, 파서를 다룹니다. 로컬 픽스처를 사용하며 포트를 바인드하지 않습니다. 이 크레이트는 `unsafe` 코드를 금지합니다.

## 라이선스

MIT 라이선스입니다. [LICENSE](LICENSE)를 참고하세요.
