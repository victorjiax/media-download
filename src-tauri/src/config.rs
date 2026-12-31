use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Fallback proxy/parser site for guest (unauthenticated) Telegram link downloads.
/// - `kind == "mirror"`: a `t.me`-compatible reverse proxy base (app auto-retries inside app).
/// - `kind == "web"`: an external online Telegram downloader website (auto-copies link & opens in browser).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TgProxySite {
    pub name: String,
    pub url_template: String,
    pub kind: String, // "mirror" | "web"
    #[serde(default = "default_true")]
    pub enabled: bool,
}

pub fn default_tg_guest_proxies() -> Vec<TgProxySite> {
    vec![
        TgProxySite {
            name: "Telegram Web Preview (t.me/s)".to_string(),
            url_template: "https://t.me/s/{channel}/{id}".to_string(),
            kind: "mirror".to_string(),
            enabled: true,
        },
        TgProxySite {
            name: "TelegramDownloader".to_string(),
            url_template: "https://telegramdownloader.net/".to_string(),
            kind: "web".to_string(),
            enabled: true,
        },
        TgProxySite {
            name: "DownloadVideos365 (TG)".to_string(),
            url_template: "https://www.downloadvideos365.com/en/Telegram".to_string(),
            kind: "web".to_string(),
            enabled: true,
        },
    ]
}

/// GitHub release acceleration / reverse-proxy site used as fallback when direct GitHub fails.
/// Supports either a prefix (e.g. `https://ghfast.top/`) or a `{url}` placeholder template.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProxySite {
    pub name: String,
    pub base_url: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

pub fn default_update_proxies() -> Vec<UpdateProxySite> {
    vec![
        UpdateProxySite {
            name: "ghfast.top (国内加速)".to_string(),
            base_url: "https://ghfast.top/".to_string(),
            enabled: true,
        },
        UpdateProxySite {
            name: "gh-proxy.com (镜像加速)".to_string(),
            base_url: "https://gh-proxy.com/".to_string(),
            enabled: true,
        },
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub download_dir: String,
    pub naming_template: String,
    pub proxy_url: String,
    pub max_concurrent_downloads: u32,
    #[serde(default)]
    pub speed_limit_kbps: u64, // 0 = unlimited
    pub x_request_delay_ms: u64,
    pub tg_workers: u32,
    pub clipboard_watch: bool,
    pub close_to_tray: bool,
    #[serde(default = "default_true")]
    pub notify_on_complete: bool,
    #[serde(default = "default_power_none")]
    pub on_queue_complete: String, // "none" | "sleep" | "shutdown"
    pub language: String, // "zh" | "en"
    pub theme: String,    // "system" | "light" | "dark"
    pub export_metadata: bool,
    pub gif_to_real_gif: bool,
    pub skip_archived: bool,
    pub disclaimer_accepted: bool,
    pub cookie_mode: String,    // "file" | "browser"
    pub cookie_browser: String, // "firefox" | "chrome" | "edge"
    pub tg_api_id: Option<i32>,
    #[serde(default = "default_tg_guest_proxies")]
    pub tg_guest_proxies: Vec<TgProxySite>,
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
    #[serde(default = "default_update_proxies")]
    pub update_proxies: Vec<UpdateProxySite>,
    pub custom_ytdlp_path: String,
    pub custom_gallerydl_path: String,
    pub custom_ffmpeg_path: String,
}

fn default_true() -> bool {
    true
}

fn default_power_none() -> String {
    "none".to_string()
}

impl AppSettings {
    pub fn default_for_paths(paths: &AppPaths) -> Self {
        let default_dl = if paths.is_portable {
            paths.exe_dir.join("downloads")
        } else {
            dirs::download_dir()
                .unwrap_or_else(|| paths.data_dir.clone())
                .join("MediaDownload")
        };
        let _ = fs::create_dir_all(&default_dl);
        Self {
            download_dir: default_dl.to_string_lossy().to_string(),
            naming_template: "{platform}/{author}/{YYYY-MM}/{date}_{id}_{index}.{ext}".to_string(),
            proxy_url: String::new(),
            max_concurrent_downloads: 3,
            speed_limit_kbps: 0,
            x_request_delay_ms: 1200,
            tg_workers: 8,
            clipboard_watch: true,
            close_to_tray: true,
            notify_on_complete: true,
            on_queue_complete: "none".to_string(),
            language: "zh".to_string(),
            theme: "system".to_string(),
            export_metadata: false,
            gif_to_real_gif: false,
            skip_archived: true,
            disclaimer_accepted: false,
            cookie_mode: "file".to_string(),
            cookie_browser: "firefox".to_string(),
            tg_api_id: None,
            tg_guest_proxies: default_tg_guest_proxies(),
            auto_check_updates: true,
            update_proxies: default_update_proxies(),
            custom_ytdlp_path: String::new(),
            custom_gallerydl_path: String::new(),
            custom_ffmpeg_path: String::new(),
        }
    }
}

/// Resolves application data/config directory.
/// When `portable.flag` exists next to the executable:
/// - Defaults to `<exe_dir>/config` (or custom `config_dir=...` inside `portable.flag`).
/// - Default download directory is `<exe_dir>/downloads`.
/// - Seamlessly migrates legacy `./data` / `mediavault.db` if upgrading from v1.0.0.
pub struct AppPaths {
    pub is_portable: bool,
    pub exe_dir: PathBuf,
    pub portable_flag_path: PathBuf,
    pub data_dir: PathBuf,
    pub db_path: PathBuf,
    pub engines_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub secrets_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub tg_session_path: PathBuf,
    pub runtime_cookie_path: PathBuf,
}

/// Parses optional `config_dir=<path>` from `portable.flag` content.
pub fn parse_portable_config_dir(flag_content: &str, exe_dir: &Path) -> PathBuf {
    for line in flag_content.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("config_dir=") {
            let val = rest.trim().trim_matches('"');
            if !val.is_empty() {
                let p = PathBuf::from(val);
                return if p.is_absolute() { p } else { exe_dir.join(p) };
            }
        }
    }
    exe_dir.join("config")
}

