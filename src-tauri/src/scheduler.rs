use crate::config::{load_secret_file, AppPaths, AppSettings};
use crate::db::{Database, DownloadTaskRecord};
use crate::engines::resolve_engine_path;
use crate::proxy_media::{apply_media_referer, build_streaming_http_client, resolve_effective_proxy};
use crate::tg_adapter::TgSidecar;
use crate::utils::{dedup_path, render_output_path, sanitize_segment, NamingVars};
use crate::x_adapter::apply_ytdlp_cookie_args;
use chrono::Utc;
use futures_util::StreamExt;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::{oneshot, Mutex, Semaphore};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnqueueTaskRequest {
    pub platform: String, // "X" | "TG" | "WEB"
    pub engine: String,
    pub title: String,
    pub author: String,
    pub source_url: String,
    pub archive_key: Option<String>,
    pub media_id: String,
    pub ext: String,
    pub is_livestream: bool,
    pub payload: Value, // Engine-specific options (format_id, audio_mode, tg peer info, metadata, headers)
}

pub struct TaskHandle {
    pub cancel_tx: Option<oneshot::Sender<bool>>, // true = graceful stop (finalize MP4), false = hard cancel/pause
}

pub struct DownloadScheduler {
    active_handles: Arc<Mutex<HashMap<String, TaskHandle>>>,
    reserved_paths: Arc<Mutex<std::collections::HashSet<PathBuf>>>,
    semaphore: std::sync::RwLock<Arc<Semaphore>>,
}

impl DownloadScheduler {
    pub fn new(max_concurrent: usize) -> Self {
        Self {
            active_handles: Arc::new(Mutex::new(HashMap::new())),
            reserved_paths: Arc::new(Mutex::new(std::collections::HashSet::new())),
            semaphore: std::sync::RwLock::new(Arc::new(Semaphore::new(max_concurrent.max(1)))),
        }
    }

    /// Dynamically updates download concurrency without requiring an app restart.
    pub fn set_max_concurrent(&self, max_concurrent: usize) {
        if let Ok(mut guard) = self.semaphore.write() {
            *guard = Arc::new(Semaphore::new(max_concurrent.max(1)));
        }
    }

