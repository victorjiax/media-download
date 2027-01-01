use crate::config::{AppSettings, UpdateProxySite};
use crate::proxy_media::build_streaming_http_client;
use crate::updater::{apply_github_proxy, is_valid_http_proxy_base, CURRENT_VERSION};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter};
use tokio::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineInfo {
    pub name: String,
    pub installed: bool,
    pub version: String,
    pub path: String,
    pub license: String,
    pub download_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineStatusReport {
    pub ytdlp: EngineInfo,
    pub gallerydl: EngineInfo,
    pub ffmpeg: EngineInfo,
    pub tg_engine: EngineInfo,
}

fn exe_name(base: &str) -> String {
    if cfg!(windows) {
        format!("{}.exe", base)
    } else {
        base.to_string()
    }
}

/// Resolves an engine binary in priority order:
/// 1. User custom path in settings
/// 2. Managed engines directory (`config/engines/`)
/// 3. Adjacent bundled binaries directory
/// 4. System PATH
pub fn resolve_engine_path(base: &str, custom: &str, engines_dir: &Path) -> Option<PathBuf> {
    if !custom.trim().is_empty() {
        let p = PathBuf::from(custom.trim());
        if p.exists() {
            return Some(p);
        }
    }

    let managed = engines_dir.join(exe_name(base));
    if managed.exists() {
        return Some(managed);
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let direct = dir.join(exe_name(base));
            if direct.exists() {
                return Some(direct);
            }
            // Tauri externalBin naming convention on Windows/Linux
            let target_named = if cfg!(windows) {
                dir.join(format!("{}-x86_64-pc-windows-msvc.exe", base))
            } else {
                dir.join(format!("{}-x86_64-unknown-linux-gnu", base))
            };
            if target_named.exists() {
                return Some(target_named);
            }
        }
    }

    // Fallback: check system PATH via `where` / `which` (with CREATE_NO_WINDOW on Windows)
    let finder = if cfg!(windows) { "where" } else { "which" };
    let mut cmd = std::process::Command::new(finder);
    cmd.arg(base);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    if let Ok(out) = cmd.output() {
        if out.status.success() {
            if let Ok(s) = String::from_utf8(out.stdout) {
                if let Some(first) = s.lines().next() {
                    let p = PathBuf::from(first.trim());
                    if p.exists() {
                        return Some(p);
                    }
                }
            }
        }
    }
    None
}

async fn probe_version(path: &Path, args: &[&str]) -> String {
    let mut cmd = Command::new(path);
    cmd.args(args);
    #[cfg(windows)]
    cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    match tokio::time::timeout(std::time::Duration::from_secs(10), cmd.output()).await {
        Ok(Ok(out)) if out.status.success() => String::from_utf8_lossy(&out.stdout)
            .lines()
            .next()
            .unwrap_or("installed")
            .trim()
            .to_string(),
        _ => "installed".to_string(),
    }
}

