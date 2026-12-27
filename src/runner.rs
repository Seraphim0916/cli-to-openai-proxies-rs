use crate::{
    Profile,
    tools::{Parser, Part},
};
use nix::{
    sys::signal::{Signal, killpg},
    unistd::Pid,
};
use std::{process::Stdio, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    process::Command,
    sync::mpsc,
    time::timeout,
};

pub type Output = Result<Part, &'static str>;

struct Group(Pid);
impl Drop for Group {
    fn drop(&mut self) {
        let _ = killpg(self.0, Signal::SIGKILL);
    }
}

async fn pipe(
    profile: &Profile,
    prompt: String,
    tx: &mpsc::Sender<Output>,
) -> Result<(), &'static str> {
    let by_arg = profile.args.iter().any(|a| a == "{prompt}");
    let mut cmd = Command::new(&profile.program);
    cmd.args(
        profile
            .args
            .iter()
            .map(|s| if s == "{prompt}" { &prompt } else { s }),
    )
    .process_group(0)
    .kill_on_drop(true)
    .stdin(if by_arg {
        Stdio::null()
    } else {
        Stdio::piped()
    })
    .stdout(Stdio::piped())
    .stderr(Stdio::null());
    let mut child = cmd.spawn().map_err(|_| "cannot launch profile")?;
    let _group = Group(Pid::from_raw(child.id().ok_or("missing child")? as i32));
    let mut stdout = child.stdout.take().unwrap();
    let stdin = child.stdin.take();
    let write = async move {
        if let Some(mut input) = stdin {
            input
                .write_all(prompt.as_bytes())
                .await
                .map_err(|_| "stdin failed")?;
        }
        Ok(())
    };
    let read = async {
        let mut parser = Parser::default();
        let mut buf = [0; 8192];
        let mut total = 0;
        loop {
            let n = stdout.read(&mut buf).await.map_err(|_| "stdout failed")?;
            total += n;
            if total > 8 * 1024 * 1024 {
                return Err("response too large");
            }
            for part in parser.feed(&buf[..n], n == 0)? {
                tx.send(Ok(part)).await.map_err(|_| "disconnected")?;
            }
            if n == 0 {
                break;
            }
        }
        if !child.wait().await.map_err(|_| "wait failed")?.success() {
            return Err("profile failed");
        }
        Ok(())
    };
    tokio::try_join!(write, read)?;
    Ok(())
}

pub async fn run(
    profile: Profile,
    prompt: String,
    tx: &mpsc::Sender<Output>,
    limit: Duration,
) -> Result<(), &'static str> {
    tokio::select! {
    biased;
    _=tx.closed()=>Err("disconnected"),
    r=timeout(limit,pipe(&profile,prompt,tx))=>r.unwrap_or(Err("timeout")),
    }
}