    /// Reserves a unique output path across both disk and in-flight batch queue tasks.
    async fn reserve_unique_path(&self, raw: PathBuf) -> PathBuf {
        let mut reserved = self.reserved_paths.lock().await;
        let mut candidate = dedup_path(raw.clone());
        let stem = raw
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "media".to_string());
        let ext = raw
            .extension()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let parent = raw.parent().map(|p| p.to_path_buf()).unwrap_or_default();
        let mut counter = 1u32;
        while reserved.contains(&candidate) || candidate.exists() {
            let name = if ext.is_empty() {
                format!("{}_{}", stem, counter)
            } else {
                format!("{}_{}.{}", stem, counter, ext)
            };
            candidate = parent.join(name);
            counter += 1;
        }
        reserved.insert(candidate.clone());
        candidate
    }

    /// Creates a new task record in SQLite (skipping if already archived when requested) and launches it.
    pub async fn enqueue(
        &self,
        app: AppHandle,
        db: Arc<Database>,
        paths: Arc<AppPaths>,
        settings: AppSettings,
        tg: Arc<TgSidecar>,
        req: EnqueueTaskRequest,
    ) -> Result<Option<DownloadTaskRecord>, String> {
        if settings.skip_archived {
            if let Some(ref key) = req.archive_key {
                if db.is_archived(key)? {
                    return Ok(None);
                }
            }
        }

        let now = Utc::now();
        let (yyyy_mm, date_str) = req
            .payload
            .get("publishDate")
            .and_then(|v| v.as_str())
            .and_then(parse_publish_date_parts)
            .unwrap_or_else(|| (now.format("%Y-%m").to_string(), now.format("%Y%m%d").to_string()));
        let index_str = req
            .payload
            .get("index")
            .and_then(|v| {
                v.as_str()
                    .map(|s| s.trim().to_string())
                    .or_else(|| v.as_u64().map(|n| format!("{:02}", n)))
            })
            .filter(|s| !s.is_empty())
            .or_else(|| {
                req.media_id
                    .rsplit_once('_')
                    .and_then(|(_, tail)| tail.parse::<u32>().ok())
                    .map(|n| format!("{:02}", n))
            })
            .unwrap_or_else(|| "01".to_string());

        let base_dir = PathBuf::from(&settings.download_dir);
        let raw_path = render_output_path(
            &base_dir,
            &settings.naming_template,
            &NamingVars {
                platform: &req.platform,
                author: if req.author.is_empty() { "General" } else { &req.author },
                date: &date_str,
                yyyy_mm: &yyyy_mm,
                id: if req.media_id.is_empty() { "item" } else { &req.media_id },
                index: &index_str,
                title: &req.title,
                ext: &req.ext,
            },
        );
        let out_path = self.reserve_unique_path(raw_path).await;

        let task = DownloadTaskRecord {
            id: Uuid::new_v4().to_string(),
            platform: req.platform,
            engine: req.engine,
            title: req.title,
            source_url: req.source_url,
            output_path: out_path.to_string_lossy().to_string(),
            status: "queued".to_string(),
            progress: 0.0,
            speed_bps: 0,
            size_bytes: 0,
            downloaded_bytes: 0,
            error_msg: String::new(),
            is_livestream: req.is_livestream,
            payload_json: json!({
                "archiveKey": req.archive_key,
                "author": req.author,
                "mediaId": req.media_id,
                "options": req.payload
            })
            .to_string(),
            created_at: now.to_rfc3339(),
            updated_at: now.to_rfc3339(),
        };

        db.upsert_task(&task)?;
        let _ = app.emit("queue:updated", &task);

        self.spawn_worker(app, db, paths, settings, tg, task.clone()).await;
        Ok(Some(task))
    }

    pub async fn resume_task(
        &self,
        app: AppHandle,
        db: Arc<Database>,
        paths: Arc<AppPaths>,
        settings: AppSettings,
        tg: Arc<TgSidecar>,
        task_id: &str,
    ) -> Result<(), String> {
        let Some(mut task) = db.get_task(task_id)? else {
            return Err("Task not found".to_string());
        };
        if task.status == "running" || task.status == "done" {
            return Ok(());
        }
        task.status = "queued".to_string();
        task.error_msg.clear();
        task.updated_at = Utc::now().to_rfc3339();
        db.upsert_task(&task)?;
        let _ = app.emit("queue:updated", &task);
        self.spawn_worker(app, db, paths, settings, tg, task).await;
        Ok(())
    }

    pub async fn stop_task(
        &self,
        app: &AppHandle,
        db: &Database,
        paths: &AppPaths,
        tg: &TgSidecar,
        task_id: &str,
        graceful_finalize: bool,
        new_status: &str,
    ) -> Result<(), String> {
        if let Some(mut handle) = self.active_handles.lock().await.remove(task_id) {
            if let Some(tx) = handle.cancel_tx.take() {
                let _ = tx.send(graceful_finalize);
            }
        }

        // For graceful livestream stop, let the background worker finish stopping yt-dlp and
        // remuxing `.ts -> .mp4` before transitioning the task to `done` with the final path!
        if graceful_finalize {
            return Ok(());
        }

        if let Some(mut task) = db.get_task(task_id)? {
            // Only send cancel RPC to Go TG sidecar if this is actually a Telegram task
            if task.platform == "TG" {
                let _ = tg
                    .call(app, &paths.engines_dir, "cancel_download", json!({ "task_id": task_id }))
                    .await;
            }
            if new_status == "canceled" && !task.output_path.is_empty() {
                let _ = fs::remove_file(format!("{}.part", task.output_path));
                let _ = fs::remove_file(format!("{}.mvresume", task.output_path));
                self.reserved_paths.lock().await.remove(&PathBuf::from(&task.output_path));
            }
            task.status = new_status.to_string();
            task.speed_bps = 0;
            task.updated_at = Utc::now().to_rfc3339();
            let _ = db.upsert_task(&task);
            let _ = app.emit("queue:updated", &task);
        }
        Ok(())
    }

    /// Sends hard-stop signals to every active download task (e.g. before self-replacing app update).
    pub async fn stop_all_active(&self) {
        let mut handles = self.active_handles.lock().await;
        for (_, mut handle) in handles.drain() {
            if let Some(tx) = handle.cancel_tx.take() {
                let _ = tx.send(false);
            }
        }
    }

    async fn spawn_worker(
        &self,
        app: AppHandle,
        db: Arc<Database>,
        paths: Arc<AppPaths>,
        settings: AppSettings,
        tg: Arc<TgSidecar>,
        mut task: DownloadTaskRecord,
    ) {
        let sem = self
            .semaphore
            .read()
            .map(|g| Arc::clone(&g))
            .unwrap_or_else(|_| Arc::new(Semaphore::new(3)));
        let handles = Arc::clone(&self.active_handles);
        let reserved_paths = Arc::clone(&self.reserved_paths);
        let (cancel_tx, mut cancel_rx) = oneshot::channel::<bool>();
        handles.lock().await.insert(
            task.id.clone(),
            TaskHandle {
                cancel_tx: Some(cancel_tx),
            },
        );

        tokio::spawn(async move {
            let _permit = match sem.acquire_owned().await {
                Ok(p) => p,
                Err(_) => return,
            };

            // Check if canceled while queued
            if cancel_rx.try_recv().is_ok() {
                handles.lock().await.remove(&task.id);
                reserved_paths.lock().await.remove(&PathBuf::from(&task.output_path));
                return;
            }

            task.status = "running".to_string();
            task.updated_at = Utc::now().to_rfc3339();
            let _ = db.upsert_task(&task);
            let _ = app.emit("queue:updated", &task);

            let payload: Value = serde_json::from_str(&task.payload_json).unwrap_or(Value::Null);
            let opts = payload.get("options").cloned().unwrap_or(Value::Null);

            let result = match task.platform.as_str() {
                "TG" if opts.get("peerType").is_some() => {
                    run_tg_mtproto_download(&app, &paths, &settings, &tg, &task, &opts).await
                }
                _ if task.source_url.starts_with("http")
                    && opts.get("directMedia").and_then(|v| v.as_bool()).unwrap_or(false) =>
                {
                    let direct_res = run_direct_http_download(
                        &app,
                        &db,
                        &paths.engines_dir,
                        &settings,
                        &mut task,
                        &opts,
                        &mut cancel_rx,
                    )
                    .await;

                    // Automatic fallback for failed X CDN direct URLs (expired tokens, 401/403/404/410,
                    // HTML error pages, or interrupted CDN streams): re-resolve the original tweet via yt-dlp!
                    match direct_res {
                        Err(ref err_s)
                            if task.platform == "X"
                                && !err_s.to_lowercase().contains("paused or canceled") =>
                        {
                            let tweet_url = opts
                                .get("tweetUrl")
                                .and_then(|v| v.as_str())
                                .filter(|s| !s.is_empty())
                                .map(|s| s.to_string())
                                .or_else(|| {
                                    let author = payload.get("author").and_then(|v| v.as_str()).unwrap_or("");
                                    let media_id = payload.get("mediaId").and_then(|v| v.as_str()).unwrap_or("");
                                    let tid = media_id.split('_').next().unwrap_or("");
                                    if !author.is_empty() && !tid.is_empty() && tid.chars().all(|c| c.is_ascii_digit()) {
                                        Some(format!("https://x.com/{}/status/{}", author, tid))
                                    } else {
                                        None
                                    }
                                });
                            if let Some(turl) = tweet_url {
                                let orig_url = task.source_url.clone();
                                task.source_url = turl;
                                let fallback_opts = json!({
                                    "mode": "merge",
                                    "useCookies": true,
                                    "embedMetadata": false,
                                    "playlistItem": opts.get("playlistItem").cloned().unwrap_or(Value::Null),
                                    "caption": opts.get("caption").cloned().unwrap_or(Value::Null),
                                    "publishDate": opts.get("publishDate").cloned().unwrap_or(Value::Null),
                                });
                                let fb_res = run_ytdlp_download(
                                    &app,
                                    &db,
                                    &paths,
                                    &settings,
                                    &mut task,
                                    &fallback_opts,
                                    &mut cancel_rx,
                                )
                                .await;
                                if fb_res.is_err() {
                                    task.source_url = orig_url;
                                }
                                fb_res
                            } else {
                                direct_res
                            }
                        }
                        other => other,
                    }
                }
                _ => {
                    run_ytdlp_download(&app, &db, &paths, &settings, &mut task, &opts, &mut cancel_rx).await
                }
            };

            handles.lock().await.remove(&task.id);
            reserved_paths.lock().await.remove(&PathBuf::from(&task.output_path));

            match result {
                Ok(final_path) => {
                    task.output_path = final_path.clone();
                    task.status = "done".to_string();
                    task.progress = 100.0;
                    task.speed_bps = 0;
                    task.error_msg.clear();
                    task.updated_at = Utc::now().to_rfc3339();
                    let _ = db.upsert_task(&task);

                    // Write optional .txt / .json sidecar metadata
                    if settings.export_metadata {
                        write_metadata_sidecar(&final_path, &task, &opts);
                    }

                    // Record in local deduplication archive
                    if let Some(akey) = payload.get("archiveKey").and_then(|v| v.as_str()) {
                        let author = payload.get("author").and_then(|v| v.as_str()).unwrap_or("");
                        let mid = payload.get("mediaId").and_then(|v| v.as_str()).unwrap_or(&task.id);
                        let _ = db.mark_archived(akey, &task.platform, author, mid, &final_path);
                    }

                    let _ = app.emit("queue:updated", &task);

                    if !db.has_active_tasks().unwrap_or(true) {
                        let _ = app.emit(
                            "queue:all_completed",
                            json!({
                                "lastTitle": task.title,
                                "onQueueComplete": settings.on_queue_complete,
                                "notifyOnComplete": settings.notify_on_complete
                            }),
                        );
                    }
                }
                Err(err_msg) => {
                    // Preserve paused/canceled state if triggered by user
                    if let Ok(Some(cur)) = db.get_task(&task.id) {
                        if cur.status == "paused" || cur.status == "canceled" {
                            return;
                        }
                    }
                    task.status = "error".to_string();
                    task.speed_bps = 0;
                    task.error_msg = err_msg;
                    task.updated_at = Utc::now().to_rfc3339();
                    let _ = db.upsert_task(&task);
                    let _ = app.emit("queue:updated", &task);
                }
            }
        });
    }
}

