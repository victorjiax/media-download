mod clipboard;
mod commands;
mod config;
mod db;
mod engines;
mod proxy_media;
mod scheduler;
mod tg_adapter;
mod updater;
mod utils;
mod web_adapter;
mod x_adapter;

use commands::AppState;
use config::{load_secret_file, AppPaths, AppSettings};
use db::Database;
use scheduler::DownloadScheduler;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Manager, RunEvent, WindowEvent};
use tg_adapter::TgSidecar;

fn serve_local_archived_media(
    local_path: &str,
    range_header: Option<&str>,
) -> tauri::http::Response<Vec<u8>> {
    let path = PathBuf::from(local_path);
    let Ok(mut file) = fs::File::open(&path) else {
        return tauri::http::Response::builder()
            .status(404)
            .body(Vec::new())
            .unwrap();
    };
    let Ok(meta) = file.metadata() else {
        return tauri::http::Response::builder()
            .status(500)
            .body(Vec::new())
            .unwrap();
    };
    let total_len = meta.len();
    let mime = proxy_media::guess_local_media_mime(&path);

    // Support HTTP Range requests so HTML5 <video> scrubbing in Vault Lightbox works smoothly
    if let Some(range) = range_header.and_then(|r| r.strip_prefix("bytes=")) {
        let mut parts = range.split('-');
        let start = parts.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
        let max_chunk: u64 = 4 * 1024 * 1024; // 4 MiB chunk per range request
        let requested_end = parts
            .next()
            .filter(|s| !s.is_empty())
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or_else(|| (start + max_chunk - 1).min(total_len.saturating_sub(1)));
        let end = requested_end.min(total_len.saturating_sub(1));
        if start <= end && start < total_len {
            let chunk_len = (end - start + 1).min(max_chunk);
            let actual_end = start + chunk_len - 1;
            let mut buf = vec![0u8; chunk_len as usize];
            if file.seek(SeekFrom::Start(start)).is_ok() && file.read_exact(&mut buf).is_ok() {
                return tauri::http::Response::builder()
                    .status(206)
                    .header("Content-Type", mime)
                    .header("Access-Control-Allow-Origin", "*")
                    .header("Accept-Ranges", "bytes")
                    .header("Content-Range", format!("bytes {}-{}/{}", start, actual_end, total_len))
                    .header("Content-Length", chunk_len.to_string())
                    .body(buf)
                    .unwrap();
            }
        }
    }

    // For large media (>25 MiB) requested without an explicit Range header (e.g. initial WebView2 probe),
    // serve the first 4 MiB as 206 Partial Content rather than failing with 416.
    if total_len > 25 * 1024 * 1024 {
        let chunk_len = (4 * 1024 * 1024u64).min(total_len);
        let mut buf = vec![0u8; chunk_len as usize];
        if file.read_exact(&mut buf).is_ok() {
            return tauri::http::Response::builder()
                .status(206)
                .header("Content-Type", mime)
                .header("Access-Control-Allow-Origin", "*")
                .header("Accept-Ranges", "bytes")
                .header(
                    "Content-Range",
                    format!("bytes 0-{}/{}", chunk_len - 1, total_len),
                )
                .header("Content-Length", chunk_len.to_string())
                .body(buf)
                .unwrap();
        }
        return tauri::http::Response::builder()
            .status(500)
            .body(Vec::new())
            .unwrap();
    }

    let mut buf = Vec::with_capacity(total_len as usize);
    if file.read_to_end(&mut buf).is_err() {
        return tauri::http::Response::builder()
            .status(500)
            .body(Vec::new())
            .unwrap();
    }
    tauri::http::Response::builder()
        .status(200)
        .header("Content-Type", mime)
        .header("Access-Control-Allow-Origin", "*")
        .header("Accept-Ranges", "bytes")
        .header("Cache-Control", "private, max-age=3600")
        .body(buf)
        .unwrap()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let paths = Arc::new(AppPaths::resolve().expect("Failed to initialize MediaDownload data paths"));
    let db = Arc::new(Database::open(&paths.db_path).expect("Failed to open SQLite database"));

    let mut settings: AppSettings = db
        .get_kv("app_settings")
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| AppSettings::default_for_paths(&paths));

    // Portable plug-and-play guard: if moved to a different drive/PC where the old download_dir
    // cannot be accessed or created, automatically recover to `<exe_dir>/downloads`.
    if paths.is_portable {
        let dl_path = PathBuf::from(settings.download_dir.trim());
        let needs_fallback = settings.download_dir.trim().is_empty()
            || (!dl_path.exists() && fs::create_dir_all(&dl_path).is_err());
        if needs_fallback {
            let fallback_dl = paths.exe_dir.join("downloads");
            let _ = fs::create_dir_all(&fallback_dl);
            settings.download_dir = fallback_dl.to_string_lossy().to_string();
            if let Ok(serialized) = serde_json::to_string(&settings) {
                let _ = db.set_kv("app_settings", &serialized);
            }
        }
    }

    // Hydrate runtime cookie file from DPAPI encrypted secret if present
    if let Some(cookies) = load_secret_file(&paths.secrets_dir, "x_cookies") {
        let _ = fs::write(&paths.runtime_cookie_path, cookies.as_bytes());
    }

    let clipboard_enabled = Arc::new(AtomicBool::new(settings.clipboard_watch));
    let max_conc = settings.max_concurrent_downloads as usize;
    let tg_sidecar = Arc::new(TgSidecar::new());
    let tg_for_exit = Arc::clone(&tg_sidecar);
    let cookie_path_for_exit = paths.runtime_cookie_path.clone();

    let app_state = AppState {
        paths: Arc::clone(&paths),
        db: Arc::clone(&db),
        settings: Mutex::new(settings),
        scheduler: DownloadScheduler::new(max_conc),
        tg: tg_sidecar,
        clipboard_enabled: Arc::clone(&clipboard_enabled),
        runtime_logs: Mutex::new(vec!["MediaDownload core initialized".to_string()]),
        x_fetch_cancel: Mutex::new(None),
        web_inspect_cancel: Mutex::new(None),
    };

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            // Single-instance guard: focus existing window instead of spawning a duplicate session
            if let Some(win) = app.get_webview_window("main") {
                let _ = win.show();
                let _ = win.unminimize();
                let _ = win.set_focus();
            }
        }))
        .manage(app_state)
        .register_asynchronous_uri_scheme_protocol("mvproxy", |ctx, request, responder| {
            // 1) `?local=<path>` serves verified SQLite-archived local Vault media (with HTTP Range for video/audio)
            // 2) `?media=<http(s)>` streams remote X/Web video/GIF previews via proxy + Range + SSRF guard
            // 3) `?url=<http(s)>` routes remote X/Web/TG thumbnail requests through proxy + SSRF guard + disk cache
            let app = ctx.app_handle().clone();
            let uri = request.uri().to_string();
            let range_hdr = request
                .headers()
                .get("range")
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_string());

            tauri::async_runtime::spawn(async move {
                let parsed_uri = url::Url::parse(&uri).ok();
                let local_path = parsed_uri.as_ref().and_then(|u| {
                    u.query_pairs()
                        .find(|(k, _)| k == "local")
                        .map(|(_, v)| v.to_string())
                });

                let state = app.state::<AppState>();

                if let Some(lp) = local_path {
                    if !state.db.is_archived_local_path(&lp) {
                        let resp = tauri::http::Response::builder()
                            .status(403)
                            .header("Access-Control-Allow-Origin", "*")
                            .body(Vec::new())
                            .unwrap();
                        responder.respond(resp);
                        return;
                    }
                    let resp = serve_local_archived_media(&lp, range_hdr.as_deref());
                    responder.respond(resp);
                    return;
                }

                let media_url = parsed_uri.as_ref().and_then(|u| {
                    u.query_pairs()
                        .find(|(k, _)| k == "media")
                        .map(|(_, v)| v.to_string())
                });

                if let Some(murl) = media_url {
                    if proxy_media::validate_public_http_url(&murl).is_err() {
                        let resp = tauri::http::Response::builder()
                            .status(400)
                            .header("Access-Control-Allow-Origin", "*")
                            .body(Vec::new())
                            .unwrap();
                        responder.respond(resp);
                        return;
                    }
                    let proxy_url = state.current_settings().proxy_url;
                    match proxy_media::fetch_remote_media_range(&murl, &proxy_url, range_hdr.as_deref()).await {
                        Ok(slice) => {
                            let mut builder = tauri::http::Response::builder()
                                .status(slice.status)
                                .header("Content-Type", slice.content_type)
                                .header("Access-Control-Allow-Origin", "*")
                                .header("Accept-Ranges", slice.accept_ranges.as_deref().unwrap_or("bytes"))
                                .header("Content-Length", slice.bytes.len().to_string());
                            if let Some(cr) = slice.content_range {
                                builder = builder.header("Content-Range", cr);
                            }
                            responder.respond(builder.body(slice.bytes).unwrap());
                        }
                        Err(_) => {
                            let resp = tauri::http::Response::builder()
                                .status(502)
                                .header("Access-Control-Allow-Origin", "*")
                                .body(Vec::new())
                                .unwrap();
                            responder.respond(resp);
                        }
                    }
                    return;
                }

                let target_url = parsed_uri
                    .as_ref()
                    .and_then(|u| {
                        u.query_pairs()
                            .find(|(k, _)| k == "url")
                            .map(|(_, v)| v.to_string())
                    })
                    .unwrap_or_default();

                if proxy_media::validate_public_http_url(&target_url).is_err() {
                    let resp = tauri::http::Response::builder()
                        .status(400)
                        .header("Access-Control-Allow-Origin", "*")
                        .body(Vec::new())
                        .unwrap();
                    responder.respond(resp);
                    return;
                }

                let proxy_url = state.current_settings().proxy_url;
                let cache_dir = state.paths.cache_dir.clone();

                match proxy_media::fetch_thumbnail_cached(&target_url, &proxy_url, &cache_dir).await {
                    Ok((bytes, ct)) => {
                        let resp = tauri::http::Response::builder()
                            .status(200)
                            .header("Content-Type", ct)
                            .header("Access-Control-Allow-Origin", "*")
                            .header("Cache-Control", "public, max-age=86400")
                            .body(bytes)
                            .unwrap();
                        responder.respond(resp);
                    }
                    Err(_) => {
                        let resp = tauri::http::Response::builder()
                            .status(502)
                            .header("Access-Control-Allow-Origin", "*")
                            .body(Vec::new())
                            .unwrap();
                        responder.respond(resp);
                    }
                }
            });
        })
        .setup(move |app| {
            // Start background clipboard watcher
            clipboard::spawn_clipboard_watcher(app.handle().clone(), Arc::clone(&clipboard_enabled));

            // System Tray setup (Windows close-to-tray background downloads)
            let show_i = MenuItem::with_id(app, "show", "打开 MediaDownload / Open", true, None::<&str>)?;
            let quit_i = MenuItem::with_id(app, "quit", "彻底退出 / Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_i, &quit_i])?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("MediaDownload")
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.unminimize();
                            let _ = w.set_focus();
                        }
                    }
                    "quit" => {
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.unminimize();
                            let _ = w.set_focus();
                        }
                    }
                });

            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }
            let _ = tray_builder.build(app);
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let state = window.state::<AppState>();
                if state.current_settings().close_to_tray {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_bootstrap_info,
            commands::save_settings,
            commands::save_x_cookies_text,
            commands::save_x_tokens,
            commands::clear_x_cookies,
            commands::save_tg_api_credentials,
            commands::launch_browser_login,
            commands::test_browser_cookies,
            commands::update_portable_config_dir,
            commands::open_local_file,
            commands::reveal_local_file,
            commands::get_engine_status,
            commands::install_engine,
            commands::test_proxy,
            commands::fetch_x_media,
            commands::cancel_x_fetch,
            commands::list_x_creators,
            commands::list_x_media_cache,
            commands::remove_x_creator,
            commands::clear_all_x_creators,
            commands::clear_x_media_cache,
            commands::inspect_web_url,
            commands::cancel_web_inspect,
            commands::tg_auth_status,
            commands::tg_start_qr_login,
            commands::tg_start_phone_login,
            commands::tg_verify_code,
            commands::tg_verify_password,
            commands::tg_logout,
            commands::tg_list_dialogs,
            commands::tg_list_messages,
            commands::tg_resolve_links,
            commands::tg_guest_preview,
            commands::tg_guest_inspect,
            commands::enqueue_downloads,
            commands::list_download_tasks,
            commands::pause_download_task,
            commands::stop_livestream_task,
            commands::cancel_download_task,
            commands::resume_download_task,
            commands::delete_download_task,
            commands::clear_completed_tasks,
            commands::list_subscriptions,
            commands::add_subscription,
            commands::delete_subscription,
            commands::sync_subscription,
            commands::list_archived_media,
            commands::delete_archived_entry,
            commands::prune_missing_archived_media,
            commands::trigger_power_action,
            commands::check_app_update,
            commands::download_and_apply_update,
            commands::open_update_log,
            commands::export_sanitized_logs,
        ])
        .build(tauri::generate_context!())
        .expect("error while building MediaDownload");

    app.run(move |_app_handle, event| {
        if let RunEvent::Exit = event {
            // Wipe decrypted runtime cookie file (encrypted copy stays safely in secrets_dir)
            let _ = fs::remove_file(&cookie_path_for_exit);
            // Terminate Go tg-engine sidecar cleanly so no orphan process lingers on Windows
            tauri::async_runtime::block_on(tg_for_exit.shutdown());
        }
    });
}
