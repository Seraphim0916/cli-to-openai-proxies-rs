use axum::{
    Router,
    body::{Body, to_bytes},
    http::Request,
    response::Response,
};
use cli_to_openai_proxies_rs::{Config, Profile, router};
use serde_json::{Value, json};
use std::time::Duration;
use tower::ServiceExt;

fn app(script: &str, timeout_ms: u64) -> Router {
    let mut conf = Config {
        timeout_ms,
        concurrency: 1,
        queue: 0,
        dedup_ms: 5000,
        profiles: Default::default(),
    };
    conf.profiles.insert(
        "fixture".into(),
        Profile {
            program: "/bin/sh".into(),
            args: vec!["-c".into(), script.into()],
        },
    );
    router(conf).unwrap()
}
async fn post(app: Router, msg: &str, stream: bool) -> Response {
    let body =
        json!({"model":"fixture","stream":stream,"messages":[{"role":"user","content":msg}]});
    app.oneshot(
        Request::post("/v1/chat/completions")
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap(),
    )
    .await
    .unwrap()
}
async fn body(r: Response) -> String {
    String::from_utf8(to_bytes(r.into_body(), 100000).await.unwrap().to_vec()).unwrap()
}
async fn get(app: Router, path: &str) -> Value {
    let res = app
        .oneshot(Request::get(path).body(Body::empty()).unwrap())
        .await
        .unwrap();
    serde_json::from_str(&body(res).await).unwrap()
}
#[tokio::test]
async fn routes_and_replay() {
    let a = app("cat", 1000);
    assert_eq!(get(a.clone(), "/health").await["status"], "ok");
    assert_eq!(
        get(a.clone(), "/v1/models").await["data"][0]["id"],
        "fixture"
    );
    let v: Value =
        serde_json::from_str(&body(post(a.clone(), "hello", false).await).await).unwrap();
    assert!(
        v["choices"][0]["message"]["content"]
            .as_str()
            .unwrap()
            .contains("hello")
    );
    assert_eq!(post(a.clone(), "hello", false).await.status(), 409);
    assert_eq!(get(a, "/v1/usage").await["completed"], 1);
}
#[tokio::test]
async fn overload_and_timeout() {
    let a = app("sleep 30", 200);
    let held = post(a.clone(), "one", true).await;
    let busy = post(a.clone(), "two", false).await;
    assert_eq!(busy.status(), 429);
    assert_eq!(busy.headers()["retry-after"], "1");
    drop(held);
    tokio::time::timeout(Duration::from_secs(2), async {
        while get(a.clone(), "/v1/usage").await["active"] != 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(post(a, "two", false).await.status(), 504);
}
#[tokio::test]
async fn extracts_split_calls_and_preserves_text() {
    let a = app(
        r#"cat >/dev/null; printf 'hi<tool_'; sleep 0.05; printf 'call>{"name":"find","arguments":{"q":1}}</tool_call>!'"#,
        2000,
    );
    let r = post(a.clone(), "ask", true).await;
    assert_eq!(r.headers()["content-type"], "text/event-stream");
    let s = body(r).await;
    assert!(s.ends_with("data: [DONE]\n\n"));
    let frames: Vec<Value> = s
        .lines()
        .filter_map(|s| s.strip_prefix("data: {"))
        .map(|v| serde_json::from_str(&format!("{{{v}")).unwrap())
        .collect();
    assert_eq!(frames[1]["choices"][0]["delta"]["content"], "hi");
    assert_eq!(
        frames[2]["choices"][0]["delta"]["tool_calls"][0]["function"]["name"],
        "find"
    );
    assert_eq!(
        frames.last().unwrap()["choices"][0]["finish_reason"],
        "tool_calls"
    );
    let v: Value = serde_json::from_str(&body(post(a, "next", false).await).await).unwrap();
    let m = &v["choices"][0]["message"];
    assert_eq!(m["content"], "hi!");
    assert_eq!(m["tool_calls"][0]["function"]["arguments"], r#"{"q":1}"#);
}
#[tokio::test]
async fn disconnect_kills_descendant() {
    assert_reaped(false).await;
}
#[tokio::test]
async fn timeout_kills_descendant() {
    assert_reaped(true).await;
}
async fn assert_reaped(expire: bool) {
    use nix::{errno::Errno, sys::signal::kill, unistd::Pid};
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("pid");
    let cmd = format!(
        "cat >/dev/null; sleep 30 & echo $! > '{}'; wait",
        file.display()
    );
    let a = app(&cmd, if expire { 750 } else { 10000 });
    let r = post(a, "ask", true).await;
    let pid = tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            if let Ok(s) = std::fs::read_to_string(&file)
                && let Ok(n) = s.trim().parse()
            {
                break Pid::from_raw(n);
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert!(kill(pid, None).is_ok());
    if expire {
        let events = body(r).await;
        assert!(events.contains("timeout") && events.contains("[DONE]"));
    } else {
        drop(r);
    }
    for _ in 0..100 {
        if kill(pid, None) == Err(Errno::ESRCH) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("descendant survived cancellation")
}
#[tokio::test]
async fn profile_config_and_errors() {
    let cfg =
        Config::from_toml("[profiles.fixture]\nprogram='/bin/echo'\nargs=['{prompt}']").unwrap();
    assert_eq!(cfg.profiles.len(), 1);
    let a = router(cfg).unwrap();
    let output = body(post(a, "word", false).await).await;
    assert!(output.contains("word"));
    assert_eq!(post(app("exit 2", 1000), "bad", false).await.status(), 502);
}

#[tokio::test]
async fn one_waiter_then_backpressure() {
    let mut config=Config::from_toml("concurrency=1\nqueue=1\n[profiles.fixture]\nprogram='/bin/sh'\nargs=['-c','cat >/dev/null; printf ready; sleep 30']").unwrap();
    config.timeout_ms = 5000;
    let a = router(config).unwrap();
    let held = post(a.clone(), "first", true).await;
    let mut waiting = Box::pin(post(a.clone(), "second", true));
    assert!(futures_util::poll!(&mut waiting).is_pending());
    assert_eq!(post(a, "third", true).await.status(), 429);
    drop(held);
    let admitted = tokio::time::timeout(Duration::from_secs(2), waiting)
        .await
        .unwrap();
    assert_eq!(admitted.status(), 200);
}
#[tokio::test]
async fn text_is_streamed_before_exit() {
    use futures_util::StreamExt;
    let a = app("cat >/dev/null; printf 'ready'; sleep 30", 10000);
    let mut data = post(a, "first", true).await.into_body().into_data_stream();
    tokio::time::timeout(Duration::from_secs(2), async {
        while let Some(frame) = data.next().await {
            if String::from_utf8_lossy(&frame.unwrap()).contains("ready") {
                return;
            }
        }
        panic!("No content frame");
    })
    .await
    .unwrap();
}
