use crate::config::{
    delete_secret_file, load_secret_file, migrate_portable_config_dir, save_secret_file, AppPaths, AppSettings,
};
use crate::db::{Database, DownloadTaskRecord, SubscriptionRecord, XCreatorHistory, XMediaItem};
use crate::engines::{check_all_engines, download_managed_engine, EngineStatusReport};
use crate::proxy_media::{build_http_client, resolve_effective_proxy};
use crate::scheduler::{DownloadScheduler, EnqueueTaskRequest};
use crate::tg_adapter::{
    inspect_guest_telegram_inputs, inspect_guest_telegram_link, GuestInspectResult, GuestPreviewResult, TgSidecar,
};
use crate::updater::{
    check_for_updates, download_update_package, spawn_self_replace_updater, UpdateCheckResult, CURRENT_VERSION,
};
use crate::utils::{
    build_x_netscape_cookies, inspect_netscape_cookies, normalize_netscape_cookies, scrub_sensitive_logs,
};
use crate::web_adapter::{inspect_web_stream, WebInspectRequest, WebInspectResult};
use crate::x_adapter::{
    extract_and_verify_browser_cookies, fetch_x_creator_media, XFetchRequest, XFetchResult,
};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Manager, State};
use uuid::Uuid;

pub struct AppState {
    pub paths: Arc<AppPaths>,
    pub db: Arc<Database>,
    pub settings: Mutex<AppSettings>,
    pub scheduler: DownloadScheduler,
    pub tg: Arc<TgSidecar>,
    pub clipboard_enabled: Arc<AtomicBool>,
    pub runtime_logs: Mutex<Vec<String>>,
    pub x_fetch_cancel: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
    pub web_inspect_cancel: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
}

impl AppState {
    pub fn log_line(&self, line: &str) {
        let entry = format!("[{}] {}", Utc::now().format("%H:%M:%S"), line);
        if let Ok(mut logs) = self.runtime_logs.lock() {
            logs.push(entry);
            if logs.len() > 500 {
                let drop_n = logs.len() - 500;
                logs.drain(0..drop_n);
            }
        }
    }

