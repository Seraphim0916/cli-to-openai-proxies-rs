#![forbid(unsafe_code)]
mod runner;
mod tools;

use axum::{
    Json, Router,
    extract::State,
    http::{StatusCode, header},
    response::{IntoResponse, Response, Sse, sse::Event},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap},
    convert::Infallible,
    env,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::sync::{Semaphore, mpsc};
use tools::Part;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub program: String,
    #[serde(default)]
    pub args: Vec<String>,
}
#[derive(Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub concurrency: usize,
    pub queue: usize,
    pub timeout_ms: u64,
    pub dedup_ms: u64,
    pub profiles: BTreeMap<String, Profile>,
}
impl Default for Config {
    fn default() -> Self {
        let profiles = [
            ("claude", vec!["-p"]),
            ("codex", vec!["exec", "-"]),
            ("gemini", vec!["-p", "{prompt}"]),
            ("agy", vec!["--print", "{prompt}"]),
        ]
        .into_iter()
        .map(|(name, args)| {
            (
                name.into(),
                Profile {
                    program: name.into(),
                    args: args.into_iter().map(String::from).collect(),
                },
            )
        })
        .collect();
        Self {
            concurrency: 2,
            queue: 4,
            timeout_ms: 120000,
            dedup_ms: 2000,
            profiles,
        }
    }
}
impl Config {
    pub fn from_toml(text: &str) -> Result<Self, String> {
        let mut cfg: Self = toml::from_str(text).map_err(|e| e.to_string())?;
        for (name, p) in &mut cfg.profiles {
            let prefix = format!("PROXY_{}", name.to_ascii_uppercase());
            if let Ok(path) = env::var(format!("{prefix}_PROGRAM")) {
                p.program = path;
            }
            if let Ok(args) = env::var(format!("{prefix}_ARGS")) {
                p.args = serde_json::from_str(&args).map_err(|e| e.to_string())?;
            }
        }
        Ok(cfg)
    }
}
#[derive(Deserialize)]
struct Message {
    role: String,
    content: String,
}
#[derive(Deserialize)]
struct Chat {
    model: String,
    messages: Vec<Message>,
    #[serde(default)]
    stream: bool,
    tools: Option<Vec<Value>>,
}
impl Chat {
    fn prompt(&self) -> String {
        let mut text = String::new();
        if let Some(tools) = &self.tools {
            text.push_str("For tool requests use <tool_call>{\"name\":\"...\",\"arguments\":{}}</tool_call>.\nTools: ");
            text.push_str(&json!(tools).to_string());
            text.push('\n');
        }
        for m in &self.messages {
            text.push_str(&format!("{}: {}\n", m.role, m.content));
        }
        text
    }
}

struct App {
    cfg: Config,
    slots: Arc<Semaphore>,
    admit: Arc<Semaphore>,
    recent: Mutex<HashMap<[u8; 32], Option<Instant>>>,
    started: AtomicU64,
    completed: AtomicU64,
    failed: AtomicU64,
}
type Shared = Arc<App>;
pub fn router(cfg: Config) -> Result<Router, String> {
    let size = cfg
        .concurrency
        .checked_add(cfg.queue)
        .ok_or("invalid queue")?;
    if cfg.concurrency == 0
        || size > Semaphore::MAX_PERMITS
        || cfg.timeout_ms == 0
        || cfg.profiles.is_empty()
        || cfg.profiles.values().any(|p| p.program.is_empty())
    {
        return Err("invalid profile or limits".into());
    }
    let state = Arc::new(App {
        slots: Semaphore::new(cfg.concurrency).into(),
        admit: Semaphore::new(size).into(),
        cfg,
        recent: Mutex::default(),
        started: 0.into(),
        completed: 0.into(),
        failed: 0.into(),
    });
    Ok(Router::new()
        .route("/health", get(|| async { Json(json!({"status":"ok"})) }))
        .route("/v1/models", get(models))
        .route("/v1/usage", get(usage))
        .route("/v1/chat/completions", post(chat))
        .with_state(state))
}
async fn models(State(s): State<Shared>) -> Json<Value> {
    let data: Vec<_> = s
        .cfg
        .profiles
        .keys()
        .map(|id| json!({"id":id,"object":"model","owned_by":"local","created":0}))
        .collect();
    Json(json!({"object":"list","data":data}))
}
async fn usage(State(s): State<Shared>) -> Json<Value> {
    Json(
        json!({"started":s.started.load(Relaxed),"completed":s.completed.load(Relaxed),"failed":s.failed.load(Relaxed),"active":s.cfg.concurrency-s.slots.available_permits()}),
    )
}
fn error(code: StatusCode, message: &str) -> Response {
    (
        code,
        Json(json!({"error":{"message":message,"code":code.as_u16()}})),
    )
        .into_response()
}

