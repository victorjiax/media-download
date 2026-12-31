use crate::config::AppSettings;
use crate::proxy_media::build_http_client;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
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
/// 2. Managed engines directory (`data/engines/`)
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

    // Fallback: check system PATH via `where` / `which`
    let finder = if cfg!(windows) { "where" } else { "which" };
    if let Ok(out) = std::process::Command::new(finder).arg(base).output() {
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
    match cmd.output().await {
        Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout)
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

    let ytdlp_ver = match &ytdlp_path {
        Some(p) => probe_version(p, &["--version"]).await,
        None => String::new(),
    };
    let gdl_ver = match &gdl_path {
        Some(p) => probe_version(p, &["--version"]).await,
        None => String::new(),
    };
    let ff_ver = match &ff_path {
        Some(p) => {
            let v = probe_version(p, &["-version"]).await;
            v.split_whitespace().take(3).collect::<Vec<_>>().join(" ")
        }
        None => String::new(),
    };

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
                "https://github.com/mikf/gallery-dl/releases/latest/download/gallery-dl.exe".to_string()
            } else {
                "https://github.com/mikf/gallery-dl/releases/latest/download/gallery-dl.bin".to_string()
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
            version: if tg_path.is_some() { "1.0.0 (gotd/td)".to_string() } else { String::new() },
            path: tg_path.map(|p| p.to_string_lossy().to_string()).unwrap_or_default(),
            license: "MIT / Apache-2.0".to_string(),
            download_url: String::new(),
        },
    }
}

/// Downloads an official single-file engine binary (`yt-dlp` or `gallery-dl`) into `engines_dir`
/// and returns its computed SHA-256 hex digest for transparent verification.
pub async fn download_managed_engine(
    engine_name: &str,
    proxy_url: &str,
    engines_dir: &Path,
) -> Result<String, String> {
    let (url, filename) = match engine_name {
        "yt-dlp" => {
            if cfg!(windows) {
                ("https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe", "yt-dlp.exe")
            } else {
                ("https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp", "yt-dlp")
            }
        }
        "gallery-dl" => {
            if cfg!(windows) {
                ("https://github.com/mikf/gallery-dl/releases/latest/download/gallery-dl.exe", "gallery-dl.exe")
            } else {
                ("https://github.com/mikf/gallery-dl/releases/latest/download/gallery-dl.bin", "gallery-dl")
            }
        }
        "ffmpeg" => {
            if !cfg!(windows) {
                return Err("On Linux/macOS, please install ffmpeg via your system package manager (e.g. apt install ffmpeg / brew install ffmpeg).".to_string());
            }
            let url = "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip";
            let client = build_http_client(proxy_url)?;
            let resp = client
                .get(url)
                .send()
                .await
                .map_err(|e| format!("Failed to fetch ffmpeg archive: {} (check proxy settings)", e))?;
            if !resp.status().is_success() {
                return Err(format!("Download ffmpeg failed with HTTP {}", resp.status()));
            }
            let zip_bytes = resp.bytes().await.map_err(|e| format!("Read ffmpeg archive failed: {}", e))?;
            let mut hasher = Sha256::new();
            hasher.update(&zip_bytes);
            let sha = hex::encode(hasher.finalize());

            fs::create_dir_all(engines_dir).map_err(|e| e.to_string())?;
            let cursor = std::io::Cursor::new(zip_bytes);
            let mut archive = zip::ZipArchive::new(cursor)
                .map_err(|e| format!("Failed to open ffmpeg zip archive: {}", e))?;

            let mut extracted_ffmpeg = false;
            for i in 0..archive.len() {
                let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
                let name = entry.name().to_string();
                let lower = name.to_lowercase();
                if lower.ends_with("/ffmpeg.exe") || lower == "ffmpeg.exe" || lower.ends_with("/ffprobe.exe") {
                    let target_name = if lower.ends_with("ffprobe.exe") { "ffprobe.exe" } else { "ffmpeg.exe" };
                    let tmp_path = engines_dir.join(format!("{}.tmp", target_name));
                    let final_path = engines_dir.join(target_name);
                    let mut out_file = fs::File::create(&tmp_path).map_err(|e| e.to_string())?;
                    std::io::copy(&mut entry, &mut out_file).map_err(|e| e.to_string())?;
                    drop(out_file);
                    fs::rename(&tmp_path, &final_path).map_err(|e| e.to_string())?;
                    if target_name == "ffmpeg.exe" {
                        extracted_ffmpeg = true;
                    }
                }
            }
            if !extracted_ffmpeg {
                return Err("ffmpeg.exe was not found inside the downloaded archive".to_string());
            }
            return Ok(sha);
        }
        _ => return Err(format!("Unknown engine: {}", engine_name)),
    };

    let client = build_http_client(proxy_url)?;
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Failed to fetch {}: {} (check proxy settings)", engine_name, e))?;

    if !resp.status().is_success() {
        return Err(format!("Download {} failed with HTTP {}", engine_name, resp.status()));
    }

    let bytes = resp.bytes().await.map_err(|e| format!("Read bytes failed: {}", e))?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    let sha = hex::encode(hasher.finalize());

    fs::create_dir_all(engines_dir).map_err(|e| e.to_string())?;
    let tmp_path = engines_dir.join(format!("{}.tmp", filename));
    let final_path = engines_dir.join(filename);

    {
        let mut f = fs::File::create(&tmp_path).map_err(|e| e.to_string())?;
        f.write_all(&bytes).map_err(|e| e.to_string())?;
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp_path, fs::Permissions::from_mode(0o755));
    }

    fs::rename(&tmp_path, &final_path).map_err(|e| format!("Install {} failed: {}", engine_name, e))?;
    Ok(sha)
}