    pub fn current_settings(&self) -> AppSettings {
        self.settings.lock().unwrap().clone()
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppBootstrapInfo {
    pub settings: AppSettings,
    pub app_version: String,
    pub is_portable: bool,
    pub data_dir: String,
    pub archive_count: i64,
    pub has_x_cookie: bool,
    pub x_cookie_has_auth_token: bool,
    pub has_tg_api_hash: bool,
    pub effective_proxy: String,
}

/// Self-heals `cookies.runtime.txt` from the DPAPI-encrypted secret store if missing.
fn ensure_runtime_cookies_hydrated(state: &AppState) {
    if !state.paths.runtime_cookie_path.exists() {
        if let Some(cookies) = load_secret_file(&state.paths.secrets_dir, "x_cookies") {
            let _ = fs::write(&state.paths.runtime_cookie_path, cookies.as_bytes());
        }
    }
}

#[tauri::command]
pub fn get_bootstrap_info(state: State<'_, AppState>) -> Result<AppBootstrapInfo, String> {
    let settings = state.current_settings();
    let archive_count = state.db.archive_count().unwrap_or(0);
    let saved_cookie = load_secret_file(&state.paths.secrets_dir, "x_cookies");
    let cookie_summary = saved_cookie.as_deref().map(inspect_netscape_cookies);
    let has_x_cookie = cookie_summary
        .as_ref()
        .map(|s| s.total_cookies > 0)
        .unwrap_or(false);
    let x_cookie_has_auth_token = cookie_summary
        .as_ref()
        .map(|s| s.has_x_auth_token)
        .unwrap_or(false);
    let has_tg_api_hash = load_secret_file(&state.paths.secrets_dir, "tg_api_hash").is_some();
    let effective_proxy = resolve_effective_proxy(&settings.proxy_url);
    Ok(AppBootstrapInfo {
        settings,
        app_version: CURRENT_VERSION.to_string(),
        is_portable: state.paths.is_portable,
        data_dir: state.paths.data_dir.to_string_lossy().to_string(),
        archive_count,
        has_x_cookie,
        x_cookie_has_auth_token,
        has_tg_api_hash,
        effective_proxy,
    })
}

#[tauri::command]
pub fn save_settings(state: State<'_, AppState>, settings: AppSettings) -> Result<(), String> {
    let serialized = serde_json::to_string(&settings).map_err(|e| e.to_string())?;
    state.db.set_kv("app_settings", &serialized)?;
    state.clipboard_enabled.store(settings.clipboard_watch, Ordering::Relaxed);
    state.scheduler.set_max_concurrent(settings.max_concurrent_downloads as usize);
    *state.settings.lock().unwrap() = settings;
    state.log_line("Settings updated");
    Ok(())
}

// ---- Secrets & Credentials (Windows DPAPI Protected) ----
#[tauri::command]
pub fn save_x_cookies_text(state: State<'_, AppState>, content: String) -> Result<String, String> {
    if content.trim().is_empty() {
        return Err("Cookie 内容不能为空".to_string());
    }
    let normalized = normalize_netscape_cookies(&content);
    let summary = inspect_netscape_cookies(&normalized);
    if summary.total_cookies == 0 {
        return Err(
            "未识别到有效的 Netscape cookies.txt 格式（需要 Tab 分隔的 7 列 Cookie 记录）。请使用「Get cookies.txt LOCALLY」扩展导出 Netscape 格式，或改用「Token 快捷粘贴」。"
                .to_string(),
        );
    }
    save_secret_file(&state.paths.secrets_dir, "x_cookies", &normalized)?;
    // Sync decrypted runtime file for yt-dlp/gallery-dl subprocesses
    fs::write(&state.paths.runtime_cookie_path, normalized.as_bytes()).map_err(|e| e.to_string())?;
    state.log_line(&format!(
        "Imported cookies.txt securely ({} total, {} X, auth_token={})",
        summary.total_cookies, summary.x_cookie_count, summary.has_x_auth_token
    ));
    if summary.has_x_auth_token {
        Ok(format!(
            "已加密保存 cookies.txt（共 {} 条，含有效 X 登录凭证 auth_token{}）",
            summary.total_cookies,
            if summary.has_x_ct0 { " + ct0" } else { "" }
        ))
    } else {
        Ok(format!(
            "已加密保存 cookies.txt（共 {} 条），但未检测到 X 的 auth_token（网页流媒体可用；若拉取 X 仍报权限不足，请确认在 x.com 登录后再导出）",
            summary.total_cookies
        ))
    }
}

#[tauri::command]
pub fn save_x_tokens(state: State<'_, AppState>, auth_token: String, ct0: String) -> Result<(), String> {
    if auth_token.trim().is_empty() || ct0.trim().is_empty() {
        return Err("Both auth_token and ct0 are required".to_string());
    }
    let netscape = build_x_netscape_cookies(&auth_token, &ct0);
    save_secret_file(&state.paths.secrets_dir, "x_cookies", &netscape)?;
    fs::write(&state.paths.runtime_cookie_path, netscape.as_bytes()).map_err(|e| e.to_string())?;
    state.log_line("Saved X auth_token and ct0 securely");
    Ok(())
}

#[tauri::command]
pub fn clear_x_cookies(state: State<'_, AppState>) -> Result<(), String> {
    delete_secret_file(&state.paths.secrets_dir, "x_cookies");
    let _ = fs::remove_file(&state.paths.runtime_cookie_path);
    state.log_line("Cleared saved X/Web cookies");
    Ok(())
}

#[tauri::command]
pub fn save_tg_api_credentials(state: State<'_, AppState>, api_id: i32, api_hash: String) -> Result<(), String> {
    if api_id <= 0 || api_hash.trim().is_empty() {
        return Err("Valid Telegram api_id and api_hash are required".to_string());
    }
    save_secret_file(&state.paths.secrets_dir, "tg_api_hash", api_hash.trim())?;
    let mut s = state.current_settings();
    s.tg_api_id = Some(api_id);
    let serialized = serde_json::to_string(&s).map_err(|e| e.to_string())?;
    state.db.set_kv("app_settings", &serialized)?;
    *state.settings.lock().unwrap() = s;
    state.log_line("Saved Telegram API credentials securely");
    Ok(())
}

/// Launches the exact browser chosen by the user (`firefox`, `chrome`, `edge`) directly to the login URL.
#[tauri::command]
pub fn launch_browser_login(state: State<'_, AppState>, browser: String, url: String) -> Result<String, String> {
    let target = url.trim();
    if !(target.starts_with("http://") || target.starts_with("https://")) {
        return Err("Only http/https URLs are allowed".to_string());
    }
    let b = browser.trim().to_lowercase();
    state.log_line(&format!("Launching browser ({}) -> {}", b, target));

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let candidates: Vec<&str> = match b.as_str() {
            "firefox" => vec![
                r"C:\Program Files\Mozilla Firefox\firefox.exe",
                r"C:\Program Files (x86)\Mozilla Firefox\firefox.exe",
                "firefox",
            ],
            "chrome" => vec![
                r"C:\Program Files\Google\Chrome\Application\chrome.exe",
                r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
                "chrome",
            ],
            "edge" => vec![
                r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
                r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
                "msedge",
            ],
            _ => vec![],
        };

        for exe in candidates {
            let p = PathBuf::from(exe);
            if p.is_absolute() && !p.exists() {
                continue;
            }
            if std::process::Command::new(exe)
                .arg(target)
                .creation_flags(0x08000000)
                .spawn()
                .is_ok()
            {
                return Ok(format!("Launched {}", b));
            }
        }
        // Fallback: open via Windows default browser
        std::process::Command::new("cmd")
            .args(["/C", "start", "", target])
            .creation_flags(0x08000000)
            .spawn()
            .map_err(|e| format!("Failed to open browser: {}", e))?;
        return Ok("Opened in default Windows browser".to_string());
    }

    #[cfg(target_os = "macos")]
    {
        let app_name = match b.as_str() {
            "firefox" => "Firefox",
            "chrome" => "Google Chrome",
            "edge" => "Microsoft Edge",
            _ => "",
        };
        if !app_name.is_empty()
            && std::process::Command::new("open")
                .args(["-a", app_name, target])
                .spawn()
                .is_ok()
        {
            return Ok(format!("Launched {}", app_name));
        }
        std::process::Command::new("open")
            .arg(target)
            .spawn()
            .map_err(|e| format!("Failed to open browser: {}", e))?;
        return Ok("Opened in default browser".to_string());
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let bin = match b.as_str() {
            "firefox" => "firefox",
            "chrome" => "google-chrome",
            "edge" => "microsoft-edge",
            _ => "xdg-open",
        };
        if std::process::Command::new(bin).arg(target).spawn().is_ok() {
            return Ok(format!("Launched {}", bin));
        }
        std::process::Command::new("xdg-open")
            .arg(target)
            .spawn()
            .map_err(|e| format!("Failed to open browser: {}", e))?;
        Ok("Opened in default browser".to_string())
    }
}

/// Extracts cookies from the chosen browser, verifies an active X session (`auth_token`),
/// encrypts and persists them via DPAPI (`x_cookies`), and syncs `cookies.runtime.txt`
/// so subsequent X fetches and downloads work even while the browser is running.
#[tauri::command]
pub async fn test_browser_cookies(state: State<'_, AppState>, browser: String) -> Result<String, String> {
    let settings = state.current_settings();
    let b = browser.trim().to_lowercase();
    state.log_line(&format!("Extracting & saving browser cookies from: {}", b));
    let (cookie_text, summary) = extract_and_verify_browser_cookies(
        &b,
        &settings,
        &state.paths.engines_dir,
        &state.paths.cache_dir,
    )
    .await?;

    save_secret_file(&state.paths.secrets_dir, "x_cookies", &cookie_text)?;
    fs::write(&state.paths.runtime_cookie_path, cookie_text.as_bytes())
        .map_err(|e| format!("写入运行时 Cookie 失败: {}", e))?;

    // Persist selected browser name and switch mode to saved encrypted cookie snapshot
    {
        let mut s = state.settings.lock().unwrap();
        s.cookie_browser = b.clone();
        s.cookie_mode = "file".to_string();
        if let Ok(serialized) = serde_json::to_string(&*s) {
            let _ = state.db.set_kv("app_settings", &serialized);
        }
    }

    state.log_line(&format!(
        "Extracted & encrypted cookies from {} ({} total, {} X, auth_token={}, ct0={})",
        b, summary.total_cookies, summary.x_cookie_count, summary.has_x_auth_token, summary.has_x_ct0
    ));
    Ok(format!(
        "已从 {} 提取并加密保存 X 登录凭证（含 auth_token{}，共 {} 条 X Cookie / {} 条总计），重启后依然有效。",
        b.to_uppercase(),
        if summary.has_x_ct0 { " + ct0" } else { "" },
        summary.x_cookie_count,
        summary.total_cookies
    ))
}

/// Updates portable local config directory (`config_dir=` inside `portable.flag`) and migrates files cleanly.
#[tauri::command]
pub fn update_portable_config_dir(state: State<'_, AppState>, new_dir: String) -> Result<String, String> {
    let target = PathBuf::from(new_dir.trim());
    // Flush SQLite WAL so mediadownload.db contains all latest settings and history before copying
    let _ = state.db.checkpoint_wal();
    let migrated = migrate_portable_config_dir(&state.paths, &target)?;
    state.log_line(&format!("Migrated portable config directory to: {}", migrated));
    Ok(migrated)
}

/// Opens a local file or directory using the OS shell (bypasses Tauri opener path-scope limits for user-chosen dirs).
#[tauri::command]
pub fn open_local_file(path: String) -> Result<(), String> {
    let p = PathBuf::from(path.trim());
    if !p.exists() {
        return Err(format!("Path does not exist: {}", path));
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("cmd")
            .args(["/C", "start", "", &p.to_string_lossy()])
            .creation_flags(0x08000000)
            .spawn()
            .map_err(|e| format!("Failed to open path: {}", e))?;
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&p)
            .spawn()
            .map_err(|e| format!("Failed to open path: {}", e))?;
        return Ok(());
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(&p)
            .spawn()
            .map_err(|e| format!("Failed to open path: {}", e))?;
        Ok(())
    }
}

