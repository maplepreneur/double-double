//! Chrome/Firefox native messaging host (stdio JSON, 4-byte LE length prefix).

use std::io::{self, Read, Write};

use anyhow::{bail, Context, Result};
use serde_json::json;

use crate::ipc::Client;

const HOST_NAME: &str = "org.voxelnorth.double_double";

/// Run the native messaging host until stdin closes.
pub async fn run() -> Result<()> {
    // Native messaging is synchronous stdio; use a small runtime for D-Bus.
    loop {
        let msg = match read_message() {
            Ok(m) => m,
            Err(e) if is_eof(&e) => break,
            Err(e) => return Err(e),
        };

        let kind = msg
            .get("type")
            .and_then(|v| v.as_str())
            .unwrap_or("");

        let response = match kind {
            "ping" => json!({ "type": "pong", "host": HOST_NAME }),
            "getState" | "get_state" | "" => state_response().await,
            other => json!({
                "type": "error",
                "message": format!("unknown message type: {other}")
            }),
        };

        write_message(&response)?;
    }
    Ok(())
}

async fn state_response() -> serde_json::Value {
    match Client::try_connect().await {
        Some(client) => match client.get_focus_state().await {
            Ok(s) => json!({
                "type": "state",
                "focusEnabled": s.focus_enabled,
                "focusActive": s.focus_active,
                "apps": s.apps,
                "websites": s.websites,
            }),
            Err(_) => fail_open(),
        },
        None => fail_open(),
    }
}

fn fail_open() -> serde_json::Value {
    json!({
        "type": "state",
        "focusEnabled": false,
        "focusActive": false,
        "apps": [],
        "websites": [],
    })
}

fn read_message() -> Result<serde_json::Value> {
    let mut stdin = io::stdin().lock();
    let mut len_buf = [0u8; 4];
    stdin
        .read_exact(&mut len_buf)
        .context("read native messaging length")?;
    let len = u32::from_le_bytes(len_buf) as usize;
    if len > 1024 * 1024 {
        bail!("native messaging payload too large ({len} bytes)");
    }
    let mut buf = vec![0u8; len];
    stdin
        .read_exact(&mut buf)
        .context("read native messaging body")?;
    let v: serde_json::Value =
        serde_json::from_slice(&buf).context("parse native messaging JSON")?;
    Ok(v)
}

fn write_message(v: &serde_json::Value) -> Result<()> {
    let body = serde_json::to_vec(v).context("serialize native messaging JSON")?;
    let len = body.len() as u32;
    let mut stdout = io::stdout().lock();
    stdout
        .write_all(&len.to_le_bytes())
        .context("write native messaging length")?;
    stdout
        .write_all(&body)
        .context("write native messaging body")?;
    stdout.flush().context("flush native messaging")?;
    Ok(())
}

fn is_eof(e: &anyhow::Error) -> bool {
    e.chain().any(|c| {
        if let Some(ioe) = c.downcast_ref::<io::Error>() {
            ioe.kind() == io::ErrorKind::UnexpectedEof
        } else {
            false
        }
    })
}