/// Updates `config_dir=` inside `portable.flag` and copies current config/DB/secrets/engines to the new directory.
pub fn migrate_portable_config_dir(paths: &AppPaths, new_dir: &Path) -> Result<String, String> {
    if !paths.is_portable {
        return Err("Custom local config directory is only available in Portable mode.".to_string());
    }
    if new_dir.as_os_str().is_empty() {
        return Err("Target config directory cannot be empty".to_string());
    }
    let src_canon = fs::canonicalize(&paths.data_dir).unwrap_or_else(|_| paths.data_dir.clone());
    let normalized_new = if new_dir.is_absolute() {
        new_dir.to_path_buf()
    } else {
        paths.exe_dir.join(new_dir)
    };
    if normalized_new == paths.data_dir || normalized_new == src_canon {
        return Ok(normalized_new.to_string_lossy().to_string());
    }
    // Guard against infinite recursion when target is nested inside the current config directory
    if normalized_new.starts_with(&paths.data_dir) || normalized_new.starts_with(&src_canon) {
        return Err(
            "Target config directory cannot be inside the current config directory.".to_string(),
        );
    }

    fs::create_dir_all(&normalized_new)
        .map_err(|e| format!("Failed to create directory: {}", e))?;

    let dst_canon = fs::canonicalize(&normalized_new).unwrap_or_else(|_| normalized_new.clone());
    if dst_canon.starts_with(&src_canon) {
        return Err(
            "Target config directory cannot be inside the current config directory.".to_string(),
        );
    }

    copy_dir_recursive(&paths.data_dir, &normalized_new)?;

    let flag_body = format!("portable=true\nconfig_dir={}\n", normalized_new.to_string_lossy());
    fs::write(&paths.portable_flag_path, flag_body)
        .map_err(|e| format!("Failed to update portable.flag: {}", e))?;

    Ok(normalized_new.to_string_lossy().to_string())
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    if !src.exists() {
        return Ok(());
    }
    fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    for entry in fs::read_dir(src).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let file_name = entry.file_name();
        let name_str = file_name.to_string_lossy();
        // Skip ephemeral plaintext runtime cookie & SQLite transient lock files
        if name_str == "cookies.runtime.txt"
            || name_str.ends_with(".db-shm")
            || name_str.ends_with(".db-wal")
        {
            continue;
        }
        let ty = entry.file_type().map_err(|e| e.to_string())?;
        let dst_path = dst.join(&file_name);
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &dst_path)?;
        } else if ty.is_file() {
            let is_critical = name_str.ends_with(".db") || name_str.ends_with(".enc") || name_str == "tg.session";
            if let Err(e) = fs::copy(entry.path(), &dst_path) {
                if is_critical {
                    return Err(format!("Failed to migrate {}: {}", name_str, e));
                }
            }
        }
    }
    Ok(())
}