/// Reveals a local file inside Windows Explorer (`/select,`) or opens its parent folder on Unix.
#[tauri::command]
pub fn reveal_local_file(path: String) -> Result<(), String> {
    let p = PathBuf::from(path.trim());
    if !p.exists() {
        if let Some(parent) = p.parent() {
            if parent.exists() {
                return open_local_file(parent.to_string_lossy().to_string());
            }
        }
        return Err(format!("File does not exist: {}", path));
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("explorer.exe")
            .arg(format!("/select,{}", p.to_string_lossy()))
            .creation_flags(0x08000000)
            .spawn()
            .map_err(|e| format!("Failed to reveal file: {}", e))?;
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .args(["-R", &p.to_string_lossy()])
            .spawn()
            .map_err(|e| format!("Failed to reveal file: {}", e))?;
        return Ok(());
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let dir = if p.is_dir() {
            p
        } else {
            p.parent().map(|d| d.to_path_buf()).unwrap_or(p)
        };
        std::process::Command::new("xdg-open")
            .arg(&dir)
            .spawn()
            .map_err(|e| format!("Failed to open folder: {}", e))?;
        Ok(())
    }
}

// ---- Engine Manager & Network ----
#[tauri::command]
pub async fn get_engine_status(state: State<'_, AppState>) -> Result<EngineStatusReport, String> {
    let settings = state.current_settings();
    Ok(check_all_engines(&settings, &state.paths.engines_dir).await)
}

#[tauri::command]
pub async fn install_engine(app: AppHandle, state: State<'_, AppState>, engine_name: String) -> Result<String, String> {
    let settings = state.current_settings();
    state.log_line(&format!("Downloading official engine binary: {}", engine_name));
    let sha = download_managed_engine(
        &app,
        &engine_name,
        &settings.proxy_url,
        &settings.update_proxies,
        &state.paths.engines_dir,
    )
    .await?;
    state.log_line(&format!("Installed {} (SHA-256: {})", engine_name, &sha[..16]));
    Ok(sha)
}