async fn run_tg_mtproto_download(
    app: &AppHandle,
    paths: &AppPaths,
    settings: &AppSettings,
    tg: &TgSidecar,
    task: &DownloadTaskRecord,
    opts: &Value,
) -> Result<String, String> {
    // Ensure MTProto sidecar is connected (handles app restart & proxy hot-switch transparently)
    if let (Some(api_id), Some(api_hash)) = (
        settings.tg_api_id,
        load_secret_file(&paths.secrets_dir, "tg_api_hash"),
    ) {
        let cfg = json!({
            "api_id": api_id,
            "api_hash": api_hash,
            "session_path": paths.tg_session_path.to_string_lossy(),
            "proxy_url": resolve_effective_proxy(&settings.proxy_url),
        });
        tg.call(app, &paths.engines_dir, "connect", cfg).await?;
    }

    let params = json!({
        "task_id": task.id,
        "peer_type": opts.get("peerType").and_then(|v| v.as_str()).unwrap_or("channel"),
        "chat_id": opts.get("chatId").and_then(|v| v.as_i64()).unwrap_or(0),
        "access_hash": opts.get("accessHash").and_then(|v| v.as_i64()).unwrap_or(0),
        "message_id": opts.get("messageId").and_then(|v| v.as_i64()).unwrap_or(0),
        "output_path": task.output_path,
        "workers": settings.tg_workers,
        "rate_limit_bps": settings.speed_limit_kbps * 1024,
    });
    tg.call(app, &paths.engines_dir, "download_media", params).await?;
    Ok(task.output_path.clone())
}