impl AppPaths {
    pub fn resolve() -> Result<Self, String> {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));

        let portable_flag_path = exe_dir.join("portable.flag");
        let is_portable = portable_flag_path.exists();

        let data_dir = if is_portable {
            let flag_text = fs::read_to_string(&portable_flag_path).unwrap_or_default();
            let resolved = parse_portable_config_dir(&flag_text, &exe_dir);
            // Upgrade compatibility: if legacy `./data` exists and default `./config` does not, reuse/migrate cleanly
            let legacy_data = exe_dir.join("data");
            if resolved == exe_dir.join("config") && !resolved.exists() && legacy_data.exists() {
                let _ = copy_dir_recursive(&legacy_data, &resolved);
            }
            resolved
        } else {
            let new_dir = dirs::data_dir()
                .unwrap_or_else(|| exe_dir.clone())
                .join("MediaDownload");
            let legacy_dir = dirs::data_dir()
                .unwrap_or_else(|| exe_dir.clone())
                .join("MediaVault");
            if !new_dir.exists() && legacy_dir.exists() {
                let _ = copy_dir_recursive(&legacy_dir, &new_dir);
            }
            new_dir
        };

        let engines_dir = data_dir.join("engines");
        let cache_dir = data_dir.join("cache").join("thumbs");
        let secrets_dir = data_dir.join("secrets");
        let logs_dir = data_dir.join("logs");

        for dir in [&data_dir, &engines_dir, &cache_dir, &secrets_dir, &logs_dir] {
            fs::create_dir_all(dir).map_err(|e| format!("Failed to create dir {:?}: {}", dir, e))?;
        }

        // Seamless DB rename compatibility (mediavault.db -> mediadownload.db)
        let db_path = data_dir.join("mediadownload.db");
        let legacy_db = data_dir.join("mediavault.db");
        if !db_path.exists() && legacy_db.exists() {
            let _ = fs::copy(&legacy_db, &db_path);
        }

        Ok(Self {
            is_portable,
            exe_dir,
            portable_flag_path,
            db_path,
            tg_session_path: secrets_dir.join("tg.session"),
            runtime_cookie_path: secrets_dir.join("cookies.runtime.txt"),
            data_dir,
            engines_dir,
            cache_dir,
            secrets_dir,
            logs_dir,
        })
    }
}

/// Encrypts sensitive credentials using Windows DPAPI (`CryptProtectData`) on Windows,
/// or base64-encoded user-only files on non-Windows dev environments.
pub fn protect_secret(plaintext: &[u8]) -> Result<String, String> {
    #[cfg(windows)]
    {
        use std::ptr;
        use windows_sys::Win32::Foundation::LocalFree;
        use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CRYPT_INTEGER_BLOB};

        let mut in_blob = CRYPT_INTEGER_BLOB {
            cbData: plaintext.len() as u32,
            pbData: plaintext.as_ptr() as *mut u8,
        };
        let mut out_blob = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: ptr::null_mut(),
        };

        let ok = unsafe {
            CryptProtectData(
                &mut in_blob,
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                0,
                &mut out_blob,
            )
        };
        if ok == 0 {
            return Err("Windows DPAPI CryptProtectData failed".to_string());
        }
        let slice = unsafe { std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize) };
        let encoded = B64.encode(slice);
        unsafe {
            LocalFree(out_blob.pbData as *mut core::ffi::c_void);
        }
        Ok(format!("dpapi:{}", encoded))
    }

    #[cfg(not(windows))]
    {
        Ok(format!("plain:{}", B64.encode(plaintext)))
    }
}

