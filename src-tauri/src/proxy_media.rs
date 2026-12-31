use reqwest::{Client, Proxy};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;
use std::time::Duration;

/// Builds a reqwest Client honoring the user's configured HTTP/SOCKS5 proxy.
pub fn build_http_client(proxy_url: &str) -> Result<Client, String> {
    let mut builder = Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36");

    let trimmed = proxy_url.trim();
    if !trimmed.is_empty() {
        let proxy = Proxy::all(trimmed).map_err(|e| format!("Invalid proxy URL: {}", e))?;
        builder = builder.proxy(proxy);
    }

    builder.build().map_err(|e| format!("Build HTTP client failed: {}", e))
}

/// Fetches a remote thumbnail image through the configured proxy with local disk caching.
/// Prevents broken thumbnails in WebView2 when the user configures an in-app proxy without a system-wide proxy.
pub async fn fetch_thumbnail_cached(
    url: &str,
    proxy_url: &str,
    cache_dir: &Path,
) -> Result<(Vec<u8>, String), String> {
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

    let client = build_http_client(proxy_url)?;
    let resp = client
        .get(url)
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

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("thumbnail read failed: {}", e))?
        .to_vec();

    // Persist to disk cache asynchronously-safe
    let _ = fs::write(&bin_path, &bytes);
    let _ = fs::write(&ct_path, &content_type);
    prune_cache_if_needed(cache_dir, 400);

    Ok((bytes, content_type))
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