#[tauri::command]
pub async fn test_proxy(proxy_url: String) -> Result<u128, String> {
    let client = build_http_client(&proxy_url)?;
    let start = std::time::Instant::now();
    let resp = client
        .get("https://api.github.com/zen")
        .send()
        .await
        .map_err(|e| format!("Proxy test failed: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!("Proxy returned HTTP {}", resp.status()));
    }
    Ok(start.elapsed().as_millis())
}

// ---- X (Twitter) Commands with History Creators ----
#[tauri::command]
pub async fn fetch_x_media(state: State<'_, AppState>, req: XFetchRequest) -> Result<XFetchResult, String> {
    ensure_runtime_cookies_hydrated(&state);
    let mut settings = state.current_settings();

    // Auto-extract and persist browser cookies to DPAPI if the user logged in via browser
    // and fetched directly without clicking "Extract & Save" in Settings first.
    let has_saved_auth = load_secret_file(&state.paths.secrets_dir, "x_cookies")
        .as_deref()
        .map(|raw| inspect_netscape_cookies(raw).has_x_auth_token)
        .unwrap_or(false);
    let target_browser = settings.cookie_browser.trim().to_lowercase();
    if !has_saved_auth
        && !target_browser.is_empty()
        && (settings.cookie_mode == "browser" || target_browser == "firefox")
    {
        if let Ok((cookie_text, summary)) = extract_and_verify_browser_cookies(
            &target_browser,
            &settings,
            &state.paths.engines_dir,
            &state.paths.cache_dir,
        )
        .await
        {
            if save_secret_file(&state.paths.secrets_dir, "x_cookies", &cookie_text).is_ok() {
                let _ = fs::write(&state.paths.runtime_cookie_path, cookie_text.as_bytes());
                {
                    let mut s = state.settings.lock().unwrap();
                    s.cookie_mode = "file".to_string();
                    if let Ok(serialized) = serde_json::to_string(&*s) {
                        let _ = state.db.set_kv("app_settings", &serialized);
                    }
                    settings = s.clone();
                }
                state.log_line(&format!(
                    "Auto-captured & encrypted X cookies from {} ({} X cookies, auth_token={})",
                    target_browser, summary.x_cookie_count, summary.has_x_auth_token
                ));
            }
        }
    }

    state.log_line(&format!("Fetching X creator media: {}", req.input));
    let (tx, rx) = tokio::sync::oneshot::channel();
    {
        let mut guard = state.x_fetch_cancel.lock().unwrap();
        if let Some(prev) = guard.take() {
            let _ = prev.send(());
        }
        *guard = Some(tx);
    }
    let res = fetch_x_creator_media(
        &req,
        &settings,
        &state.paths.engines_dir,
        &state.paths.runtime_cookie_path,
        Some(rx),
    )
    .await;
    if let Ok(mut guard) = state.x_fetch_cancel.lock() {
        *guard = None;
    }
    let res = res?;
    // Avoid polluting history sidebar with 0-item ghost creators on typos or empty handles
    if !res.items.is_empty() || !res.avatar_url.is_empty() {
        state.db.upsert_x_creator(&res.handle, &res.display_name, &res.avatar_url)?;
    }
    if !res.items.is_empty() {
        state.db.save_x_media_items(&res.items)?;
    }
    Ok(res)
}

#[tauri::command]
pub fn cancel_x_fetch(state: State<'_, AppState>) -> Result<(), String> {
    if let Ok(mut guard) = state.x_fetch_cancel.lock() {
        if let Some(tx) = guard.take() {
            let _ = tx.send(());
            state.log_line("Canceled active X creator fetch");
        }
    }
    Ok(())
}

#[tauri::command]
pub fn list_x_creators(state: State<'_, AppState>) -> Result<Vec<XCreatorHistory>, String> {
    state.db.list_x_creators()
}

#[tauri::command]
pub fn list_x_media_cache(state: State<'_, AppState>, handle: Option<String>) -> Result<Vec<XMediaItem>, String> {
    state.db.list_x_media_cache(handle.as_deref())
}

#[tauri::command]
pub fn remove_x_creator(state: State<'_, AppState>, handle: String) -> Result<(), String> {
    state.db.remove_x_creator(&handle)
}

#[tauri::command]
pub fn clear_all_x_creators(state: State<'_, AppState>) -> Result<(), String> {
    state.db.clear_all_x_creators()
}

#[tauri::command]
pub fn clear_x_media_cache(state: State<'_, AppState>, handle: Option<String>) -> Result<(), String> {
    state.db.clear_x_media_cache(handle.as_deref())
}

// ---- Universal Web Streaming Commands ----
#[tauri::command]
pub async fn inspect_web_url(state: State<'_, AppState>, req: WebInspectRequest) -> Result<WebInspectResult, String> {
    ensure_runtime_cookies_hydrated(&state);
    let settings = state.current_settings();
    state.log_line(&format!("Inspecting web stream URL: {}", req.url));
    let (tx, rx) = tokio::sync::oneshot::channel();
    {
        let mut guard = state.web_inspect_cancel.lock().unwrap();
        if let Some(prev) = guard.take() {
            let _ = prev.send(());
        }
        *guard = Some(tx);
    }
    let res = inspect_web_stream(
        &req,
        &settings,
        &state.paths.engines_dir,
        &state.paths.runtime_cookie_path,
        Some(rx),
    )
    .await;
    if let Ok(mut guard) = state.web_inspect_cancel.lock() {
        *guard = None;
    }
    res
}

#[tauri::command]
pub fn cancel_web_inspect(state: State<'_, AppState>) -> Result<(), String> {
    if let Ok(mut guard) = state.web_inspect_cancel.lock() {
        if let Some(tx) = guard.take() {
            let _ = tx.send(());
            state.log_line("Canceled active web stream inspection");
        }
    }
    Ok(())
}

// ---- Telegram Commands (MTProto Sidecar + Guest Fallback) ----
fn build_tg_cfg(state: &AppState) -> Result<Value, String> {
    let settings = state.current_settings();
    let api_id = settings
        .tg_api_id
        .ok_or_else(|| "Telegram api_id not configured. Please enter it in Settings.".to_string())?;
    let api_hash = load_secret_file(&state.paths.secrets_dir, "tg_api_hash")
        .ok_or_else(|| "Telegram api_hash not configured. Please enter it in Settings.".to_string())?;
    Ok(json!({
        "api_id": api_id,
        "api_hash": api_hash,
        "session_path": state.paths.tg_session_path.to_string_lossy(),
        "proxy_url": resolve_effective_proxy(&settings.proxy_url),
    }))
}

/// Ensures the Go MTProto sidecar is connected with the latest credentials & proxy settings.
/// In `tg-engine`, `connect` is an O(1) no-op if already connected with identical config,
/// and automatically reconnects if the app restarted or the user changed proxy settings.
async fn ensure_tg_connected(app: &AppHandle, state: &AppState) -> Result<(), String> {
    let cfg = build_tg_cfg(state)?;
    state.tg.call(app, &state.paths.engines_dir, "connect", cfg).await?;
    Ok(())
}

#[tauri::command]
pub async fn tg_auth_status(app: AppHandle, state: State<'_, AppState>) -> Result<Value, String> {
    let Ok(cfg) = build_tg_cfg(&state) else {
        return Ok(json!({ "authorized": false }));
    };
    let _ = state.tg.call(&app, &state.paths.engines_dir, "connect", cfg).await;
    state
        .tg
        .call(&app, &state.paths.engines_dir, "auth_status", json!({}))
        .await
        .or_else(|_| Ok(json!({ "authorized": false })))
}

#[tauri::command]
pub async fn tg_start_qr_login(app: AppHandle, state: State<'_, AppState>) -> Result<Value, String> {
    let cfg = build_tg_cfg(&state)?;
    state.tg.call(&app, &state.paths.engines_dir, "auth_start_qr", cfg).await
}

#[tauri::command]
pub async fn tg_start_phone_login(app: AppHandle, state: State<'_, AppState>, phone: String) -> Result<Value, String> {
    let mut cfg = build_tg_cfg(&state)?;
    cfg.as_object_mut().unwrap().insert("phone".to_string(), json!(phone));
    state.tg.call(&app, &state.paths.engines_dir, "auth_start_phone", cfg).await
}

#[tauri::command]
pub async fn tg_verify_code(app: AppHandle, state: State<'_, AppState>, code: String) -> Result<Value, String> {
    state
        .tg
        .call(&app, &state.paths.engines_dir, "auth_verify_code", json!({ "code": code }))
        .await
}

#[tauri::command]
pub async fn tg_verify_password(app: AppHandle, state: State<'_, AppState>, password: String) -> Result<Value, String> {
    state
        .tg
        .call(&app, &state.paths.engines_dir, "auth_verify_password", json!({ "password": password }))
        .await
}

#[tauri::command]
pub async fn tg_logout(app: AppHandle, state: State<'_, AppState>) -> Result<Value, String> {
    state.tg.call(&app, &state.paths.engines_dir, "auth_logout", json!({})).await
}

#[tauri::command]
pub async fn tg_list_dialogs(app: AppHandle, state: State<'_, AppState>, limit: Option<i32>) -> Result<Value, String> {
    ensure_tg_connected(&app, &state).await?;
    state
        .tg
        .call(&app, &state.paths.engines_dir, "list_dialogs", json!({ "limit": limit.unwrap_or(300) }))
        .await
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TgMessagesRequest {
    pub peer_type: String,
    pub chat_id: i64,
    pub access_hash: i64,
    pub offset_id: i32,
    pub limit: i32,
    pub media_filter: String,
    pub query: String,
}

#[tauri::command]
pub async fn tg_list_messages(app: AppHandle, state: State<'_, AppState>, req: TgMessagesRequest) -> Result<Value, String> {
    ensure_tg_connected(&app, &state).await?;
    state
        .tg
        .call(
            &app,
            &state.paths.engines_dir,
            "list_messages",
            json!({
                "peer_type": req.peer_type,
                "chat_id": req.chat_id,
                "access_hash": req.access_hash,
                "offset_id": req.offset_id,
                "limit": req.limit,
                "media_filter": req.media_filter,
                "query": req.query,
            }),
        )
        .await
}

#[tauri::command]
pub async fn tg_resolve_links(
    app: AppHandle,
    state: State<'_, AppState>,
    links: Vec<String>,
    expand_albums: bool,
) -> Result<Value, String> {
    ensure_tg_connected(&app, &state).await?;
    state
        .tg
        .call(
            &app,
            &state.paths.engines_dir,
            "resolve_links",
            json!({ "links": links, "expand_albums": expand_albums }),
        )
        .await
}

#[tauri::command]
pub async fn tg_guest_preview(state: State<'_, AppState>, url: String) -> Result<GuestPreviewResult, String> {
    let settings = state.current_settings();
    inspect_guest_telegram_link(&url, &settings.proxy_url).await
}

#[tauri::command]
pub async fn tg_guest_inspect(state: State<'_, AppState>, inputs: Vec<String>) -> Result<GuestInspectResult, String> {
    let settings = state.current_settings();
    state.log_line(&format!("Inspecting {} Telegram link(s) in guest mode", inputs.len()));
    inspect_guest_telegram_inputs(&inputs, &settings.proxy_url, &settings.tg_guest_proxies).await
}

// ---- Download Queue Commands ----
#[tauri::command]
pub async fn enqueue_downloads(
    app: AppHandle,
    state: State<'_, AppState>,
    requests: Vec<EnqueueTaskRequest>,
) -> Result<Vec<DownloadTaskRecord>, String> {
    let settings = state.current_settings();
    let mut created = Vec::new();
    for req in requests {
        if let Some(task) = state
            .scheduler
            .enqueue(
                app.clone(),
                Arc::clone(&state.db),
                Arc::clone(&state.paths),
                settings.clone(),
                Arc::clone(&state.tg),
                req,
            )
            .await?
        {
            created.push(task);
        }
    }
    Ok(created)
}

#[tauri::command]
pub fn list_download_tasks(state: State<'_, AppState>) -> Result<Vec<DownloadTaskRecord>, String> {
    state.db.list_tasks()
}

#[tauri::command]
pub async fn pause_download_task(app: AppHandle, state: State<'_, AppState>, task_id: String) -> Result<(), String> {
    state
        .scheduler
        .stop_task(&app, &state.db, &state.paths, &state.tg, &task_id, false, "paused")
        .await
}

#[tauri::command]
pub async fn stop_livestream_task(app: AppHandle, state: State<'_, AppState>, task_id: String) -> Result<(), String> {
    state
        .scheduler
        .stop_task(&app, &state.db, &state.paths, &state.tg, &task_id, true, "done")
        .await
}

#[tauri::command]
pub async fn cancel_download_task(app: AppHandle, state: State<'_, AppState>, task_id: String) -> Result<(), String> {
    state
        .scheduler
        .stop_task(&app, &state.db, &state.paths, &state.tg, &task_id, false, "canceled")
        .await
}

#[tauri::command]
pub async fn resume_download_task(app: AppHandle, state: State<'_, AppState>, task_id: String) -> Result<(), String> {
    let settings = state.current_settings();
    state
        .scheduler
        .resume_task(
            app,
            Arc::clone(&state.db),
            Arc::clone(&state.paths),
            settings,
            Arc::clone(&state.tg),
            &task_id,
        )
        .await
}

#[tauri::command]
pub async fn delete_download_task(app: AppHandle, state: State<'_, AppState>, task_id: String) -> Result<(), String> {
    // Always stop any active worker and remove orphan .part file before deleting the record
    let _ = state
        .scheduler
        .stop_task(&app, &state.db, &state.paths, &state.tg, &task_id, false, "canceled")
        .await;
    state.db.delete_task(&task_id)
}

#[tauri::command]
pub fn clear_completed_tasks(state: State<'_, AppState>) -> Result<(), String> {
    state.db.clear_completed_tasks()
}

// ---- Subscriptions & Incremental Sync ----
#[tauri::command]
pub fn list_subscriptions(state: State<'_, AppState>) -> Result<Vec<SubscriptionRecord>, String> {
    state.db.list_subscriptions()
}

#[tauri::command]
pub fn add_subscription(
    state: State<'_, AppState>,
    platform: String,
    source_key: String,
    display_name: String,
    extra_json: Option<String>,
) -> Result<SubscriptionRecord, String> {
    let sub = SubscriptionRecord {
        id: Uuid::new_v4().to_string(),
        platform,
        source_key,
        display_name,
        last_cursor: String::new(),
        last_sync_at: String::new(),
        archived_count: 0,
        extra_json: extra_json.unwrap_or_else(|| "{}".to_string()),
    };
    state.db.upsert_subscription(&sub)?;
    Ok(sub)
}

#[tauri::command]
pub fn delete_subscription(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.db.delete_subscription(&id)
}

#[tauri::command]
pub async fn sync_subscription(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<i64, String> {
    let subs = state.db.list_subscriptions()?;
    let sub = subs
        .into_iter()
        .find(|s| s.id == id)
        .ok_or_else(|| "Subscription not found".to_string())?;
    let settings = state.current_settings();

    let mut queued_count: i64 = 0;

    if sub.platform == "X" {
        ensure_runtime_cookies_hydrated(&state);
        let res = fetch_x_creator_media(
            &XFetchRequest {
                input: sub.source_key.clone(),
                date_start: None,
                date_end: None,
                include_retweets: false,
                include_quotes: false,
                deep_search_mode: false,
                max_items: 80,
            },
            &settings,
            &state.paths.engines_dir,
            &state.paths.runtime_cookie_path,
            None,
        )
        .await?;
        if !res.items.is_empty() || !res.avatar_url.is_empty() {
            let _ = state.db.upsert_x_creator(&res.handle, &res.display_name, &res.avatar_url);
        }
        if !res.items.is_empty() {
            let _ = state.db.save_x_media_items(&res.items);
        }
        let mut newest = sub.last_cursor.clone();
        let mut newest_num = newest.parse::<u128>().unwrap_or(0);
        for item in &res.items {
            let akey = format!("X:{}", item.id);
            if state.db.is_archived(&akey)? {
                continue;
            }
            let cur_num = item.tweet_id.parse::<u128>().unwrap_or(0);
            if newest.is_empty() || cur_num > newest_num || (cur_num == 0 && item.tweet_id > newest) {
                newest = item.tweet_id.clone();
                newest_num = cur_num;
            }
            let is_ytdl_or_hls = item.media_url.starts_with("ytdl:")
                || item.media_url.to_lowercase().contains(".m3u8");
            let normalized_url = item
                .media_url
                .strip_prefix("ytdl:")
                .unwrap_or(&item.media_url)
                .to_string();
            let parsed_meta = serde_json::from_str::<Value>(&item.metadata_json).ok();
            let ext = parsed_meta
                .as_ref()
                .and_then(|m| {
                    m.get("extension")
                        .and_then(|v| v.as_str())
                        .map(|s| s.trim().trim_start_matches('.').to_ascii_lowercase())
                })
                .filter(|s| !s.is_empty() && s != "m3u8")
                .unwrap_or_else(|| {
                    if item.media_type == "image" {
                        "jpg".to_string()
                    } else {
                        "mp4".to_string()
                    }
                });
            let playlist_item = parsed_meta
                .as_ref()
                .and_then(|m| m.get("playlist_item"))
                .and_then(|v| v.as_u64())
                .filter(|&n| n > 0);
            let engine = if is_ytdl_or_hls {
                "yt-dlp + FFmpeg".to_string()
            } else if item.media_type == "image" {
                format!("gallery-dl · {}", ext.to_uppercase())
            } else {
                "direct · MP4".to_string()
            };
            let tweet_url = format!("https://x.com/{}/status/{}", item.creator_handle, item.tweet_id);
            let mut payload = if is_ytdl_or_hls {
                json!({
                    "mode": "merge",
                    "useCookies": true,
                    "embedMetadata": false,
                    "caption": item.title,
                    "publishDate": item.date,
                    "tweetUrl": tweet_url
                })
            } else {
                json!({
                    "directMedia": true,
                    "isGif": item.media_type == "gif",
                    "caption": item.title,
                    "publishDate": item.date,
                    "tweetUrl": tweet_url
                })
            };
            if let Some(idx) = playlist_item {
                if let Some(obj) = payload.as_object_mut() {
                    obj.insert("playlistItem".to_string(), json!(idx));
                }
            }
            let enq = state
                .scheduler
                .enqueue(
                    app.clone(),
                    Arc::clone(&state.db),
                    Arc::clone(&state.paths),
                    settings.clone(),
                    Arc::clone(&state.tg),
                    EnqueueTaskRequest {
                        platform: "X".to_string(),
                        engine,
                        title: if item.title.is_empty() {
                            format!("@{} {}", item.creator_handle, item.tweet_id)
                        } else {
                            item.title.clone()
                        },
                        author: item.creator_handle.clone(),
                        source_url: normalized_url,
                        archive_key: Some(akey),
                        media_id: item.id.clone(),
                        ext,
                        is_livestream: false,
                        payload,
                    },
                )
                .await?;
            if enq.is_some() {
                queued_count += 1;
            }
        }
        state.db.update_subscription_sync(&sub.id, &newest, queued_count)?;
    } else if sub.platform == "TG" {
        ensure_tg_connected(&app, &state).await?;
        let extra: Value = serde_json::from_str(&sub.extra_json).unwrap_or(Value::Null);
        let peer_type = extra.get("peerType").and_then(|v| v.as_str()).unwrap_or("channel");
        let chat_id = extra
            .get("chatId")
            .and_then(|v| v.as_i64())
            .or_else(|| sub.source_key.parse::<i64>().ok())
            .ok_or_else(|| "Invalid Telegram subscription chatId".to_string())?;
        let access_hash = extra.get("accessHash").and_then(|v| v.as_i64()).unwrap_or(0);
        let last_msg_id: i64 = sub.last_cursor.parse().unwrap_or(0);

        let resp = state
            .tg
            .call(
                &app,
                &state.paths.engines_dir,
                "list_messages",
                json!({
                    "peer_type": peer_type,
                    "chat_id": chat_id,
                    "access_hash": access_hash,
                    "offset_id": 0,
                    "limit": 50,
                    "media_filter": "all",
                    "query": "",
                }),
            )
            .await?;

        let mut newest_id = last_msg_id;
        if let Some(items) = resp.get("items").and_then(|v| v.as_array()) {
            for m in items {
                let msg_id = m.get("message_id").and_then(|v| v.as_i64()).unwrap_or(0);
                if msg_id <= last_msg_id {
                    continue;
                }
                let akey = format!("TG:{}:{}", chat_id, msg_id);
                if state.db.is_archived(&akey)? {
                    continue;
                }
                if msg_id > newest_id {
                    newest_id = msg_id;
                }
                let fname = m
                    .get("file_name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("telegram_media.mp4");
                let ext = fname.rsplit('.').next().unwrap_or("mp4");
                let caption = m.get("caption").and_then(|v| v.as_str()).unwrap_or(fname);
                let enq = state
                    .scheduler
                    .enqueue(
                        app.clone(),
                        Arc::clone(&state.db),
                        Arc::clone(&state.paths),
                        settings.clone(),
                        Arc::clone(&state.tg),
                        EnqueueTaskRequest {
                            platform: "TG".to_string(),
                            engine: "gotd/td · MTProto".to_string(),
                            title: fname.to_string(),
                            author: sub.display_name.clone(),
                            source_url: format!("tg://{}/{}", chat_id, msg_id),
                            archive_key: Some(akey),
                            media_id: msg_id.to_string(),
                            ext: ext.to_string(),
                            is_livestream: false,
                            payload: json!({
                                "peerType": peer_type,
                                "chatId": chat_id,
                                "accessHash": access_hash,
                                "messageId": msg_id,
                                "caption": caption
                            }),
                        },
                    )
                    .await?;
                if enq.is_some() {
                    queued_count += 1;
                }
            }
        }
        state
            .db
            .update_subscription_sync(&sub.id, &newest_id.to_string(), queued_count)?;
    } else if sub.platform == "WEB" {
        ensure_runtime_cookies_hydrated(&state);
        let inspected = inspect_web_stream(
            &WebInspectRequest {
                url: sub.source_key.clone(),
                use_cookies: true,
                referer: None,
                user_agent: None,
                custom_headers: None,
            },
            &settings,
            &state.paths.engines_dir,
            &state.paths.runtime_cookie_path,
            None,
        )
        .await?;

        let mut newest = sub.last_cursor.clone();
        for entry in inspected.playlist_entries.iter().take(40) {
            let akey = format!("WEB:{}:{}", inspected.site, entry.id);
            if state.db.is_archived(&akey)? {
                continue;
            }
            if newest.is_empty() {
                newest = entry.id.clone();
            }
            let enq = state
                .scheduler
                .enqueue(
                    app.clone(),
                    Arc::clone(&state.db),
                    Arc::clone(&state.paths),
                    settings.clone(),
                    Arc::clone(&state.tg),
                    EnqueueTaskRequest {
                        platform: "WEB".to_string(),
                        engine: "yt-dlp + FFmpeg".to_string(),
                        title: entry.title.clone(),
                        author: sub.display_name.clone(),
                        source_url: entry.url.clone(),
                        archive_key: Some(akey),
                        media_id: entry.id.clone(),
                        ext: "mp4".to_string(),
                        is_livestream: false,
                        payload: json!({ "mode": "merge", "useCookies": true }),
                    },
                )
                .await?;
            if enq.is_some() {
                queued_count += 1;
            }
        }
        state.db.update_subscription_sync(&sub.id, &newest, queued_count)?;
    }

    Ok(queued_count)
}

// ---- Local Vault Gallery & Post-Queue Power Actions ----
#[tauri::command]
pub fn list_archived_media(
    state: State<'_, AppState>,
    platform: Option<String>,
    query: Option<String>,
) -> Result<Vec<crate::db::ArchiveEntry>, String> {
    state.db.list_archived_media(platform.as_deref(), query.as_deref())
}

#[tauri::command]
pub fn delete_archived_entry(state: State<'_, AppState>, archive_key: String, delete_file: bool) -> Result<(), String> {
    if delete_file {
        if let Ok(entries) = state.db.list_archived_media(None, None) {
            if let Some(item) = entries.into_iter().find(|e| e.archive_key == archive_key) {
                let _ = fs::remove_file(&item.local_path);
            }
        }
    }
    state.db.delete_archived_entry(&archive_key)
}

#[tauri::command]
pub fn prune_missing_archived_media(state: State<'_, AppState>) -> Result<usize, String> {
    let removed = state.db.prune_missing_archived_media()?;
    if removed > 0 {
        state.log_line(&format!("Pruned {} missing archive record(s)", removed));
    }
    Ok(removed)
}

#[tauri::command]
pub fn trigger_power_action(action: String) -> Result<(), String> {
    match action.as_str() {
        "sleep" => {
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                let _ = std::process::Command::new("rundll32.exe")
                    .args(["powrprof.dll,SetSuspendState", "0,1,0"])
                    .creation_flags(0x08000000)
                    .spawn();
            }
            Ok(())
        }
        "shutdown" => {
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                // 60-second grace timer so user can still cancel via UI button or `shutdown /a`
                let _ = std::process::Command::new("shutdown")
                    .args(["/s", "/t", "60"])
                    .creation_flags(0x08000000)
                    .spawn();
            }
            Ok(())
        }
        "cancel_shutdown" => {
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                let _ = std::process::Command::new("shutdown")
                    .args(["/a"])
                    .creation_flags(0x08000000)
                    .spawn();
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

// ---- Auto-Updater (GitHub Direct + Proxy Fallback + Self-Replace Restart) ----
#[tauri::command]
pub async fn check_app_update(state: State<'_, AppState>) -> Result<UpdateCheckResult, String> {
    let settings = state.current_settings();
    state.log_line("Checking for MediaDownload updates...");
    let res = check_for_updates(&settings, state.paths.is_portable).await?;
    state.log_line(&format!(
        "Update check via {}: current={}, latest={}, has_update={}",
        res.resolved_via, res.current_version, res.latest_version, res.has_update
    ));
    Ok(res)
}

#[tauri::command]
pub async fn download_and_apply_update(
    app: AppHandle,
    state: State<'_, AppState>,
    info: UpdateCheckResult,
) -> Result<String, String> {
    let settings = state.current_settings();
    state.log_line(&format!(
        "Downloading update {} ({})",
        info.tag, info.asset_name
    ));
    let (pkg_path, source_label) =
        download_update_package(&app, &info, &settings, &state.paths.cache_dir).await?;
    state.log_line(&format!(
        "Verified update package from {}: {}",
        source_label,
        pkg_path.display()
    ));

    // Stop any running downloads, flush SQLite WAL, wipe plaintext runtime cookie, and shut down tg-engine
    state.scheduler.stop_all_active().await;
    state.tg.shutdown().await;
    let _ = state.db.checkpoint_wal();
    let _ = fs::remove_file(&state.paths.runtime_cookie_path);

    spawn_self_replace_updater(&pkg_path, info.is_portable_package, &state.paths)?;
    state.log_line("Spawned self-replacing updater; exiting cleanly to complete update...");

    let app_exit = app.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        for (_, win) in app_exit.webview_windows() {
            let _ = win.hide();
        }
        app_exit.exit(0);
    });
    // Hard watchdog fallback: guarantee the process terminates within 1.5s even if WebView2 or tray stalls
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_millis(1500));
        std::process::exit(0);
    });

    Ok(source_label)
}

