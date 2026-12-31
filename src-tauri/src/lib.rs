mod clipboard;
mod commands;
mod config;
mod db;
mod engines;
mod proxy_media;
mod scheduler;
mod tg_adapter;
mod utils;
mod web_adapter;
mod x_adapter;

use commands::AppState;
use config::{load_secret_file, AppPaths, AppSettings};
use db::Database;
use scheduler::DownloadScheduler;
use std::fs;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Manager, WindowEvent};
use tg_adapter::TgSidecar;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let paths = Arc::new(AppPaths::resolve().expect("Failed to initialize MediaVault data paths"));
    let db = Arc::new(Database::open(&paths.db_path).expect("Failed to open SQLite database"));

    let settings: AppSettings = db
        .get_kv("app_settings")
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| AppSettings::default_for_dir(&paths.data_dir));

    // Hydrate runtime cookie file from DPAPI encrypted secret if present
    if let Some(cookies) = load_secret_file(&paths.secrets_dir, "x_cookies") {
        let _ = fs::write(&paths.runtime_cookie_path, cookies.as_bytes());
    }

    let clipboard_enabled = Arc::new(AtomicBool::new(settings.clipboard_watch));
    let max_conc = settings.max_concurrent_downloads as usize;

    let app_state = AppState {
        paths: Arc::clone(&paths),
        db: Arc::clone(&db),
        settings: Mutex::new(settings),
        scheduler: DownloadScheduler::new(max_conc),
        tg: Arc::new(TgSidecar::new()),
        clipboard_enabled: Arc::clone(&clipboard_enabled),
        runtime_logs: Mutex::new(vec!["MediaVault core initialized".to_string()]),
    };

    tauri::Builder::default()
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
            // Routes remote X/Web thumbnail requests through MediaVault's configured HTTP/SOCKS5 proxy + disk cache
            let app = ctx.app_handle().clone();
            let uri = request.uri().to_string();
            tauri::async_runtime::spawn(async move {
                let target_url = url::Url::parse(&uri)
                    .ok()
                    .and_then(|u| {
                        u.query_pairs()
                            .find(|(k, _)| k == "url")
                            .map(|(_, v)| v.to_string())
                    })
                    .unwrap_or_default();

                if !(target_url.starts_with("http://") || target_url.starts_with("https://")) {
                    let resp = tauri::http::Response::builder()
                        .status(400)
                        .body(Vec::new())
                        .unwrap();
                    responder.respond(resp);
                    return;
                }

                let state = app.state::<AppState>();
                let proxy_url = state.current_settings().proxy_url;
                let cache_dir = state.paths.cache_dir.clone();

                match proxy_media::fetch_thumbnail_cached(&target_url, &proxy_url, &cache_dir).await {
                    Ok((bytes, ct)) => {
                        let resp = tauri::http::Response::builder()
                            .status(200)
                            .header("Content-Type", ct)
                            .header("Cache-Control", "public, max-age=86400")
                            .body(bytes)
                            .unwrap();
                        responder.respond(resp);
                    }
                    Err(_) => {
                        let resp = tauri::http::Response::builder()
                            .status(502)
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
            let show_i = MenuItem::with_id(app, "show", "打开 MediaVault / Open", true, None::<&str>)?;
            let quit_i = MenuItem::with_id(app, "quit", "彻底退出 / Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_i, &quit_i])?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&menu)
                .tooltip("MediaVault")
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
            commands::save_tg_api_credentials,
            commands::get_engine_status,
            commands::install_engine,
            commands::test_proxy,
            commands::fetch_x_media,
            commands::list_x_creators,
            commands::list_x_media_cache,
            commands::remove_x_creator,
            commands::clear_all_x_creators,
            commands::clear_x_media_cache,
            commands::inspect_web_url,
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
            commands::trigger_power_action,
            commands::export_sanitized_logs,
        ])
        .run(tauri::generate_context!())
        .expect("error while running MediaVault");
}
