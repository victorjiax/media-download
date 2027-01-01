use reqwest::{Client, Proxy};
use sha2::{Digest, Sha256};
use std::fs;
use std::net::IpAddr;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;
use tokio::sync::Semaphore;

const MAX_THUMBNAIL_BYTES: usize = 10 * 1024 * 1024; // 10 MiB safety cap

static THUMB_SEMAPHORE: OnceLock<Semaphore> = OnceLock::new();

fn thumb_semaphore() -> &'static Semaphore {
    THUMB_SEMAPHORE.get_or_init(|| Semaphore::new(8))
}

/// Builds a reqwest Client for short metadata/API/thumbnail requests (30s total timeout),
/// honoring explicit proxy_url or Windows/OS system proxy automatically.
pub fn build_http_client(proxy_url: &str) -> Result<Client, String> {
    let mut builder = Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(30))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36");

    let trimmed = proxy_url.trim();
    if !trimmed.is_empty() {
        let normalized = parse_windows_proxy_server(trimmed).unwrap_or_else(|| trimmed.to_string());
        let proxy = Proxy::all(&normalized).map_err(|e| format!("Invalid proxy URL: {}", e))?;
        builder = builder.proxy(proxy);
    }

    builder.build().map_err(|e| format!("Build HTTP client failed: {}", e))
}

/// Builds a streaming HTTP client for large downloads (videos, engine binaries, app updates).
/// Uses connect + per-read idle timeouts with NO total response-body timeout so large files never abort at 30s.
pub fn build_streaming_http_client(proxy_url: &str) -> Result<Client, String> {
    let mut builder = Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(45))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36");

    let trimmed = proxy_url.trim();
    if !trimmed.is_empty() {
        let normalized = parse_windows_proxy_server(trimmed).unwrap_or_else(|| trimmed.to_string());
        let proxy = Proxy::all(&normalized).map_err(|e| format!("Invalid proxy URL: {}", e))?;
        builder = builder.proxy(proxy);
    }

    builder.build().map_err(|e| format!("Build streaming HTTP client failed: {}", e))
}

/// Normalizes a Windows Internet Settings `ProxyServer` string (e.g. `127.0.0.1:7890`,
/// `http=127.0.0.1:7890;https=127.0.0.1:7890`, or `socks=127.0.0.1:10808`) into a URL.
pub fn parse_windows_proxy_server(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.contains("://") {
        return Some(trimmed.to_string());
    }
    if trimmed.contains('=') {
        let mut https_val = None;
        let mut http_val = None;
        let mut socks_val = None;
        for part in trimmed.split(';') {
            if let Some((k, v)) = part.split_once('=') {
                let key = k.trim().to_ascii_lowercase();
                let val = v.trim();
                if val.is_empty() {
                    continue;
                }
                match key.as_str() {
                    "https" => https_val = Some(val.to_string()),
                    "http" => http_val = Some(val.to_string()),
                    "socks" => socks_val = Some(val.to_string()),
                    _ => {}
                }
            }
        }
        if let Some(v) = https_val.or(http_val) {
            return Some(if v.contains("://") { v } else { format!("http://{}", v) });
        }
        if let Some(v) = socks_val {
            return Some(if v.contains("://") { v } else { format!("socks5://{}", v) });
        }
        return None;
    }
    Some(format!("http://{}", trimmed))
}

