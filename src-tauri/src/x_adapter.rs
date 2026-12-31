use crate::config::AppSettings;
use crate::db::XMediaItem;
use crate::engines::resolve_engine_path;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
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
            "X API rate limit (HTTP 429) reached. MediaDownload recommends increasing request delay in Settings and retrying after a short cooldown."
                .to_string(),
        );
    }
    None
}

fn extract_user_profile_fields(obj: &Value) -> (Option<String>, Option<String>, Option<String>) {
    let name = obj
        .get("name")
        .or_else(|| obj.get("screen_name"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());
    let nick = obj
        .get("nick")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string());
    let avatar = obj
        .get("profile_image")
        .or_else(|| obj.get("profile_image_url_https"))
        .or_else(|| obj.get("profile_image_url"))
        .or_else(|| obj.get("avatar").and_then(|a| a.get("image_url")))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.replace("_normal.", "_400x400."));
    (name, nick, avatar)
}

fn to_small_x_image_thumb(media_url: &str) -> String {
    if media_url.contains("name=orig") {
        return media_url.replace("name=orig", "name=small");
    }
    if media_url.contains("name=large") {
        return media_url.replace("name=large", "name=small");
    }
    if media_url.contains(":orig") {
        return media_url.replace(":orig", ":small");
    }
    if media_url.contains("pbs.twimg.com/media/") && !media_url.contains("name=") {
        if media_url.contains('?') {
            return format!("{}&name=small", media_url);
        }
        return format!("{}?name=small", media_url);
    }
    media_url.to_string()
}