async fn chat(State(s): State<Shared>, Json(req): Json<Chat>) -> Response {
    let Some(profile) = s.cfg.profiles.get(&req.model).cloned() else {
        return error(StatusCode::NOT_FOUND, "unknown model");
    };
    if req.messages.is_empty()
        || req.messages.iter().any(|m| {
            !matches!(
                m.role.as_str(),
                "user" | "assistant" | "system" | "developer" | "tool"
            )
        })
    {
        return error(StatusCode::BAD_REQUEST, "invalid messages");
    }
    let Ok(admit) = s.admit.clone().try_acquire_owned() else {
        return (
            [(header::RETRY_AFTER, "1")],
            error(StatusCode::TOO_MANY_REQUESTS, "queue full"),
        )
            .into_response();
    };
    let prompt = req.prompt();
    let key = Sha256::digest(json!([req.model, prompt]).to_string()).into();
    let slot = s.slots.clone().acquire_owned().await.unwrap();
    {
        let mut recent = s.recent.lock().unwrap();
        recent
            .retain(|_, t| t.is_none_or(|at| at.elapsed() < Duration::from_millis(s.cfg.dedup_ms)));
        if recent.contains_key(&key) {
            return error(StatusCode::CONFLICT, "duplicate prompt");
        }
        if recent.len() >= 4096
            && let Some(k) = recent
                .iter()
                .filter_map(|(k, t)| t.map(|v| (*k, v)))
                .min_by_key(|(_, t)| *t)
                .map(|(k, _)| k)
        {
            recent.remove(&k);
        }
        recent.insert(key, None);
    }
    let id = format!("chatcmpl-{}", s.started.fetch_add(1, Relaxed) + 1);
    let created = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let model = req.model;
    let (tx, mut rx) = mpsc::channel(16);
    let state = s.clone();
    tokio::spawn(async move {
        let result = runner::run(
            profile,
            prompt,
            &tx,
            Duration::from_millis(state.cfg.timeout_ms),
        )
        .await;
        {
            let mut recent = state.recent.lock().unwrap();
            if result.is_ok() {
                state.completed.fetch_add(1, Relaxed);
                recent.insert(key, Some(Instant::now()));
            } else {
                state.failed.fetch_add(1, Relaxed);
                recent.remove(&key);
            }
        }
        drop((slot, admit));
        if let Err(e) = result {
            let _ = tx.send(Err(e)).await;
        }
    });
    if req.stream {
        let events = async_stream::stream! {
        let chunk=|delta:Value,reason:Value| Event::default().data(json!({"id":id,"object":"chat.completion.chunk","created":created,"model":model,"choices":[{"index":0,"delta":delta,"finish_reason":reason}]}).to_string());
        yield Ok::<_,Infallible>(chunk(json!({"role":"assistant"}),Value::Null));
        let mut reason="stop";
        while let Some(part)=rx.recv().await{
        let delta=match part{
        Ok(Part::Text(text))=>json!({"content":text}),
        Ok(Part::Call(call))=>{reason="tool_calls";json!({"tool_calls":[call]})},
        Err(e)=>{yield Ok(Event::default().data(json!({"error":{"message":e}}).to_string()));yield Ok(Event::default().data("[DONE]"));return;}
        };
        yield Ok(chunk(delta,Value::Null));
        }
        yield Ok(chunk(json!({}),json!(reason)));
        yield Ok(Event::default().data("[DONE]"));
        };
        return Sse::new(events).into_response();
    }
    let mut text = String::new();
    let mut calls = vec![];
    while let Some(part) = rx.recv().await {
        match part {
            Ok(Part::Text(t)) => text.push_str(&t),
            Ok(Part::Call(mut c)) => {
                c.as_object_mut().unwrap().remove("index");
                calls.push(c);
            }
            Err(e) => {
                return error(
                    if e == "timeout" {
                        StatusCode::GATEWAY_TIMEOUT
                    } else {
                        StatusCode::BAD_GATEWAY
                    },
                    e,
                );
            }
        }
    }
    let mut msg = json!({"role":"assistant","content":text});
    let reason = if calls.is_empty() {
        "stop"
    } else {
        msg["tool_calls"] = json!(calls);
        "tool_calls"
    };
    Json(json!({"id":id,"created":created,"model":model,"object":"chat.completion","choices":[{"index":0,"message":msg,"finish_reason":reason}]})).into_response()
}