/// Resolves the effective proxy URL for child tools (`gallery-dl`, `yt-dlp`, `tg-engine`).
/// Uses explicit `settings.proxy_url` first, then standard env vars, then Windows system proxy settings.
pub fn resolve_effective_proxy(explicit_proxy: &str) -> String {
    let trimmed = explicit_proxy.trim();
    if !trimmed.is_empty() {
        return parse_windows_proxy_server(trimmed).unwrap_or_else(|| trimmed.to_string());
    }
    for var in ["HTTPS_PROXY", "https_proxy", "HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"] {
        if let Ok(val) = std::env::var(var) {
            let v = val.trim();
            if !v.is_empty() {
                return v.to_string();
            }
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings";
        let enable_out = std::process::Command::new("reg")
            .args(["query", key, "/v", "ProxyEnable"])
            .creation_flags(0x08000000)
            .output()
            .ok();
        let enabled = enable_out
            .filter(|o| o.status.success())
            .map(|o| {
                let s = String::from_utf8_lossy(&o.stdout).to_lowercase();
                s.contains("0x1")
            })
            .unwrap_or(false);
        if enabled {
            if let Ok(out) = std::process::Command::new("reg")
                .args(["query", key, "/v", "ProxyServer"])
                .creation_flags(0x08000000)
                .output()
            {
                if out.status.success() {
                    let stdout = String::from_utf8_lossy(&out.stdout);
                    for line in stdout.lines() {
                        if line.to_lowercase().contains("proxyserver") {
                            if let Some(raw_val) = line.split("REG_SZ").nth(1) {
                                if let Some(url) = parse_windows_proxy_server(raw_val) {
                                    return url;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    String::new()
}

/// Attaches platform-appropriate Referer headers for X/Twitter and Telegram CDNs to avoid HTTP 403.
pub fn apply_media_referer(req: reqwest::RequestBuilder, url: &str) -> reqwest::RequestBuilder {
    if url.contains("twimg.com") {
        req.header("Referer", "https://x.com/")
    } else if url.contains("telesco.pe") || url.contains("cdn-telegram.org") {
        req.header("Referer", "https://t.me/")
    } else {
        req
    }
}

/// Blocks loopback, link-local, and RFC1918/ULA private network hosts to prevent SSRF via `mvproxy`.
pub fn validate_public_http_url(raw_url: &str) -> Result<url::Url, String> {
    let parsed = url::Url::parse(raw_url).map_err(|_| "Invalid URL".to_string())?;
    match parsed.scheme() {
        "http" | "https" => {}
        _ => return Err("Only http/https URLs are allowed".to_string()),
    }
    let host = parsed.host_str().ok_or_else(|| "Missing host".to_string())?.to_lowercase();
    if host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal")
    {
        return Err("Local network hosts are blocked".to_string());
    }
    let ip_candidate = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = ip_candidate.parse::<IpAddr>() {
        let blocked = match ip {
            IpAddr::V4(v4) => {
                v4.is_loopback()
                    || v4.is_private()
                    || v4.is_link_local()
                    || v4.is_broadcast()
                    || v4.is_unspecified()
                    || (v4.octets()[0] == 100 && (v4.octets()[1] & 0b1100_0000) == 64) // CGNAT 100.64.0.0/10
            }
            IpAddr::V6(v6) => {
                v6.is_loopback()
                    || v6.is_unspecified()
                    || ((v6.segments()[0] & 0xfe00) == 0xfc00) // ULA fc00::/7
                    || ((v6.segments()[0] & 0xffc0) == 0xfe80) // link-local fe80::/10
            }
        };
        if blocked {
            return Err("Private or loopback IP hosts are blocked".to_string());
        }
    }
    Ok(parsed)
}

/// Fetches a remote thumbnail image through the configured proxy with concurrency throttling,
/// SSRF validation, MIME checks, and local disk caching.
pub async fn fetch_thumbnail_cached(
    url: &str,
    proxy_url: &str,
    cache_dir: &Path,
) -> Result<(Vec<u8>, String), String> {
    validate_public_http_url(url)?;

    let mut hasher = Sha256::new();
    hasher.update(url.as_bytes());
    let key = hex::encode(hasher.finalize());
    let bin_path = cache_dir.join(format!("{}.img", key));
    let ct_path = cache_dir.join(format!("{}.ct", key));

    if bin_path.exists() {
        if let Ok(bytes) = fs::read(&bin_path) {
            let ct = fs::read_to_string(&ct_path).unwrap_or_else(|_| "image/jpeg".to_string());
            return Ok((bytes, ct));
        }
    }

    let _permit = thumb_semaphore()
        .acquire()
        .await
        .map_err(|_| "thumbnail semaphore closed".to_string())?;

    let client = build_http_client(proxy_url)?;
    let req = apply_media_referer(client.get(url), url);
    let resp = req
        .send()
        .await
        .map_err(|e| format!("thumbnail request failed: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("thumbnail HTTP {}", resp.status()));
    }

    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("image/jpeg")
        .to_string();

    let ct_lower = content_type.to_lowercase();
    if !(ct_lower.starts_with("image/") || ct_lower.starts_with("application/octet-stream")) {
        return Err(format!("blocked non-image thumbnail content-type: {}", content_type));
    }

    if let Some(len) = resp.content_length() {
        if len as usize > MAX_THUMBNAIL_BYTES {
            return Err("thumbnail exceeds 10MB safety limit".to_string());
        }
    }

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("thumbnail read failed: {}", e))?
        .to_vec();

    if bytes.len() > MAX_THUMBNAIL_BYTES {
        return Err("thumbnail exceeds 10MB safety limit".to_string());
    }

    // Persist to disk cache asynchronously-safe
    let _ = fs::write(&bin_path, &bytes);
    let _ = fs::write(&ct_path, &content_type);
    prune_cache_if_needed(cache_dir, 400);

    Ok((bytes, content_type))
}

const MAX_REMOTE_VIDEO_CHUNK_BYTES: usize = 12 * 1024 * 1024; // 12 MiB per range response

pub struct RemoteMediaSlice {
    pub status: u16,
    pub bytes: Vec<u8>,
    pub content_type: String,
    pub content_range: Option<String>,
    pub accept_ranges: Option<String>,
}

/// Proxies a remote video/GIF URL (e.g. `video.twimg.com`) with HTTP Range forwarding and SSRF protection
/// so X Lightbox can play videos smoothly through the configured proxy.
pub async fn fetch_remote_media_range(
    url: &str,
    proxy_url: &str,
    range_header: Option<&str>,
) -> Result<RemoteMediaSlice, String> {
    validate_public_http_url(url)?;
    let client = build_streaming_http_client(proxy_url)?;
    let mut req = apply_media_referer(client.get(url), url);
    if let Some(r) = range_header {
        req = req.header(reqwest::header::RANGE, r);
    } else {
        // Request bounded initial slice so WebView2 gets headers + first chunk quickly
        req = req.header(reqwest::header::RANGE, "bytes=0-4194303");
    }

    let resp = req
        .send()
        .await
        .map_err(|e| format!("remote media request failed: {}", e))?;

    let status = resp.status().as_u16();
    if status != 200 && status != 206 {
        return Err(format!("remote media HTTP {}", status));
    }

    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("video/mp4")
        .to_string();
    let ct_lower = content_type.to_lowercase();
    if !(ct_lower.starts_with("video/")
        || ct_lower.starts_with("audio/")
        || ct_lower.starts_with("image/")
        || ct_lower.starts_with("application/octet-stream"))
    {
        return Err(format!("blocked non-media content-type: {}", content_type));
    }

    let content_range = resp
        .headers()
        .get(reqwest::header::CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let accept_ranges = resp
        .headers()
        .get(reqwest::header::ACCEPT_RANGES)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());

    if let Some(len) = resp.content_length() {
        if len as usize > MAX_REMOTE_VIDEO_CHUNK_BYTES {
            return Err("remote media slice exceeds chunk limit".to_string());
        }
    }

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("remote media read failed: {}", e))?
        .to_vec();
    if bytes.len() > MAX_REMOTE_VIDEO_CHUNK_BYTES {
        return Err("remote media slice exceeds chunk limit".to_string());
    }

    Ok(RemoteMediaSlice {
        status,
        bytes,
        content_type,
        content_range,
        accept_ranges,
    })
}

/// Infers MIME type for an archived local Vault media file.
pub fn guess_local_media_mime(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_lowercase())
        .as_deref()
    {
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        Some("mp4") | Some("m4v") => "video/mp4",
        Some("webm") => "video/webm",
        Some("mov") => "video/quicktime",
        Some("ts") => "video/mp2t",
        Some("mp3") => "audio/mpeg",
        Some("m4a") => "audio/mp4",
        Some("flac") => "audio/flac",
        Some("wav") => "audio/wav",
        _ => "application/octet-stream",
    }
}

/// Simple disk cache pruning keeping at most `max_entries` cached thumbnails.
fn prune_cache_if_needed(cache_dir: &Path, max_entries: usize) {
    let Ok(read_dir) = fs::read_dir(cache_dir) else {
        return;
    };
    let mut files: Vec<_> = read_dir
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("img"))
        .filter_map(|e| {
            let mtime = e.metadata().ok()?.modified().ok()?;
            Some((e.path(), mtime))
        })
        .collect();

    if files.len() <= max_entries {
        return;
    }
    files.sort_by_key(|(_, m)| *m);
    let remove_count = files.len() - max_entries;
    for (p, _) in files.into_iter().take(remove_count) {
        let _ = fs::remove_file(&p);
        let _ = fs::remove_file(p.with_extension("ct"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ssrf_guard() {
        assert!(validate_public_http_url("https://pbs.twimg.com/media/abc.jpg").is_ok());
        assert!(validate_public_http_url("http://127.0.0.1:8080/secret").is_err());
        assert!(validate_public_http_url("http://localhost/admin").is_err());
        assert!(validate_public_http_url("http://169.254.169.254/latest/meta-data").is_err());
        assert!(validate_public_http_url("http://192.168.1.1/").is_err());
        assert!(validate_public_http_url("http://[::1]:9000/").is_err());
        assert!(validate_public_http_url("file:///etc/passwd").is_err());
    }

    #[test]
    fn test_parse_windows_proxy_server() {
        assert_eq!(
            parse_windows_proxy_server("127.0.0.1:7890").as_deref(),
            Some("http://127.0.0.1:7890")
        );
        assert_eq!(
            parse_windows_proxy_server("http=127.0.0.1:7890;https=127.0.0.1:7891").as_deref(),
            Some("http://127.0.0.1:7891")
        );
        assert_eq!(
            parse_windows_proxy_server("socks=127.0.0.1:10808").as_deref(),
            Some("socks5://127.0.0.1:10808")
        );
        assert_eq!(
            parse_windows_proxy_server("socks5://127.0.0.1:7890").as_deref(),
            Some("socks5://127.0.0.1:7890")
        );
        assert_eq!(parse_windows_proxy_server("   "), None);
    }
}