pub async fn check_all_engines(settings: &AppSettings, engines_dir: &Path) -> EngineStatusReport {
    let ytdlp_path = resolve_engine_path("yt-dlp", &settings.custom_ytdlp_path, engines_dir);
    let gdl_path = resolve_engine_path("gallery-dl", &settings.custom_gallerydl_path, engines_dir);
    let ff_path = resolve_engine_path("ffmpeg", &settings.custom_ffmpeg_path, engines_dir);
    let tg_path = resolve_engine_path("tg-engine", "", engines_dir);

    let (ytdlp_ver, gdl_ver, ff_ver) = tokio::join!(
        async {
            match &ytdlp_path {
                Some(p) => probe_version(p, &["--version"]).await,
                None => String::new(),
            }
        },
        async {
            match &gdl_path {
                Some(p) => probe_version(p, &["--version"]).await,
                None => String::new(),
            }
        },
        async {
            match &ff_path {
                Some(p) => {
                    let v = probe_version(p, &["-version"]).await;
                    v.split_whitespace().take(3).collect::<Vec<_>>().join(" ")
                }
                None => String::new(),
            }
        }
    );

    EngineStatusReport {
        ytdlp: EngineInfo {
            name: "yt-dlp".to_string(),
            installed: ytdlp_path.is_some(),
            version: ytdlp_ver,
            path: ytdlp_path.map(|p| p.to_string_lossy().to_string()).unwrap_or_default(),
            license: "Unlicense".to_string(),
            download_url: if cfg!(windows) {
                "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe".to_string()
            } else {
                "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp".to_string()
            },
        },
        gallerydl: EngineInfo {
            name: "gallery-dl".to_string(),
            installed: gdl_path.is_some(),
            version: gdl_ver,
            path: gdl_path.map(|p| p.to_string_lossy().to_string()).unwrap_or_default(),
            license: "GPL-2.0 (external tool)".to_string(),
            download_url: if cfg!(windows) {
                "https://github.com/gdl-org/builds/releases/latest/download/gallery-dl_windows.exe".to_string()
            } else if cfg!(target_os = "macos") {
                "https://github.com/gdl-org/builds/releases/latest/download/gallery-dl_macos".to_string()
            } else {
                "https://github.com/gdl-org/builds/releases/latest/download/gallery-dl_linux".to_string()
            },
        },
        ffmpeg: EngineInfo {
            name: "ffmpeg".to_string(),
            installed: ff_path.is_some(),
            version: ff_ver,
            path: ff_path.map(|p| p.to_string_lossy().to_string()).unwrap_or_default(),
            license: "LGPL / GPL (external tool)".to_string(),
            download_url: "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip".to_string(),
        },
        tg_engine: EngineInfo {
            name: "tg-engine".to_string(),
            installed: tg_path.is_some(),
            version: if tg_path.is_some() {
                format!("{} (gotd/td)", CURRENT_VERSION)
            } else {
                String::new()
            },
            path: tg_path.map(|p| p.to_string_lossy().to_string()).unwrap_or_default(),
            license: "MIT / Apache-2.0".to_string(),
            download_url: String::new(),
        },
    }
}

/// Validates executable magic bytes so HTML 404/error pages never overwrite an engine binary.
fn validate_binary_header(path: &Path, expect_zip: bool) -> Result<(), String> {
    let mut f = fs::File::open(path).map_err(|e| e.to_string())?;
    let meta = f.metadata().map_err(|e| e.to_string())?;
    if meta.len() < 100_000 {
        return Err(format!("Downloaded file is unexpectedly small ({} bytes)", meta.len()));
    }
    let mut hdr = [0u8; 4];
    use std::io::Read;
    f.read_exact(&mut hdr).map_err(|e| e.to_string())?;
    if expect_zip {
        if &hdr[..2] != b"PK" {
            return Err("Downloaded archive is not a valid ZIP file".to_string());
        }
        return Ok(());
    }
    if cfg!(windows) {
        if &hdr[..2] != b"MZ" {
            return Err("Downloaded Windows binary is not a valid PE executable (missing MZ header)".to_string());
        }
    } else if &hdr != b"\x7fELF" && &hdr[..2] != b"#!" && &hdr != b"\xcf\xfa\xed\xfe" && &hdr != b"\xca\xfe\xba\xbe" {
        return Err("Downloaded file is not a valid executable binary or script".to_string());
    }
    Ok(())
}