/// Parses `gallery-dl --dump-json` output (with `extractor.twitter.previews=true`) into
/// unified `XFetchResult`, binding video preview frames onto video/gif items and extracting avatars cleanly.
pub fn parse_gallery_dl_x_json(
    parsed_val: &Value,
    initial_handle: &str,
    date_start: Option<&str>,
    date_end: Option<&str>,
) -> (String, String, String, Vec<XMediaItem>) {
    let mut handle = initial_handle.to_string();
    let mut display_name = handle.clone();
    let mut avatar_url = String::new();
    let mut items: Vec<XMediaItem> = Vec::new();
    let mut video_previews_exact: HashMap<(String, i64), String> = HashMap::new(); // (tweet_id, num) -> preview URL
    let mut video_previews_any: HashMap<String, String> = HashMap::new(); // tweet_id -> fallback preview URL

    let Some(arr) = parsed_val.as_array() else {
        return (handle, display_name, avatar_url, items);
    };

    for entry in arr {
        let Some(tuple) = entry.as_array() else { continue };
        let kind = tuple.first().and_then(|v| v.as_i64()).unwrap_or(0);

        // Tuple [2, dir_meta]: directory-level metadata often holds target `user` profile info
        if kind == 2 && tuple.len() >= 2 {
            let meta = &tuple[1];
            if let Some(user_obj) = meta.get("user").or_else(|| meta.get("author")) {
                let (u_name, u_nick, u_av) = extract_user_profile_fields(user_obj);
                if (handle.is_empty() || handle == "unknown") && u_name.is_some() {
                    handle = u_name.unwrap();
                }
                if let Some(n) = u_nick {
                    display_name = n;
                }
                if let Some(av) = u_av {
                    avatar_url = av;
                }
            }
            continue;
        }

        // Tuple [3, media_url, file_meta]
        if kind != 3 || tuple.len() < 3 {
            continue;
        }
        let media_url = tuple[1].as_str().unwrap_or("").to_string();
        let meta = &tuple[2];

        // Prefer `user` (the timeline owner) over `author` (which may be a retweeted user)
        for key in ["user", "author"] {
            if let Some(obj) = meta.get(key) {
                let (u_name, u_nick, u_av) = extract_user_profile_fields(obj);
                if (handle.is_empty() || handle == "unknown") && u_name.is_some() {
                    handle = u_name.unwrap();
                }
                if (display_name.is_empty() || display_name == handle || display_name == "unknown") && u_nick.is_some() {
                    display_name = u_nick.unwrap();
                }
                if avatar_url.is_empty() && u_av.is_some() {
                    avatar_url = u_av.unwrap();
                }
            }
        }

        let tweet_id = meta
            .get("tweet_id")
            .and_then(|v| v.as_i64().map(|n| n.to_string()).or_else(|| v.as_str().map(|s| s.to_string())))
            .unwrap_or_default();
        let num = meta.get("num").and_then(|v| v.as_i64()).unwrap_or(1);

        let raw_type = meta.get("type").and_then(|v| v.as_str()).unwrap_or("");
        // Video preview poster emitted when `extractor.twitter.previews=true`: attach to matching (tweet_id, num)!
        if raw_type == "preview" {
            if !tweet_id.is_empty() && !media_url.is_empty() {
                let thumb = to_small_x_image_thumb(&media_url);
                video_previews_exact.entry((tweet_id.clone(), num)).or_insert_with(|| thumb.clone());
                video_previews_any.entry(tweet_id.clone()).or_insert_with(|| thumb.clone());
                let expected_id = format!("{}_{}", tweet_id, num);
                for existing in items.iter_mut().rev() {
                    if existing.id == expected_id && existing.thumb_url.is_empty() {
                        existing.thumb_url = thumb.clone();
                    }
                }
            }
            continue;
        }

        let ext = meta
            .get("extension")
            .and_then(|v| v.as_str())
            .unwrap_or("jpg")
            .to_lowercase();
        let date_raw = meta.get("date").and_then(|v| v.as_str()).unwrap_or("");
        let date = date_raw.chars().take(10).collect::<String>();

        if let Some(end) = date_end {
            if !end.is_empty() && !date.is_empty() && date.as_str() > end {
                continue;
            }
        }
        if let Some(start) = date_start {
            if !start.is_empty() && !date.is_empty() && date.as_str() < start {
                continue;
            }
        }

        let media_type = if raw_type == "animated_gif" {
            "gif"
        } else if raw_type == "video" || matches!(ext.as_str(), "mp4" | "webm" | "mov" | "m4v" | "m3u8") || media_url.contains(".m3u8") {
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
            to_small_x_image_thumb(&media_url)
        } else {
            video_previews_exact
                .get(&(tweet_id.clone(), num))
                .cloned()
                .or_else(|| {
                    meta.get("thumbnail")
                        .or_else(|| meta.get("preview"))
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                        .map(|s| s.to_string())
                })
                .unwrap_or_default()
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

    // Final pass: ensure any video/gif whose preview appeared later gets its exact (tweet_id, num) or tweet_id thumb_url
    for item in &mut items {
        if item.creator_handle == "unknown" && !handle.is_empty() && handle != "unknown" {
            item.creator_handle = handle.clone();
        }
        if item.thumb_url.is_empty() {
            let item_num = item
                .id
                .rsplit('_')
                .next()
                .and_then(|s| s.parse::<i64>().ok())
                .unwrap_or(1);
            if let Some(prev) = video_previews_exact
                .get(&(item.tweet_id.clone(), item_num))
                .or_else(|| video_previews_any.get(&item.tweet_id))
            {
                item.thumb_url = prev.clone();
            }
        }
    }

    (handle, display_name, avatar_url, items)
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
    let initial_handle = normalize_x_handle(&req.input);
    if initial_handle.is_empty() {
        return Err("Please enter a valid X username, profile URL, or tweet URL".to_string());
    }

    let gdl = resolve_engine_path("gallery-dl", &settings.custom_gallerydl_path, engines_dir)
        .ok_or_else(|| "gallery-dl is not installed yet. Open Settings -> Engine Manager to install it with one click.".to_string())?;

    // Build target URL: single tweet if `/status/`, SearchTimeline for deep ranges, or profile `/media`
    let target_url = if let Some(ref tweet_url) = single_tweet_url {
        tweet_url.clone()
    } else if req.deep_search_mode {
        let mut q = format!("from:{} filter:media", initial_handle);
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
        format!("https://x.com/{}/media", initial_handle)
    };

    let mut cmd = Command::new(&gdl);
    cmd.arg("--dump-json");
    if !settings.proxy_url.trim().is_empty() {
        cmd.arg("--proxy").arg(settings.proxy_url.trim());
    }
    apply_cookie_args(&mut cmd, settings, runtime_cookie_path);

    // CRITICAL: Enable video/GIF poster previews so video thumbnails are always emitted!
    cmd.arg("-o").arg("extractor.twitter.previews=true");

    // Rate-limit polite delay
    let sleep_sec = (settings.x_request_delay_ms as f64 / 1000.0).max(0.3);
    cmd.arg("-o").arg(format!("extractor.twitter.sleep-request={:.2}", sleep_sec));

    if single_tweet_url.is_none() {
        if req.include_retweets {
            cmd.arg("-o").arg("extractor.twitter.retweets=true");
        }
        // Account for extra preview entries when previews=true by scaling --range safely
        let limit = if req.max_items == 0 { 160 } else { req.max_items.min(1500) };
        cmd.arg("--range").arg(format!("1-{}", (limit * 2).min(2400)));
        // Note: Do NOT pass `--filter "date >= ... or abort()"` here because old pinned tweets
        // appear first in X timelines and trigger premature abort()! Date filtering is applied safely below.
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

    let (handle, display_name, avatar_url, mut items) = parse_gallery_dl_x_json(
        &parsed_val,
        &initial_handle,
        req.date_start.as_deref(),
        req.date_end.as_deref(),
    );

    if req.max_items > 0 && items.len() > req.max_items {
        items.truncate(req.max_items);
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

/// Probes whether `gallery-dl --cookies-from-browser <browser>` can read cookies without DPAPI/ABE errors.
pub async fn probe_browser_cookies(
    browser: &str,
    settings: &AppSettings,
    engines_dir: &Path,
) -> Result<String, String> {
    let gdl = resolve_engine_path("gallery-dl", &settings.custom_gallerydl_path, engines_dir)
        .ok_or_else(|| "gallery-dl is not installed yet. Please install it in Engine Manager first.".to_string())?;

    let mut cmd = Command::new(&gdl);
    cmd.arg("--dump-json")
        .arg("--range")
        .arg("1-1")
        .arg("--cookies-from-browser")
        .arg(browser);
    if !settings.proxy_url.trim().is_empty() {
        cmd.arg("--proxy").arg(settings.proxy_url.trim());
    }
    cmd.arg("https://x.com/X/media");
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);

    let out = cmd
        .output()
        .await
        .map_err(|e| format!("Failed to test browser cookies: {}", e))?;
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    if let Some(diag) = diagnose_cookie_stderr(&stderr) {
        return Err(diag);
    }
    if out.status.success() {
        Ok(format!("Successfully read cookies from {}", browser))
    } else if stderr.to_lowercase().contains("login") || stderr.to_lowercase().contains("401") || stderr.to_lowercase().contains("auth") {
        Err(format!(
            "Read {} cookie store, but no active X login session was found. Please click 'Open Browser to Sign In' and sign into x.com first.",
            browser
        ))
    } else {
        Err(format!(
            "Browser cookie check failed ({}): {}",
            browser,
            stderr.lines().take(3).collect::<Vec<_>>().join(" | ")
        ))
    }
}

fn urlencoding_simple(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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

    #[test]
    fn test_gallery_dl_video_preview_and_avatar_extraction() {
        let sample = json!([
            [2, {
                "user": {
                    "name": "NASA",
                    "nick": "NASA Official",
                    "profile_image": "https://pbs.twimg.com/profile_images/123/abc_normal.jpg"
                }
            }],
            [3, "https://video.twimg.com/ext_tw_video/999/pu/vid/1280x720/clip.mp4", {
                "tweet_id": 1991021,
                "num": 1,
                "type": "video",
                "extension": "mp4",
                "date": "2026-12-20 12:00:00",
                "width": 1280,
                "height": 720,
                "duration": 14.2,
                "content": "Artemis launch"
            }],
            [3, "https://pbs.twimg.com/ext_tw_video_thumb/999/pu/img/poster.jpg?name=orig", {
                "tweet_id": 1991021,
                "num": 2,
                "type": "preview",
                "extension": "jpg",
                "date": "2026-12-20 12:00:00"
            }]
        ]);

        let (handle, display_name, avatar, items) = parse_gallery_dl_x_json(&sample, "unknown", None, None);
        assert_eq!(handle, "NASA");
        assert_eq!(display_name, "NASA Official");
        assert_eq!(avatar, "https://pbs.twimg.com/profile_images/123/abc_400x400.jpg");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].media_type, "video");
        assert_eq!(
            items[0].thumb_url,
            "https://pbs.twimg.com/ext_tw_video_thumb/999/pu/img/poster.jpg?name=small"
        );
    }

    #[test]
    fn test_multi_video_tweet_distinct_previews() {
        let sample = json!([
            [3, "https://video.twimg.com/v1.mp4", {
                "tweet_id": 2001, "num": 1, "type": "video", "extension": "mp4", "date": "2026-12-25"
            }],
            [3, "https://pbs.twimg.com/thumb1.jpg?name=orig", {
                "tweet_id": 2001, "num": 1, "type": "preview", "extension": "jpg", "date": "2026-12-25"
            }],
            [3, "https://video.twimg.com/v2.mp4", {
                "tweet_id": 2001, "num": 2, "type": "video", "extension": "mp4", "date": "2026-12-25"
            }],
            [3, "https://pbs.twimg.com/thumb2.jpg?name=orig", {
                "tweet_id": 2001, "num": 2, "type": "preview", "extension": "jpg", "date": "2026-12-25"
            }]
        ]);
        let (_, _, _, items) = parse_gallery_dl_x_json(&sample, "userA", None, None);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].thumb_url, "https://pbs.twimg.com/thumb1.jpg?name=small");
        assert_eq!(items[1].thumb_url, "https://pbs.twimg.com/thumb2.jpg?name=small");
    }
}