#[tauri::command]
pub fn open_update_log(state: State<'_, AppState>) -> Result<String, String> {
    let log_file = state.paths.logs_dir.join("updater.log");
    if log_file.exists() {
        open_local_file(log_file.to_string_lossy().to_string())?;
        return Ok(log_file.to_string_lossy().to_string());
    }
    let _ = fs::create_dir_all(&state.paths.logs_dir);
    open_local_file(state.paths.logs_dir.to_string_lossy().to_string())?;
    Ok(state.paths.logs_dir.to_string_lossy().to_string())
}

// ---- Sanitized Diagnostic Logs ----
#[tauri::command]
pub fn export_sanitized_logs(state: State<'_, AppState>) -> Result<String, String> {
    let settings = state.current_settings();
    let raw_logs = state
        .runtime_logs
        .lock()
        .map(|l| l.join("\n"))
        .unwrap_or_default();
    let report = format!(
        "=== MediaDownload Sanitized Diagnostic Log ===\n\
         Version: {}\n\
         OS: {}\n\
         Portable: {}\n\
         Config Dir: {}\n\
         Cookie Mode: {}\n\
         Proxy Configured: {}\n\
         --- Runtime Logs ---\n\
         {}\n",
        CURRENT_VERSION,
        std::env::consts::OS,
        state.paths.is_portable,
        state.paths.data_dir.to_string_lossy(),
        settings.cookie_mode,
        !settings.proxy_url.is_empty(),
        raw_logs
    );
    let scrubbed = scrub_sensitive_logs(&report);
    let out_file = state
        .paths
        .logs_dir
        .join(format!("mediadownload-diag-{}.log", Utc::now().format("%Y%m%d-%H%M%S")));
    fs::write(&out_file, &scrubbed).map_err(|e| e.to_string())?;
    Ok(out_file.to_string_lossy().to_string())
}
