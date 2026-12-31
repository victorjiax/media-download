use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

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
    pub fn default_for_dir(data_dir: &Path) -> Self {
        let default_dl = dirs::download_dir()
            .unwrap_or_else(|| data_dir.to_path_buf())
            .join("MediaVault");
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
            custom_ytdlp_path: String::new(),
            custom_gallerydl_path: String::new(),
            custom_ffmpeg_path: String::new(),
        }
    }
}

/// Resolves application data directory.
/// If `portable.flag` exists next to the executable (Portable Zip release), all data,
/// SQLite DB, encrypted secrets, logs, and engines stay inside `./data/`.
pub struct AppPaths {
    pub is_portable: bool,
    pub data_dir: PathBuf,
    pub db_path: PathBuf,
    pub engines_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub secrets_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub tg_session_path: PathBuf,
    pub runtime_cookie_path: PathBuf,
}

impl AppPaths {
    pub fn resolve() -> Result<Self, String> {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));

        let is_portable = exe_dir.join("portable.flag").exists();
        let data_dir = if is_portable {
            exe_dir.join("data")
        } else {
            dirs::data_dir()
                .unwrap_or_else(|| exe_dir.clone())
                .join("MediaVault")
        };

        let engines_dir = data_dir.join("engines");
        let cache_dir = data_dir.join("cache").join("thumbs");
        let secrets_dir = data_dir.join("secrets");
        let logs_dir = data_dir.join("logs");

        for dir in [&data_dir, &engines_dir, &cache_dir, &secrets_dir, &logs_dir] {
            fs::create_dir_all(dir).map_err(|e| format!("Failed to create dir {:?}: {}", dir, e))?;
        }

        Ok(Self {
            is_portable,
            db_path: data_dir.join("mediavault.db"),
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