/// Direct proxy-aware HTTP streaming download with `.part` resume (for X original images/MP4 & TG guest direct URLs).
async fn run_direct_http_download(
    app: &AppHandle,
    db: &Database,
    engines_dir: &Path,
    settings: &AppSettings,
    task: &mut DownloadTaskRecord,
    opts: &Value,
    cancel_rx: &mut oneshot::Receiver<bool>,
) -> Result<String, String> {
    let out_path = PathBuf::from(&task.output_path);
    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Create dir failed: {}", e))?;
    }

    let part_path = PathBuf::from(format!("{}.part", task.output_path));
    let mut existing_len = fs::metadata(&part_path).map(|m| m.len()).unwrap_or(0);

    let client = build_streaming_http_client(&settings.proxy_url)?;
    let mut req = apply_media_referer(client.get(&task.source_url), &task.source_url);
    if existing_len > 0 {
        req = req.header(reqwest::header::RANGE, format!("bytes={}-", existing_len));
    }
    let mut resp = req.send().await.map_err(|e| format!("HTTP download failed: {}", e))?;
    // Recover cleanly if server returns 416 Range Not Satisfiable (stale or complete .part)
    if resp.status().as_u16() == 416 && existing_len > 0 {
        let _ = fs::remove_file(&part_path);
        existing_len = 0;
        resp = apply_media_referer(client.get(&task.source_url), &task.source_url)
            .send()
            .await
            .map_err(|e| format!("HTTP download retry failed: {}", e))?;
    }
    if !resp.status().is_success() && resp.status().as_u16() != 206 {
        return Err(format!("HTTP status {}", resp.status()));
    }
    if let Some(ct) = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
    {
        let ct_lower = ct.to_lowercase();
        if ct_lower.starts_with("text/html") || ct_lower.starts_with("application/json") {
            return Err(format!("HTTP returned non-media content-type: {}", ct));
        }
    }

    let total = resp
        .content_length()
        .map(|l| l + if resp.status().as_u16() == 206 { existing_len } else { 0 })
        .unwrap_or(0);

    let mut file = tokio::fs::OpenOptions::new()
        .create(true)
        .append(resp.status().as_u16() == 206)
        .write(true)
        .truncate(resp.status().as_u16() != 206)
        .open(&part_path)
        .await
        .map_err(|e| e.to_string())?;

    let mut downloaded = if resp.status().as_u16() == 206 { existing_len } else { 0 };
    let mut stream = resp.bytes_stream();
    let mut last_emit = tokio::time::Instant::now();
    let mut last_db_flush = tokio::time::Instant::now();
    let mut last_bytes = downloaded;
    let limit_bps = settings.speed_limit_kbps * 1024;

    loop {
        tokio::select! {
            _ = &mut *cancel_rx => {
                let _ = file.flush().await;
                return Err("Paused or canceled by user".to_string());
            }
            chunk = stream.next() => {
                match chunk {
                    Some(Ok(bytes)) => {
                        file.write_all(&bytes).await.map_err(|e| e.to_string())?;
                        let chunk_len = bytes.len() as u64;
                        downloaded += chunk_len;
                        if limit_bps > 0 {
                            let sleep_ms = (chunk_len * 1000) / limit_bps;
                            if sleep_ms > 0 {
                                tokio::time::sleep(std::time::Duration::from_millis(sleep_ms.min(500))).await;
                            }
                        }
                        let elapsed = last_emit.elapsed().as_secs_f64();
                        if elapsed >= 0.35 {
                            let speed = ((downloaded - last_bytes) as f64 / elapsed) as i64;
                            last_bytes = downloaded;
                            last_emit = tokio::time::Instant::now();
                            task.size_bytes = total as i64;
                            task.downloaded_bytes = downloaded as i64;
                            task.speed_bps = speed;
                            task.progress = if total > 0 { (downloaded as f64 / total as f64) * 100.0 } else { 0.0 };
                            let _ = app.emit("queue:updated", &task);
                            if last_db_flush.elapsed().as_secs() >= 3 {
                                last_db_flush = tokio::time::Instant::now();
                                let _ = db.upsert_task(task);
                            }
                        }
                    }
                    Some(Err(e)) => return Err(format!("Stream read error: {}", e)),
                    None => break,
                }
            }
        }
    }

    file.flush().await.map_err(|e| e.to_string())?;
    drop(file);
    if downloaded == 0 {
        let _ = fs::remove_file(&part_path);
        return Err("Downloaded empty 0-byte file from media server".to_string());
    }
    fs::rename(&part_path, &out_path).map_err(|e| format!("Finalize file failed: {}", e))?;

    // Optional X GIF MP4 -> True .gif conversion via FFmpeg
    let is_gif = opts.get("isGif").and_then(|v| v.as_bool()).unwrap_or(false);
    if is_gif && settings.gif_to_real_gif {
        if let Some(ff) = resolve_engine_path("ffmpeg", &settings.custom_ffmpeg_path, engines_dir) {
            let gif_path = out_path.with_extension("gif");
            let mut ff_cmd = Command::new(ff);
            ff_cmd.args([
                "-y",
                "-i",
                &out_path.to_string_lossy(),
                "-vf",
                "fps=15,scale=iw:-1:flags=lanczos,split[s0][s1];[s0]palettegen[p];[s1][p]paletteuse",
                &gif_path.to_string_lossy(),
            ]);
            #[cfg(windows)]
            ff_cmd.creation_flags(0x08000000);
            if let Ok(st) = ff_cmd.status().await {
                if st.success() {
                    let _ = fs::remove_file(&out_path);
                    return Ok(gif_path.to_string_lossy().to_string());
                }
            }
        }
    }

    Ok(out_path.to_string_lossy().to_string())
}