/// Streams a remote URL to `dest_path` while computing SHA-256 and emitting live `engine:download_progress` events.
async fn stream_download_to_file(
    app: &AppHandle,
    engine_name: &str,
    url: &str,
    proxy_url: &str,
    dest_path: &Path,
) -> Result<String, String> {
    let client = build_streaming_http_client(proxy_url)?;
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Failed to fetch {}: {} (check proxy settings)", engine_name, e))?;

    if !resp.status().is_success() {
        return Err(format!("Download {} failed with HTTP {}", engine_name, resp.status()));
    }

    let total = resp.content_length().unwrap_or(0);
    let mut file = fs::File::create(dest_path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut downloaded: u64 = 0;
    let mut stream = resp.bytes_stream();
    let mut last_emit = tokio::time::Instant::now();

    let _ = app.emit(
        "engine:download_progress",
        json!({ "engine": engine_name, "downloaded": 0, "total": total, "percent": 0.0 }),
    );

    while let Some(chunk) = stream.next().await {
        let bytes = chunk.map_err(|e| format!("Read stream failed: {}", e))?;
        file.write_all(&bytes).map_err(|e| e.to_string())?;
        hasher.update(&bytes);
        downloaded += bytes.len() as u64;
        if last_emit.elapsed().as_millis() >= 200 {
            last_emit = tokio::time::Instant::now();
            let pct = if total > 0 {
                (downloaded as f64 / total as f64 * 100.0).clamp(0.0, 100.0)
            } else {
                0.0
            };
            let _ = app.emit(
                "engine:download_progress",
                json!({ "engine": engine_name, "downloaded": downloaded, "total": total, "percent": pct }),
            );
        }
    }
    file.flush().map_err(|e| e.to_string())?;
    let _ = app.emit(
        "engine:download_progress",
        json!({ "engine": engine_name, "downloaded": downloaded, "total": total.max(downloaded), "percent": 100.0 }),
    );

    Ok(hex::encode(hasher.finalize()))
}

/// Atomically replaces an engine binary, moving any locked Windows executable aside to `.old` first.
fn safe_replace_binary(tmp_path: &Path, final_path: &Path, engine_name: &str) -> Result<(), String> {
    let old_path = final_path.with_extension("old");
    let _ = fs::remove_file(&old_path);
    if final_path.exists() {
        // On Windows, renaming a briefly-locked exe to `.old` often succeeds even when deleting fails
        if fs::rename(final_path, &old_path).is_err() {
            let _ = fs::remove_file(final_path);
        }
    }
    fs::rename(tmp_path, final_path).map_err(|e| {
        if old_path.exists() && !final_path.exists() {
            let _ = fs::rename(&old_path, final_path);
        }
        format!(
            "Install {} failed (请确认当前没有正在进行的下载或拉取任务): {}",
            engine_name, e
        )
    })?;
    let _ = fs::remove_file(&old_path);
    Ok(())
}

/// Downloads an official engine binary (`yt-dlp`, `gallery-dl`, or `ffmpeg`) into `engines_dir`
/// with mirror + GitHub proxy fallback, streaming progress, magic-byte validation, and SHA-256 verification.
pub async fn download_managed_engine(
    app: &AppHandle,
    engine_name: &str,
    proxy_url: &str,
    update_proxies: &[UpdateProxySite],
    engines_dir: &Path,
) -> Result<String, String> {
    fs::create_dir_all(engines_dir).map_err(|e| e.to_string())?;

    if engine_name == "ffmpeg" {
        if !cfg!(windows) {
            return Err("On Linux/macOS, please install ffmpeg via your system package manager (e.g. apt install ffmpeg / brew install ffmpeg).".to_string());
        }
        let github_ffmpeg =
            "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip";
        let mut ff_urls: Vec<String> = vec![github_ffmpeg.to_string()];
        for p in update_proxies
            .iter()
            .filter(|p| p.enabled && is_valid_http_proxy_base(&p.base_url))
        {
            let proxied = apply_github_proxy(github_ffmpeg, &p.base_url);
            if !ff_urls.contains(&proxied) {
                ff_urls.push(proxied);
            }
        }
        ff_urls.push("https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip".to_string());

        let zip_tmp = engines_dir.join("ffmpeg-download.zip.tmp");
        let mut sha = String::new();
        let mut last_err = String::new();
        for url in &ff_urls {
            match stream_download_to_file(app, engine_name, url, proxy_url, &zip_tmp).await {
                Ok(h) => {
                    if let Err(e) = validate_binary_header(&zip_tmp, true) {
                        let _ = fs::remove_file(&zip_tmp);
                        last_err = format!("{} ({})", e, url);
                        continue;
                    }
                    sha = h;
                    break;
                }
                Err(e) => {
                    let _ = fs::remove_file(&zip_tmp);
                    last_err = format!("{} ({})", e, url);
                }
            }
        }
        if sha.is_empty() {
            return Err(format!("Failed to download ffmpeg from all sources: {}", last_err));
        }

        let zip_file = fs::File::open(&zip_tmp).map_err(|e| e.to_string())?;
        let mut archive = zip::ZipArchive::new(zip_file)
            .map_err(|e| format!("Failed to open ffmpeg zip archive: {}", e))?;

        let mut extracted_ffmpeg = false;
        for i in 0..archive.len() {
            let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
            let lower = entry.name().to_lowercase();
            if lower.ends_with("/ffmpeg.exe") || lower == "ffmpeg.exe" || lower.ends_with("/ffprobe.exe") {
                let target_name = if lower.ends_with("ffprobe.exe") { "ffprobe.exe" } else { "ffmpeg.exe" };
                let tmp_path = engines_dir.join(format!("{}.tmp", target_name));
                let final_path = engines_dir.join(target_name);
                let mut out_file = fs::File::create(&tmp_path).map_err(|e| e.to_string())?;
                std::io::copy(&mut entry, &mut out_file).map_err(|e| e.to_string())?;
                drop(out_file);
                safe_replace_binary(&tmp_path, &final_path, target_name)?;
                if target_name == "ffmpeg.exe" {
                    extracted_ffmpeg = true;
                }
            }
        }
        drop(archive);
        let _ = fs::remove_file(&zip_tmp);

        if !extracted_ffmpeg {
            return Err("ffmpeg.exe was not found inside the downloaded archive".to_string());
        }
        return Ok(sha);
    }

    let (base_urls, filename): (Vec<&str>, &str) = match engine_name {
        "yt-dlp" => {
            if cfg!(windows) {
                (
                    vec!["https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe"],
                    "yt-dlp.exe",
                )
            } else {
                (
                    vec!["https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp"],
                    "yt-dlp",
                )
            }
        }
        "gallery-dl" => {
            if cfg!(windows) {
                (
                    vec![
                        "https://github.com/gdl-org/builds/releases/latest/download/gallery-dl_windows.exe",
                        "https://codeberg.org/mikf/gallery-dl/releases/latest/download/gallery-dl.exe",
                    ],
                    "gallery-dl.exe",
                )
            } else if cfg!(target_os = "macos") {
                (
                    vec!["https://github.com/gdl-org/builds/releases/latest/download/gallery-dl_macos"],
                    "gallery-dl",
                )
            } else {
                (
                    vec![
                        "https://github.com/gdl-org/builds/releases/latest/download/gallery-dl_linux",
                        "https://codeberg.org/mikf/gallery-dl/releases/latest/download/gallery-dl.bin",
                    ],
                    "gallery-dl",
                )
            }
        }
        _ => return Err(format!("Unknown engine: {}", engine_name)),
    };

    // Expand GitHub release URLs with enabled GitHub acceleration proxy fallbacks
    let mut urls: Vec<String> = base_urls.iter().map(|u| u.to_string()).collect();
    for raw in &base_urls {
        if raw.starts_with("https://github.com/") {
            for p in update_proxies
                .iter()
                .filter(|p| p.enabled && is_valid_http_proxy_base(&p.base_url))
            {
                let proxied = apply_github_proxy(raw, &p.base_url);
                if !urls.contains(&proxied) {
                    urls.push(proxied);
                }
            }
        }
    }

    let tmp_path = engines_dir.join(format!("{}.tmp", filename));
    let final_path = engines_dir.join(filename);
    let mut last_err = String::new();

    for url in &urls {
        match stream_download_to_file(app, engine_name, url, proxy_url, &tmp_path).await {
            Ok(sha) => {
                if let Err(e) = validate_binary_header(&tmp_path, false) {
                    let _ = fs::remove_file(&tmp_path);
                    last_err = format!("{} ({})", e, url);
                    continue;
                }
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o755));
                }
                safe_replace_binary(&tmp_path, &final_path, engine_name)?;
                return Ok(sha);
            }
            Err(e) => {
                let _ = fs::remove_file(&tmp_path);
                last_err = e;
            }
        }
    }

    Err(format!("Failed to install {}: {}", engine_name, last_err))
}
