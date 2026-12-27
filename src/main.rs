#![forbid(unsafe_code)]
use axum::{
    body::{Body, to_bytes},
    http::Request,
};
use cli_to_openai_proxies_rs::{Config, router};
use std::{
    env, fs,
    io::{self, Read, Write},
};
use tower::ServiceExt;

#[tokio::main(worker_threads = 2)]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let text = match env::var_os("PROXY_CONFIG") {
        Some(path) => fs::read_to_string(path)?,
        None => String::new(),
    };
    let app = router(Config::from_toml(&text)?)?;
    match env::args().nth(1).as_deref() {
        Some("--once") => {
            let mut body = Vec::new();
            io::stdin().take(2_097_153).read_to_end(&mut body)?;
            let response = app
                .oneshot(
                    Request::post("/v1/chat/completions")
                        .header("content-type", "application/json")
                        .body(Body::from(body))?,
                )
                .await?;
            let status = response.status();
            io::stdout().write_all(&to_bytes(response.into_body(), 64 * 1024 * 1024).await?)?;
            if !status.is_success() {
                return Err(status.to_string().into());
            }
        }
        None => {
            let port = env::var("PROXY_PORT")
                .unwrap_or_else(|_| "8080".into())
                .parse::<u16>()?;
            let listener =
                tokio::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).await?;
            axum::serve(listener, app).await?;
        }
        _ => return Err("usage: cli-to-openai-proxies-rs [--once]".into()),
    }
    Ok(())
}