/// Escapes literal `%` characters in a filesystem path so `yt-dlp -o` does not interpret
/// them as Python format placeholders (e.g. a tweet title containing `100%`).
pub fn escape_ytdlp_template_path(path: &Path) -> String {
    path.to_string_lossy().replace('%', "%%")
}

/// Runs `yt-dlp` (+ FFmpeg) for Universal Web Streaming, audio extraction, simultaneous video+audio,
/// and livestream recording with crash-safe MPEG-TS -> MP4 remux finalization.
async fn run_ytdlp_download(
    app: &AppHandle,
    db: &Database,
    paths: &AppPaths,
    settings: &AppSettings,
    task: &mut DownloadTaskRecord,
    opts: &Value,
    cancel_rx: &mut oneshot::Receiver<bool>,
) -> Result<String, String> {
    let ytdlp = resolve_engine_path("yt-dlp", &settings.custom_ytdlp_path, &paths.engines_dir)
        .ok_or_else(|| "yt-dlp is not installed. Please install it in Settings -> Engine Manager.".to_string())?;

    // Self-heal runtime cookie file from DPAPI if antivirus removed it
    if !paths.runtime_cookie_path.exists() {
        if let Some(cookies) = load_secret_file(&paths.secrets_dir, "x_cookies") {
            let _ = fs::write(&paths.runtime_cookie_path, cookies.as_bytes());
        }
    }

    let out_path = PathBuf::from(&task.output_path);
    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }

    let mode = opts.get("mode").and_then(|v| v.as_str()).unwrap_or("merge"); // "merge" | "audio" | "both"
    let video_format = opts.get("videoFormat").and_then(|v| v.as_str()).unwrap_or("");
    let audio_format = opts.get("audioFormat").and_then(|v| v.as_str()).unwrap_or("");
    let audio_codec = opts.get("audioCodec").and_then(|v| v.as_str()).unwrap_or("m4a");
    let default_embed = task.platform != "X";
    let embed_meta = opts
        .get("embedMetadata")
        .and_then(|v| v.as_bool())
        .unwrap_or(default_embed);
    let download_subs = opts.get("downloadSubs").and_then(|v| v.as_bool()).unwrap_or(false);
    let use_auto_title = opts.get("useAutoTitle").and_then(|v| v.as_bool()).unwrap_or(false);
    let playlist_item = opts.get("playlistItem").and_then(|v| v.as_u64());

    let ffmpeg_path = resolve_engine_path("ffmpeg", &settings.custom_ffmpeg_path, &paths.engines_dir);
    let has_ffmpeg = ffmpeg_path.is_some();

    let mut cmd = Command::new(&ytdlp);
    cmd.arg("--newline")
        .arg("--continue")
        .arg("--no-simulate")
        .arg("--print")
        .arg("after_move:MVFILE:%(filepath)s")
        .arg("--print")
        .arg("before_dl:MVTITLE:%(title)s")
        .arg("--progress-template")
        .arg("MVPROG:%(progress._percent_str)s|%(progress.speed)s|%(progress.downloaded_bytes)s|%(progress.total_bytes)s");

    if let Some(item_idx) = playlist_item {
        if item_idx > 0 {
            cmd.arg("--playlist-items").arg(item_idx.to_string());
        }
    }

    if settings.speed_limit_kbps > 0 {
        cmd.arg("--limit-rate").arg(format!("{}K", settings.speed_limit_kbps));
    }
    let eff_proxy = resolve_effective_proxy(&settings.proxy_url);
    if !eff_proxy.is_empty() {
        cmd.arg("--proxy").arg(&eff_proxy);
    }
    if let Some(ref ff) = ffmpeg_path {
        if let Some(ff_dir) = ff.parent() {
            cmd.arg("--ffmpeg-location").arg(ff_dir);
        }
    }
    // Use isolated per-process copy of cookies.runtime.txt so yt-dlp's save_cookies() on exit
    // never races with concurrent downloads or mutates the master runtime cookie file.
    let _cookie_guard = if opts.get("useCookies").and_then(|v| v.as_bool()).unwrap_or(true) {
        Some(apply_ytdlp_cookie_args(&mut cmd, settings, &paths.runtime_cookie_path))
    } else {
        None
    };

    // Custom Referer / UA / Headers for anti-403 .m3u8 streams (and auto Referer for X/Twitter streams)
    let explicit_referer = opts
        .get("referer")
        .and_then(|v| v.as_str())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());
    if let Some(referer) = explicit_referer {
        cmd.arg("--referer").arg(referer);
    } else if task.platform == "X"
        || task.source_url.contains("twimg.com")
        || task.source_url.contains("x.com/")
        || task.source_url.contains("twitter.com/")
    {
        cmd.arg("--referer").arg("https://x.com/");
    }
    if let Some(ua) = opts.get("userAgent").and_then(|v| v.as_str()) {
        if !ua.trim().is_empty() {
            cmd.arg("--user-agent").arg(ua.trim());
        }
    }
    if let Some(headers) = opts.get("customHeaders").and_then(|v| v.as_object()) {
        for (k, v) in headers {
            if let Some(vs) = v.as_str() {
                if !k.trim().is_empty() && !vs.trim().is_empty() {
                    cmd.arg("--add-header").arg(format!("{}:{}", k.trim(), vs.trim()));
                }
            }
        }
    }

    match mode {
        "audio" => {
            cmd.arg("-x")
                .arg("--audio-format")
                .arg(audio_codec)
                .arg("--audio-quality")
                .arg("0");
            if !audio_format.is_empty() {
                cmd.arg("-f").arg(audio_format);
            }
        }
        _ => {
            // Muxed/HLS-safe format fallback: if video_format already contains audio, fallback cleanly to video_format/best
            let selector = match (video_format.is_empty(), audio_format.is_empty()) {
                (false, false) => format!("{}+{}/{}/best", video_format, audio_format, video_format),
                (false, true) => format!("{}+bestaudio/{}/best", video_format, video_format),
                (true, false) => format!("bestvideo+{}/best", audio_format),
                (true, true) => "bestvideo+bestaudio/best".to_string(),
            };
            cmd.arg("-f").arg(selector);
            if !task.is_livestream && has_ffmpeg {
                cmd.arg("--merge-output-format").arg("mp4");
            }
        }
    }

    let is_raw_hls = task.source_url.to_lowercase().contains(".m3u8");
    if embed_meta && !task.is_livestream {
        cmd.arg("--add-metadata");
        if has_ffmpeg && !is_raw_hls && task.platform != "X" {
            cmd.arg("--embed-thumbnail");
        }
    }
    if download_subs && !task.is_livestream {
        cmd.arg("--write-subs").arg("--sub-langs").arg("zh.*,en.*");
        if has_ffmpeg {
            cmd.arg("--convert-subs").arg("srt");
        }
    }

    // For livestreams: record directly to crash-safe MPEG-TS (`.ts`) so stopping on Windows
    // never produces a corrupt MP4 missing its `moov` atom, then losslessly remux to `.mp4`!
    let live_ts_path = out_path.with_extension("ts");
    let output_template = if task.is_livestream {
        cmd.arg("--live-from-start").arg("--hls-use-mpegts");
        escape_ytdlp_template_path(&live_ts_path)
    } else if use_auto_title {
        let dir_escaped = escape_ytdlp_template_path(out_path.parent().unwrap_or_else(|| Path::new(".")));
        format!("{}{}%(title).80s [%(id)s].%(ext)s", dir_escaped, std::path::MAIN_SEPARATOR)
    } else {
        let stem_path = out_path.with_extension("");
        format!("{}.%(ext)s", escape_ytdlp_template_path(&stem_path))
    };

    cmd.arg("-o").arg(&output_template).arg(&task.source_url);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).stdin(Stdio::piped());

    #[cfg(windows)]
    {
        let flags = if task.is_livestream { 0x08000000 | 0x00000200 } else { 0x08000000 };
        cmd.creation_flags(flags);
    }

    let mut child = cmd.spawn().map_err(|e| format!("Spawn yt-dlp failed: {}", e))?;
    let stdout = child.stdout.take().ok_or("yt-dlp stdout missing")?;
    let stderr = child.stderr.take().ok_or("yt-dlp stderr missing")?;

    let mut out_lines = BufReader::new(stdout).lines();
    let stderr_handle = tokio::spawn(async move {
        let mut r = BufReader::new(stderr).lines();
        let mut collected = Vec::new();
        while let Ok(Some(l)) = r.next_line().await {
            collected.push(l);
        }
        collected.join("\n")
    });

    let prog_re = Regex::new(r"MVPROG:\s*([0-9.]+)%?\|([^|]*)\|([^|]*)\|(.*)").unwrap();
    let mut graceful_stopped = false;
    let mut captured_filepath: Option<String> = None;
    let mut last_emit = tokio::time::Instant::now();
    let mut last_db_flush = tokio::time::Instant::now();

    loop {
        tokio::select! {
            sig = &mut *cancel_rx => {
                let graceful = sig.unwrap_or(false);
                if graceful && task.is_livestream {
                    graceful_stopped = true;
                    #[cfg(unix)]
                    if let Some(pid) = child.id() {
                        let _ = std::process::Command::new("kill").args(["-INT", &pid.to_string()]).status();
                    }
                    #[cfg(windows)]
                    if let Some(pid) = child.id() {
                        unsafe {
                            windows_sys::Win32::System::Console::GenerateConsoleCtrlEvent(
                                windows_sys::Win32::System::Console::CTRL_BREAK_EVENT,
                                pid,
                            );
                        }
                    }
                    // MPEG-TS is safe to stop abruptly if console signal isn't delivered in GUI mode
                    if tokio::time::timeout(std::time::Duration::from_secs(3), child.wait()).await.is_err() {
                        let _ = child.kill().await;
                    }
                    break;
                } else {
                    let _ = child.kill().await;
                    return Err("Paused or canceled by user".to_string());
                }
            }
            line = out_lines.next_line() => {
                match line {
                    Ok(Some(l)) => {
                        if let Some(title) = l.strip_prefix("MVTITLE:") {
                            let clean = title.trim();
                            if use_auto_title && !clean.is_empty() && clean != "NA" {
                                task.title = clean.to_string();
                                let _ = db.upsert_task(task);
                                let _ = app.emit("queue:updated", &task);
                            }
                            continue;
                        }
                        if let Some(fp) = l.strip_prefix("MVFILE:") {
                            let trimmed = fp.trim();
                            if !trimmed.is_empty() {
                                captured_filepath = Some(trimmed.to_string());
                            }
                            continue;
                        }
                        if let Some(caps) = prog_re.captures(&l) {
                            let pct = caps.get(1).and_then(|m| m.as_str().parse::<f64>().ok()).unwrap_or(task.progress);
                            let spd = caps.get(2).and_then(|m| m.as_str().parse::<f64>().ok()).unwrap_or(0.0) as i64;
                            let dl = caps.get(3).and_then(|m| m.as_str().parse::<f64>().ok()).unwrap_or(0.0) as i64;
                            let tot = caps.get(4).and_then(|m| m.as_str().parse::<f64>().ok()).unwrap_or(0.0) as i64;
                            task.progress = pct.clamp(0.0, 100.0);
                            task.speed_bps = spd;
                            if dl > 0 { task.downloaded_bytes = dl; }
                            if tot > 0 { task.size_bytes = tot; }
                            if last_emit.elapsed().as_millis() >= 300 {
                                last_emit = tokio::time::Instant::now();
                                let _ = app.emit("queue:updated", &task);
                            }
                            if last_db_flush.elapsed().as_secs() >= 3 {
                                last_db_flush = tokio::time::Instant::now();
                                let _ = db.upsert_task(task);
                            }
                        }
                    }
                    Ok(None) => break,
                    Err(_) => break,
                }
            }
        }
    }

    let status = child.wait().await.map_err(|e| e.to_string())?;
    let stderr_text = stderr_handle.await.unwrap_or_default();

    if !status.success() && !graceful_stopped {
        return Err(format!(
            "yt-dlp exited with error: {}",
            stderr_text.lines().take(5).collect::<Vec<_>>().join(" | ")
        ));
    }

    let mut resolved_path = captured_filepath
        .filter(|p| PathBuf::from(p).exists())
        .or_else(|| {
            if task.is_livestream {
                let ts_part = PathBuf::from(format!("{}.part", live_ts_path.to_string_lossy()));
                if live_ts_path.exists() {
                    return Some(live_ts_path.to_string_lossy().to_string());
                }
                if ts_part.exists() && fs::rename(&ts_part, &live_ts_path).is_ok() {
                    return Some(live_ts_path.to_string_lossy().to_string());
                }
            }
            let final_ext = if mode == "audio" { audio_codec } else { "mp4" };
            let expected = out_path.with_extension(final_ext);
            if expected.exists() {
                Some(expected.to_string_lossy().to_string())
            } else {
                // Fallback scan for any alternate container (.mkv, .webm, .ts, .m4a) matching stem
                for ext in ["mp4", "mkv", "webm", "ts", "m4a", "mp3", "flac", "wav"] {
                    let cand = out_path.with_extension(ext);
                    if cand.exists() {
                        return Some(cand.to_string_lossy().to_string());
                    }
                }
                None
            }
        })
        .unwrap_or_else(|| task.output_path.clone());

    // Losslessly remux recorded livestream `.ts` into a standard faststart `.mp4` container
    if task.is_livestream && resolved_path.to_lowercase().ends_with(".ts") {
        if let Some(ref ff) = ffmpeg_path {
            let ts_in = PathBuf::from(&resolved_path);
            let mp4_out = out_path.with_extension("mp4");
            if ts_in.exists() {
                let mut ff_cmd = Command::new(ff);
                ff_cmd.args([
                    "-y",
                    "-i",
                    &ts_in.to_string_lossy(),
                    "-c",
                    "copy",
                    "-movflags",
                    "+faststart",
                    &mp4_out.to_string_lossy(),
                ]);
                #[cfg(windows)]
                ff_cmd.creation_flags(0x08000000);
                if let Ok(st) = ff_cmd.status().await {
                    if st.success() && mp4_out.exists() {
                        let _ = fs::remove_file(&ts_in);
                        resolved_path = mp4_out.to_string_lossy().to_string();
                    }
                }
            }
        }
    }

    // If mode == "both", extract standalone audio file using explicit codec parameters & verify success
    if mode == "both" {
        if let Some(ref ff) = ffmpeg_path {
            let final_video = PathBuf::from(&resolved_path);
            let audio_out = final_video.with_extension(audio_codec);
            if final_video.exists() && final_video != audio_out {
                let codec_args: Vec<&str> = match audio_codec {
                    "mp3" => vec!["-c:a", "libmp3lame", "-q:a", "0"],
                    "flac" => vec!["-c:a", "flac"],
                    "wav" => vec!["-c:a", "pcm_s16le"],
                    _ => vec!["-c:a", "aac", "-b:a", "192k"],
                };
                let mut ff_cmd = Command::new(ff);
                ff_cmd
                    .args(["-y", "-i", &final_video.to_string_lossy(), "-vn"])
                    .args(&codec_args)
                    .arg(&audio_out.to_string_lossy().to_string());
                #[cfg(windows)]
                ff_cmd.creation_flags(0x08000000);
                let st = ff_cmd
                    .status()
                    .await
                    .map_err(|e| format!("FFmpeg audio extraction failed to launch: {}", e))?;
                if !st.success() {
                    return Err(format!(
                        "视频已保存，但提取独立 {} 音频失败（FFmpeg 退出码 {:?}）",
                        audio_codec.to_uppercase(),
                        st.code()
                    ));
                }
            }
        } else {
            return Err("「视频+音频同时保存」需要 FFmpeg，请先在「设置 → 引擎管理器」一键安装 FFmpeg。".to_string());
        }
    }

    Ok(resolved_path)
}

