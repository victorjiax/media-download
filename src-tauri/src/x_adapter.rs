use crate::config::AppSettings;
use crate::db::XMediaItem;
use crate::engines::resolve_engine_path;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use tokio::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct XFetchRequest {
    pub input: String, // "@NASA", "NASA", or "https://x.com/NASA"
    pub date_start: Option<String>, // YYYY-MM-DD
    pub date_end: Option<String>,   // YYYY-MM-DD
    pub include_retweets: bool,
    pub deep_search_mode: bool, // Uses SearchTimeline (from:user since:.. until:..) to bypass old timeline cursor cap
    pub max_items: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct XFetchResult {
    pub handle: String,
    pub display_name: String,
    pub avatar_url: String,
    pub items: Vec<XMediaItem>,
    pub warning: Option<String>,
}

/// Extracts clean creator handle from `@user`, `user`, or `https://x.com/user/...`
pub fn normalize_x_handle(raw: &str) -> String {
    let s = raw.trim();
    let stripped = s
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_start_matches("www.")
        .trim_start_matches("mobile.")
        .trim_start_matches("x.com/")
        .trim_start_matches("twitter.com/")
        .trim_start_matches('@');
    let first = stripped.split(['/', '?', '#']).next().unwrap_or("").trim();
    if first.eq_ignore_ascii_case("i") || first.eq_ignore_ascii_case("intent") {
        return "unknown".to_string();
    }
    first.to_string()
}

/// Detects whether input is a direct single-tweet URL (`https://x.com/<user>/status/<id>`).
pub fn extract_single_tweet_url(raw: &str) -> Option<String> {
    let s = raw.trim();
    let lower = s.to_lowercase();
    if (lower.contains("x.com/") || lower.contains("twitter.com/")) && lower.contains("/status/") {
        let clean = s.split(['?', '#']).next().unwrap_or(s);
        if clean.starts_with("http://") || clean.starts_with("https://") {
            return Some(clean.to_string());
        }
        return Some(format!("https://{}", clean));
    }
    None
}

/// Applies cookie arguments to `gallery-dl` or `yt-dlp`.
/// Handles Windows Chrome/Edge App-Bound Encryption (v20) errors with clear guidance.
pub fn apply_cookie_args(cmd: &mut Command, settings: &AppSettings, runtime_cookie_path: &Path) {
    if settings.cookie_mode == "browser" && !settings.cookie_browser.is_empty() {
        cmd.arg("--cookies-from-browser").arg(&settings.cookie_browser);
    } else if runtime_cookie_path.exists() {
        cmd.arg("--cookies").arg(runtime_cookie_path);
    }
}

/// Inspects stderr for Chrome/Edge v20 App-Bound Encryption or DB lock failures on Windows.
pub fn diagnose_cookie_stderr(stderr: &str) -> Option<String> {
    let lower = stderr.to_lowercase();
    if lower.contains("failed to decrypt with dpapi") || lower.contains("app-bound") || lower.contains("v20") {
        return Some(
            "Windows Chrome/Edge 127+ enabled App-Bound Encryption (v20). Please import cookies.txt (exported via Get cookies.txt LOCALLY) or paste auth_token & ct0 in Settings, or switch browser to Firefox."
                .to_string(),
        );
    }
    if lower.contains("could not copy") && lower.contains("cookie") {
        return Some(
            "Browser cookie database is locked while Chrome/Edge is running. Please import cookies.txt or close all browser background processes."
                .to_string(),
        );
    }
    if lower.contains("429") || lower.contains("rate limit") {
        return Some(
            "X API rate limit (HTTP 429) reached. MediaVault recommends increasing request delay in Settings and retrying after a short cooldown."
                .to_string(),
        );
    }
    None
}

/// Fetches a creator's media metadata index (or a single tweet if a `/status/` URL is provided)
/// via `gallery-dl --dump-json` for preview & selective download. Supports mid-flight cancellation.
pub async fn fetch_x_creator_media(
    req: &XFetchRequest,
    settings: &AppSettings,
    engines_dir: &Path,
    runtime_cookie_path: &Path,
    cancel_rx: Option<tokio::sync::oneshot::Receiver<()>>,
) -> Result<XFetchResult, String> {
    let single_tweet_url = extract_single_tweet_url(&req.input);
    let handle = normalize_x_handle(&req.input);
    if handle.is_empty() {
        return Err("Please enter a valid X username, profile URL, or tweet URL".to_string());
    }

    let gdl = resolve_engine_path("gallery-dl", &settings.custom_gallerydl_path, engines_dir)
        .ok_or_else(|| "gallery-dl is not installed yet. Open Settings -> Engine Manager to install it with one click.".to_string())?;

    // Build target URL: single tweet if `/status/`, SearchTimeline for deep ranges, or profile `/media`
    let target_url = if let Some(ref tweet_url) = single_tweet_url {
        tweet_url.clone()
    } else if req.deep_search_mode {
        let mut q = format!("from:{} filter:media", handle);
        if let Some(s) = &req.date_start {
            if !s.is_empty() {
                q.push_str(&format!(" since:{}", s));
            }
        }
        if let Some(e) = &req.date_end {
            if !e.is_empty() {
                q.push_str(&format!(" until:{}", e));
            }
        }
        format!("https://x.com/search?q={}&f=live", urlencoding_simple(&q))
    } else {
        format!("https://x.com/{}/media", handle)
    };

    let mut cmd = Command::new(&gdl);
    cmd.arg("--dump-json");
    if !settings.proxy_url.trim().is_empty() {
        cmd.arg("--proxy").arg(settings.proxy_url.trim());
    }
    apply_cookie_args(&mut cmd, settings, runtime_cookie_path);

    // Rate-limit polite delay
    let sleep_sec = (settings.x_request_delay_ms as f64 / 1000.0).max(0.3);
    cmd.arg("-o").arg(format!("extractor.twitter.sleep-request={:.2}", sleep_sec));

    if single_tweet_url.is_none() {
        if req.include_retweets {
            cmd.arg("-o").arg("extractor.twitter.retweets=true");
        }
        let limit = if req.max_items == 0 { 120 } else { req.max_items.min(1500) };
        cmd.arg("--range").arg(format!("1-{}", limit));

        if !req.deep_search_mode {
            if let Some(start) = &req.date_start {
                if let Some((y, m, d)) = parse_ymd(start) {
                    cmd.arg("--filter")
                        .arg(format!("date >= datetime({}, {}, {}) or abort()", y, m, d));
                }
            }
        }
    }

    cmd.arg(&target_url)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to launch gallery-dl: {}", e))?;

    let mut stdout_pipe = child.stdout.take().ok_or("gallery-dl stdout missing")?;
    let mut stderr_pipe = child.stderr.take().ok_or("gallery-dl stderr missing")?;

    let stdout_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        let _ = tokio::io::AsyncReadExt::read_to_end(&mut stdout_pipe, &mut buf).await;
        buf
    });
    let stderr_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        let _ = tokio::io::AsyncReadExt::read_to_end(&mut stderr_pipe, &mut buf).await;
        buf
    });

    if let Some(rx) = cancel_rx {
        tokio::select! {
            _ = rx => {
                let _ = child.kill().await;
                stdout_task.abort();
                stderr_task.abort();
                return Err("Fetch canceled by user".to_string());
            }
            res = child.wait() => {
                res.map_err(|e| format!("gallery-dl process failed: {}", e))?;
            }
        }
    } else {
        child
            .wait()
            .await
            .map_err(|e| format!("gallery-dl process failed: {}", e))?;
    }

    let stdout_bytes = stdout_task.await.unwrap_or_default();
    let stderr_bytes = stderr_task.await.unwrap_or_default();
    let stderr = String::from_utf8_lossy(&stderr_bytes).to_string();
    if let Some(diag) = diagnose_cookie_stderr(&stderr) {
        return Err(diag);
    }

    let stdout = String::from_utf8_lossy(&stdout_bytes);
    let parsed_val: Value = serde_json::from_str(&stdout).map_err(|_| {
        if !stderr.trim().is_empty() {
            format!("gallery-dl error: {}", stderr.lines().take(4).collect::<Vec<_>>().join(" | "))
        } else {
            "No media returned. Ensure valid X cookies are configured in Settings.".to_string()
        }
    })?;

    let mut display_name = handle.clone();
    let mut avatar_url = String::new();
    let mut items = Vec::new();

    if let Some(arr) = parsed_val.as_array() {
        for entry in arr {
            // gallery-dl --dump-json emits tuples: [2, dir_meta] or [3, media_url, file_meta]
            let Some(tuple) = entry.as_array() else { continue };
            if tuple.len() < 3 || tuple[0].as_i64() != Some(3) {
                continue;
            }
            let media_url = tuple[1].as_str().unwrap_or("").to_string();
            let meta = &tuple[2];

            if let Some(author) = meta.get("author") {
                if let Some(n) = author.get("nick").and_then(|v| v.as_str()) {
                    if !n.is_empty() {
                        display_name = n.to_string();
                    }
                }
                if let Some(av) = author.get("profile_image").and_then(|v| v.as_str()) {
                    avatar_url = av.to_string();
                }
            }

            let tweet_id = meta
                .get("tweet_id")
                .and_then(|v| v.as_i64().map(|n| n.to_string()).or_else(|| v.as_str().map(|s| s.to_string())))
                .unwrap_or_default();
            let num = meta.get("num").and_then(|v| v.as_i64()).unwrap_or(1);
            let ext = meta.get("extension").and_then(|v| v.as_str()).unwrap_or("jpg").to_lowercase();
            let date_raw = meta.get("date").and_then(|v| v.as_str()).unwrap_or("");
            let date = date_raw.chars().take(10).collect::<String>();

            // Apply end date filter client-side
            if let Some(end) = &req.date_end {
                if !end.is_empty() && !date.is_empty() && date.as_str() > end.as_str() {
                    continue;
                }
            }
            if let Some(start) = &req.date_start {
                if !start.is_empty() && !date.is_empty() && date.as_str() < start.as_str() {
                    continue;
                }
            }

            let media_type = if meta.get("type").and_then(|v| v.as_str()) == Some("animated_gif") {
                "gif"
            } else if matches!(ext.as_str(), "mp4" | "webm" | "mov" | "m4v") {
                "video"
            } else {
                "image"
            };

            let width = meta.get("width").and_then(|v| v.as_i64()).unwrap_or(0);
            let height = meta.get("height").and_then(|v| v.as_i64()).unwrap_or(0);
            let resolution = if width > 0 && height > 0 {
                format!("{}×{}", width, height)
            } else {
                String::new()
            };
            let duration_sec = meta
                .get("duration")
                .and_then(|v| v.as_f64())
                .map(|f| f.round() as i64)
                .unwrap_or(0);
            let title = meta
                .get("content")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .lines()
                .next()
                .unwrap_or("")
                .to_string();

            let thumb_url = if media_type == "image" {
                media_url.replace("name=orig", "name=small")
            } else {
                meta.get("thumbnail")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string()
            };

            items.push(XMediaItem {
                id: format!("{}_{}", tweet_id, num),
                creator_handle: handle.clone(),
                tweet_id,
                media_type: media_type.to_string(),
                date,
                title,
                thumb_url,
                media_url,
                resolution,
                duration_sec,
                size_bytes: 0,
                archived: false,
                metadata_json: meta.to_string(),
            });
        }
    }

    let warning = if items.is_empty() && !stderr.trim().is_empty() {
        Some(stderr.lines().take(3).collect::<Vec<_>>().join(" "))
    } else {
        None
    };

    Ok(XFetchResult {
        handle,
        display_name,
        avatar_url,
        items,
        warning,
    })
}

fn parse_ymd(date_str: &str) -> Option<(u32, u32, u32)> {
    let parts: Vec<&str> = date_str.trim().split('-').collect();
    if parts.len() != 3 {
        return None;
    }
    Some((
        parts[0].parse().ok()?,
        parts[1].parse().ok()?,
        parts[2].parse().ok()?,
    ))
}

fn urlencoding_simple(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_single_tweet_vs_profile_detection() {
        assert_eq!(
            extract_single_tweet_url("https://x.com/NASA/status/1991021?s=20").as_deref(),
            Some("https://x.com/NASA/status/1991021")
        );
        assert!(extract_single_tweet_url("https://x.com/NASA").is_none());
        assert!(extract_single_tweet_url("@NASA").is_none());
        assert_eq!(normalize_x_handle("https://x.com/NASA/status/1991021?s=20"), "NASA");
        assert_eq!(normalize_x_handle("@SpaceX"), "SpaceX");
    }
}