/// Decrypts a previously protected secret string.
pub fn unprotect_secret(encoded: &str) -> Result<Vec<u8>, String> {
    #[cfg(windows)]
    {
        if let Some(rest) = encoded.strip_prefix("dpapi:") {
            use std::ptr;
            use windows_sys::Win32::Foundation::LocalFree;
            use windows_sys::Win32::Security::Cryptography::{CryptUnprotectData, CRYPT_INTEGER_BLOB};

            let raw = B64.decode(rest).map_err(|e| format!("base64 decode: {}", e))?;
            let mut in_blob = CRYPT_INTEGER_BLOB {
                cbData: raw.len() as u32,
                pbData: raw.as_ptr() as *mut u8,
            };
            let mut out_blob = CRYPT_INTEGER_BLOB {
                cbData: 0,
                pbData: ptr::null_mut(),
            };
            let ok = unsafe {
                CryptUnprotectData(
                    &mut in_blob,
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    0,
                    &mut out_blob,
                )
            };
            if ok == 0 {
                return Err("Windows DPAPI CryptUnprotectData failed".to_string());
            }
            let data = unsafe {
                std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize).to_vec()
            };
            unsafe {
                LocalFree(out_blob.pbData as *mut core::ffi::c_void);
            }
            return Ok(data);
        }
    }

    if let Some(rest) = encoded.strip_prefix("plain:") {
        return B64.decode(rest).map_err(|e| format!("base64 decode: {}", e));
    }
    Ok(encoded.as_bytes().to_vec())
}

pub fn save_secret_file(secrets_dir: &Path, name: &str, value: &str) -> Result<(), String> {
    let protected = protect_secret(value.as_bytes())?;
    let path = secrets_dir.join(format!("{}.enc", name));
    fs::write(&path, protected).map_err(|e| format!("write secret failed: {}", e))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

pub fn load_secret_file(secrets_dir: &Path, name: &str) -> Option<String> {
    let path = secrets_dir.join(format!("{}.enc", name));
    let raw = fs::read_to_string(path).ok()?;
    let bytes = unprotect_secret(raw.trim()).ok()?;
    String::from_utf8(bytes).ok()
}

pub fn delete_secret_file(secrets_dir: &Path, name: &str) {
    let path = secrets_dir.join(format!("{}.enc", name));
    let _ = fs::remove_file(path);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_portable_config_dir() {
        let base = PathBuf::from("/portable/app");
        assert_eq!(parse_portable_config_dir("portable=true\n", &base), base.join("config"));
        assert_eq!(
            parse_portable_config_dir("portable=true\nconfig_dir=my_cfg\n", &base),
            base.join("my_cfg")
        );
        assert_eq!(
            parse_portable_config_dir("portable=true\nconfig_dir=/custom/dir\n", &base),
            PathBuf::from("/custom/dir")
        );
    }

    #[test]
    fn test_migrate_rejects_nested_target_dir() {
        let tmp = std::env::temp_dir().join(format!("md_cfg_test_{}", std::process::id()));
        let data_dir = tmp.join("config");
        let _ = fs::create_dir_all(&data_dir);
        let paths = AppPaths {
            is_portable: true,
            exe_dir: tmp.clone(),
            portable_flag_path: tmp.join("portable.flag"),
            db_path: data_dir.join("mediadownload.db"),
            tg_session_path: data_dir.join("secrets").join("tg.session"),
            runtime_cookie_path: data_dir.join("secrets").join("cookies.runtime.txt"),
            engines_dir: data_dir.join("engines"),
            cache_dir: data_dir.join("cache"),
            secrets_dir: data_dir.join("secrets"),
            logs_dir: data_dir.join("logs"),
            data_dir: data_dir.clone(),
        };
        let nested = data_dir.join("subdir");
        let res = migrate_portable_config_dir(&paths, &nested);
        assert!(res.is_err());
        let _ = fs::remove_dir_all(&tmp);
    }
}