fn write_metadata_sidecar(media_path: &str, task: &DownloadTaskRecord, opts: &Value) {
    let p = PathBuf::from(media_path);
    let txt_path = p.with_extension("txt");
    let json_path = p.with_extension("meta.json");

    let caption = opts
        .get("caption")
        .and_then(|v| v.as_str())
        .unwrap_or(&task.title);
    let txt_body = format!(
        "Title: {}\nPlatform: {}\nSource: {}\nArchived At: {}\n\n{}\n",
        sanitize_segment(&task.title, 200),
        task.platform,
        task.source_url,
        Utc::now().to_rfc3339(),
        caption
    );
    let _ = fs::write(txt_path, txt_body);

    let meta_json = json!({
        "platform": task.platform,
        "title": task.title,
        "source_url": task.source_url,
        "archived_at": Utc::now().to_rfc3339(),
        "metadata": opts.get("metadata").cloned().unwrap_or(Value::Null),
    });
    if let Ok(pretty) = serde_json::to_string_pretty(&meta_json) {
        let _ = fs::write(json_path, pretty);
    }
}

/// Parses a `YYYY-MM-DD` (or `YYYYMMDD`) publish date into `(YYYY-MM, YYYYMMDD)` for archive naming.
fn parse_publish_date_parts(raw: &str) -> Option<(String, String)> {
    let trimmed = raw.trim();
    if trimmed.len() >= 10 {
        let d = &trimmed[..10];
        let b = d.as_bytes();
        if b[4] == b'-'
            && b[7] == b'-'
            && b[0..4].iter().all(|c| c.is_ascii_digit())
            && b[5..7].iter().all(|c| c.is_ascii_digit())
            && b[8..10].iter().all(|c| c.is_ascii_digit())
        {
            return Some((d[0..7].to_string(), d.replace('-', "")));
        }
    }
    if trimmed.len() == 8 && trimmed.bytes().all(|c| c.is_ascii_digit()) {
        return Some((
            format!("{}-{}", &trimmed[0..4], &trimmed[4..6]),
            trimmed.to_string(),
        ));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_publish_date_parts() {
        assert_eq!(
            parse_publish_date_parts("2024-05-18"),
            Some(("2024-05".to_string(), "20240518".to_string()))
        );
        assert_eq!(
            parse_publish_date_parts("2024-05-18T12:00:00Z"),
            Some(("2024-05".to_string(), "20240518".to_string()))
        );
        assert_eq!(
            parse_publish_date_parts("20240518"),
            Some(("2024-05".to_string(), "20240518".to_string()))
        );
        assert_eq!(parse_publish_date_parts(""), None);
        assert_eq!(parse_publish_date_parts("invalid"), None);
    }

    #[test]
    fn test_escape_ytdlp_template_path() {
        let p = Path::new("/downloads/100% real %(title)s/clip 50%.mp4");
        assert_eq!(
            escape_ytdlp_template_path(p),
            "/downloads/100%% real %%(title)s/clip 50%%.mp4"
        );
    }
}
