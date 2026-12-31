use crate::engines::resolve_engine_path;
use crate::proxy_media::build_http_client;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{oneshot, Mutex};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GuestPreviewResult {
    pub supported: bool,
    pub reason: String,
    pub title: String,
    pub direct_video_url: Option<String>,
    pub thumbnail_url: Option<String>,
}

struct RunningSidecar {
    child: Child,
    stdin: ChildStdin,
}

/// Manages the persistent Go `tg-engine` MTProto sidecar over NDJSON stdin/stdout.
pub struct TgSidecar {
    process: Arc<Mutex<Option<RunningSidecar>>>,
    pending: Arc<Mutex<HashMap<String, oneshot::Sender<Result<Value, String>>>>>,
}

impl TgSidecar {
    pub fn new() -> Self {
        Self {
            process: Arc::new(Mutex::new(None)),
            pending: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Cleanly terminates any running `tg-engine` process (called on application exit).
    pub async fn shutdown(&self) {
        let mut guard = self.process.lock().await;
        if let Some(mut running) = guard.take() {
            let _ = running.stdin.shutdown().await;
            let _ = running.child.kill().await;
        }
    }

    async fn ensure_started(&self, app: &AppHandle, engines_dir: &Path) -> Result<(), String> {
        let mut guard = self.process.lock().await;
        if let Some(ref mut running) = *guard {
            // Verify process is still alive before reusing it
            match running.child.try_wait() {
                Ok(None) => return Ok(()),
                _ => {
                    *guard = None;
                }
            }
        }

        let bin = resolve_engine_path("tg-engine", "", engines_dir)
            .ok_or_else(|| "Telegram sidecar binary (tg-engine) was not found.".to_string())?;

        let mut cmd = Command::new(&bin);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        cmd.creation_flags(0x08000000);

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Failed to spawn tg-engine sidecar: {}", e))?;

        let stdin = child.stdin.take().ok_or("tg-engine stdin unavailable")?;
        let stdout = child.stdout.take().ok_or("tg-engine stdout unavailable")?;
        let stderr = child.stderr.take();

        if let Some(err_stream) = stderr {
            let app_err = app.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(err_stream).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    let trimmed = line.trim();
                    if !trimmed.is_empty() {
                        let _ = app_err.emit("tg:stderr", trimmed.to_string());
                    }
                }
            });
        }

        let pending_map = Arc::clone(&self.pending);
        let process_ref = Arc::clone(&self.process);
        let app_clone = app.clone();

        tokio::spawn(async move {
            let mut reader = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                let Ok(val) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                // Async event broadcast (progress, qr_token, qr_status, tg_disconnected)
                if let Some(ev) = val.get("event").and_then(|v| v.as_str()) {
                    let data = val.get("data").cloned().unwrap_or(Value::Null);
                    let _ = app_clone.emit(&format!("tg:{}", ev), data);
                    continue;
                }
                // Correlated RPC response
                if let Some(id) = val.get("id").and_then(|v| v.as_str()) {
                    let tx = pending_map.lock().await.remove(id);
                    if let Some(tx) = tx {
                        let ok = val.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
                        if ok {
                            let _ = tx.send(Ok(val.get("data").cloned().unwrap_or(Value::Null)));
                        } else {
                            let err = val
                                .get("error")
                                .and_then(|v| v.as_str())
                                .unwrap_or("Unknown tg-engine error")
                                .to_string();
                            let _ = tx.send(Err(err));
                        }
                    }
                }
            }
            // Sidecar exited: clear cached handle so next call cleanly respawns, and fail pending RPCs
            *process_ref.lock().await = None;
            let mut map = pending_map.lock().await;
            for (_, tx) in map.drain() {
                let _ = tx.send(Err("tg-engine process exited unexpectedly".to_string()));
            }
        });

        *guard = Some(RunningSidecar { child, stdin });
        Ok(())
    }

    pub async fn call(
        &self,
        app: &AppHandle,
        engines_dir: &Path,
        method: &str,
        params: Value,
    ) -> Result<Value, String> {
        self.ensure_started(app, engines_dir).await?;
        let req_id = Uuid::new_v4().to_string();
        let (tx, rx) = oneshot::channel();
        self.pending.lock().await.insert(req_id.clone(), tx);

        let payload = json!({
            "id": req_id,
            "method": method,
            "params": params,
        });
        let mut line = serde_json::to_string(&payload).map_err(|e| e.to_string())?;
        line.push('\n');

        {
            let mut guard = self.process.lock().await;
            let Some(ref mut proc_handle) = *guard else {
                self.pending.lock().await.remove(&req_id);
                return Err("tg-engine is not running".to_string());
            };
            if let Err(e) = proc_handle.stdin.write_all(line.as_bytes()).await {
                *guard = None;
                self.pending.lock().await.remove(&req_id);
                return Err(format!("Write to tg-engine failed: {}", e));
            }
            let _ = proc_handle.stdin.flush().await;
        }

        rx.await.map_err(|_| "tg-engine RPC channel closed".to_string())?
    }
}

/// Unauthenticated fallback: attempts to inspect a public Telegram channel link (`t.me/<channel>/<id>`)
/// via Telegram's public web preview page (`https://t.me/<channel>/<id>?embed=1`).
/// Only works for public channels with small previewable videos; private `/c/` links and large videos require MTProto login.
pub async fn inspect_guest_telegram_link(raw_url: &str, proxy_url: &str) -> Result<GuestPreviewResult, String> {
    let trimmed = raw_url.trim();
    if trimmed.contains("/c/") {
        return Ok(GuestPreviewResult {
            supported: false,
            reason: "Private group/channel links (/c/) require Telegram MTProto login.".to_string(),
            title: String::new(),
            direct_video_url: None,
            thumbnail_url: None,
        });
    }

    let embed_url = if trimmed.contains('?') {
        format!("{}&embed=1", trimmed)
    } else {
        format!("{}?embed=1", trimmed)
    };

    let client = build_http_client(proxy_url)?;
    let html = client
        .get(&embed_url)
        .send()
        .await
        .map_err(|e| format!("Guest preview request failed: {}", e))?
        .text()
        .await
        .map_err(|e| format!("Read preview HTML failed: {}", e))?;

    if html.contains("Media is too big") || html.contains("VIEW IN TELEGRAM") && !html.contains("<video") {
        return Ok(GuestPreviewResult {
            supported: false,
            reason: "This video exceeds Telegram's public web preview limit (usually >20MB). Sign in via MTProto to download full videos up to 2GB/4GB.".to_string(),
            title: String::new(),
            direct_video_url: None,
            thumbnail_url: None,
        });
    }

    let video_re = Regex::new(r#"<video[^>]+src="([^"]+)""#).unwrap();
    let thumb_re = Regex::new(r#"background-image:url\('([^']+)'\)"#).unwrap();
    let video_url = video_re
        .captures(&html)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().replace("&amp;", "&"));
    let thumb_url = thumb_re
        .captures(&html)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().replace("&amp;", "&"));

    if let Some(vurl) = video_url {
        Ok(GuestPreviewResult {
            supported: true,
            reason: "Public preview video found (no login required).".to_string(),
            title: trimmed.to_string(),
            direct_video_url: Some(vurl),
            thumbnail_url: thumb_url,
        })
    } else {
        Ok(GuestPreviewResult {
            supported: false,
            reason: "No direct public video stream exposed in web preview. Sign in via Telegram MTProto to download this link.".to_string(),
            title: String::new(),
            direct_video_url: None,
            thumbnail_url: thumb_url,
        })
    }
}
