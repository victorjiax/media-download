use crate::config::AppSettings;
use crate::db::XMediaItem;
use crate::engines::resolve_engine_path;
use crate::proxy_media::resolve_effective_proxy;
use crate::utils::{inspect_netscape_cookies, normalize_netscape_cookies, XCookieSummary};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use tokio::process::Command;
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct XFetchRequest {
    pub input: String, // "@NASA", "NASA", or "https://x.com/NASA"
    pub date_start: Option<String>, // YYYY-MM-DD
    pub date_end: Option<String>,   // YYYY-MM-DD
    pub include_retweets: bool,
    #[serde(default)]
    pub include_quotes: bool, // Include media from quoted tweets (Quote Tweets)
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
        .trim_start_matches("fxtwitter.com/")
        .trim_start_matches("vxtwitter.com/")
        .trim_start_matches("fixupx.com/")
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
    if (lower.contains("x.com/")
        || lower.contains("twitter.com/")
        || lower.contains("fxtwitter.com/")
        || lower.contains("vxtwitter.com/")
        || lower.contains("fixupx.com/"))
        && lower.contains("/status/")
    {
        let clean = s.split(['?', '#']).next().unwrap_or(s);
        let normalized = clean
            .replace("fxtwitter.com/", "x.com/")
            .replace("vxtwitter.com/", "x.com/")
            .replace("fixupx.com/", "x.com/");
        if normalized.starts_with("http://") || normalized.starts_with("https://") {
            return Some(normalized);
        }
        return Some(format!("https://{}", normalized));
    }
    None
}

/// Applies cookie arguments to `gallery-dl` or `yt-dlp`.
/// Always prefers the saved DPAPI-persisted `cookies.runtime.txt` snapshot when present so
/// Windows Chrome/Edge SQLite database locks never break fetches after pulling browser cookies.
pub fn apply_cookie_args(cmd: &mut Command, settings: &AppSettings, runtime_cookie_path: &Path) {
    if runtime_cookie_path.exists() {
        cmd.arg("--cookies").arg(runtime_cookie_path);
    } else if settings.cookie_mode == "browser" && !settings.cookie_browser.is_empty() {
        cmd.arg("--cookies-from-browser").arg(&settings.cookie_browser);
    }
}

/// Inspects stderr for Chrome/Edge v20 App-Bound Encryption, DB locks, 401/403 auth errors, or rate limits.
pub fn diagnose_cookie_stderr(stderr: &str) -> Option<String> {
    let lower = stderr.to_lowercase();
    if lower.contains("failed to decrypt with dpapi") || lower.contains("app-bound") || lower.contains("v20") {
        return Some(
            "Windows 新版 Chrome/Edge 127+ 启用了 App-Bound Encryption (v20) 加密锁，无法直接解密浏览器 Cookie。请改用 Firefox，或在设置中使用「导入 cookies.txt」/「Token 快捷粘贴」。"
                .to_string(),
        );
    }
    if (lower.contains("could not copy") || lower.contains("permission denied") || lower.contains("database is locked"))
        && lower.contains("cookie")
    {
        return Some(
            "浏览器正在运行导致 Cookie 数据库被锁定。请完全关闭浏览器（含托盘后台进程）后重试，或使用「导入 cookies.txt」/「Token 快捷粘贴」。"
                .to_string(),
        );
    }
    if lower.contains("authorizationerror")
        || lower.contains("401 unauthorized")
        || lower.contains("403 forbidden")
        || lower.contains("authentication required")
        || lower.contains("login required")
        || lower.contains("must be logged in")
        || lower.contains("could not authenticate")
    {
        return Some(
            "X 权限验证失败（HTTP 401/403，未登录或 Cookie 已过期）。请前往「设置 → Cookie 认证」重新拉取并保存浏览器 Cookie、导入最新 cookies.txt 或粘贴 auth_token + ct0。"
                .to_string(),
        );
    }
    if lower.contains("429") || lower.contains("rate limit") {
        return Some(
            "触发 X 接口限流（HTTP 429）。建议在设置中适当调大请求间隔，稍等片刻后重试。"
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
/// unified `XFetchResult`, binding video preview frames onto video/gif items (handling both
/// real gallery-dl `num + 1` previews and same-`num` previews) and extracting avatars cleanly.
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
    let mut video_previews_exact: HashMap<(String, i64), String> = HashMap::new();
    let mut video_previews_any: HashMap<String, String> = HashMap::new();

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
        if media_url.is_empty() || media_url.starts_with("text:") {
            // Skip synthetic article HTML text blobs (`text:...`) emitted by newer gallery-dl
            continue;
        }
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
        // Video preview poster emitted when `extractor.twitter.previews=true`:
        // In real gallery-dl, each video is `num=k` and its preview poster is immediately after at `num=k+1`
        // (while some fixtures emit matching `num=k`). Handle both cleanly!
        if raw_type == "preview" {
            if !tweet_id.is_empty() && !media_url.is_empty() {
                let thumb = to_small_x_image_thumb(&media_url);
                video_previews_exact
                    .entry((tweet_id.clone(), num))
                    .or_insert_with(|| thumb.clone());
                if num > 1 {
                    video_previews_exact
                        .entry((tweet_id.clone(), num - 1))
                        .or_insert_with(|| thumb.clone());
                }
                video_previews_any
                    .entry(tweet_id.clone())
                    .or_insert_with(|| thumb.clone());

                let exact_same = format!("{}_{}", tweet_id, num);
                let exact_prev = format!("{}_{}", tweet_id, num - 1);
                let mut attached = false;
                // First try exact same-num or immediately-preceding (num - 1) video/gif item
                for existing in items.iter_mut().rev() {
                    if existing.tweet_id == tweet_id
                        && existing.media_type != "image"
                        && existing.thumb_url.is_empty()
                        && (existing.id == exact_same || existing.id == exact_prev)
                    {
                        existing.thumb_url = thumb.clone();
                        attached = true;
                        break;
                    }
                }
                // Fallback: attach to the most recent un-thumbed video/gif of the same tweet
                if !attached {
                    for existing in items.iter_mut().rev() {
                        if existing.tweet_id == tweet_id
                            && existing.media_type != "image"
                            && existing.thumb_url.is_empty()
                        {
                            existing.thumb_url = thumb.clone();
                            break;
                        }
                    }
                }
            }
            continue;
        }

        let ext = meta
            .get("extension")
            .and_then(|v| v.as_str())
            .unwrap_or("")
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

        let lower_url = media_url.to_lowercase();
        let media_type = if raw_type == "animated_gif" {
            "gif"
        } else if raw_type == "video"
            || lower_url.starts_with("ytdl:")
            || lower_url.contains("video.twimg.com")
            || lower_url.contains(".m3u8")
            || matches!(ext.as_str(), "mp4" | "webm" | "mov" | "m4v" | "m3u8" | "ts")
        {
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

        let safe_tid = if tweet_id.is_empty() {
            format!("u{}", items.len() + 1)
        } else {
            tweet_id.clone()
        };

        items.push(XMediaItem {
            id: format!("{}_{}", safe_tid, num),
            creator_handle: handle.clone(),
            tweet_id: safe_tid,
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

    // Final pass: ensure any video/gif whose preview appeared later gets its exact or fallback thumb_url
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

struct GdlRunOutcome {
    handle: String,
    display_name: String,
    avatar_url: String,
    items: Vec<XMediaItem>,
    stderr: String,
    success: bool,
}

async fn run_gallery_dl_x_query(
    gdl: &Path,
    target_url: &str,
    initial_handle: &str,
    req: &XFetchRequest,
    settings: &AppSettings,
    runtime_cookie_path: &Path,
    is_single_tweet: bool,
    cancel_watch: &mut tokio::sync::watch::Receiver<bool>,
) -> Result<GdlRunOutcome, String> {
    if *cancel_watch.borrow() {
        return Err("Fetch canceled by user".to_string());
    }

    let mut cmd = Command::new(gdl);
    cmd.arg("--dump-json");
    let eff_proxy = resolve_effective_proxy(&settings.proxy_url);
    if !eff_proxy.is_empty() {
        cmd.arg("--proxy").arg(&eff_proxy);
    }
    apply_cookie_args(&mut cmd, settings, runtime_cookie_path);

    // Enable video files, video/GIF poster previews, pinned tweets, video cards (ytdl fallback),
    // and article covers/media (without raw text: HTML dumps).
    cmd.arg("-o").arg("extractor.twitter.videos=true");
    cmd.arg("-o").arg("extractor.twitter.previews=true");
    cmd.arg("-o").arg("extractor.twitter.pinned=true");
    cmd.arg("-o").arg("extractor.twitter.cards=ytdl");
    cmd.arg("-o").arg("extractor.twitter.articles=cover,media");

    // Rate-limit polite delay
    let sleep_sec = (settings.x_request_delay_ms as f64 / 1000.0).max(0.3);
    cmd.arg("-o")
        .arg(format!("extractor.twitter.sleep-request={:.2}", sleep_sec));

    if !is_single_tweet {
        if req.include_retweets {
            cmd.arg("-o").arg("extractor.twitter.retweets=true");
        }
        if req.include_quotes {
            cmd.arg("-o").arg("extractor.twitter.quoted=true");
        }
        // Account for extra preview entries when previews=true by scaling --range safely
        let limit = if req.max_items == 0 {
            180
        } else {
            req.max_items.min(1500)
        };
        cmd.arg("--range").arg(format!("1-{}", (limit * 2).min(3000)));
        // Note: Do NOT pass `--filter "date >= ... or abort()"` here because old pinned tweets
        // appear first in X timelines and trigger premature abort()! Date filtering is applied safely below.
    }

    cmd.arg(target_url)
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

    let status = tokio::select! {
        _ = cancel_watch.changed() => {
            if *cancel_watch.borrow() {
                let _ = child.kill().await;
                stdout_task.abort();
                stderr_task.abort();
                return Err("Fetch canceled by user".to_string());
            }
            child.wait().await.map_err(|e| format!("gallery-dl process failed: {}", e))?
        }
        res = child.wait() => {
            res.map_err(|e| format!("gallery-dl process failed: {}", e))?
        }
    };

    let stdout_bytes = stdout_task.await.unwrap_or_default();
    let stderr_bytes = stderr_task.await.unwrap_or_default();
    let stderr = String::from_utf8_lossy(&stderr_bytes).to_string();

    // Immediately surface clear cookie/auth/rate-limit diagnostics
    if let Some(diag) = diagnose_cookie_stderr(&stderr) {
        return Err(diag);
    }

    let stdout = String::from_utf8_lossy(&stdout_bytes);
    let parsed_val: Value = match serde_json::from_str(&stdout) {
        Ok(v) => v,
        Err(_) => {
            return Ok(GdlRunOutcome {
                handle: initial_handle.to_string(),
                display_name: initial_handle.to_string(),
                avatar_url: String::new(),
                items: Vec::new(),
                stderr,
                success: status.success(),
            });
        }
    };

    let (handle, display_name, avatar_url, items) = parse_gallery_dl_x_json(
        &parsed_val,
        initial_handle,
        req.date_start.as_deref(),
        req.date_end.as_deref(),
    );

    Ok(GdlRunOutcome {
        handle,
        display_name,
        avatar_url,
        items,
        stderr,
        success: status.success(),
    })
}

/// Merges X media items from multiple endpoints (e.g. `/media` + `/media?filter=video` + `/posts`),
/// deduplicating by normalized media URL and preventing primary-key collisions on `id`.
pub fn merge_x_media_items(primary: Vec<XMediaItem>, extra: Vec<XMediaItem>) -> Vec<XMediaItem> {
    let mut merged = Vec::with_capacity(primary.len() + extra.len());
    let mut seen_urls = std::collections::HashSet::new();
    let mut seen_ids = std::collections::HashSet::new();

    for mut item in primary.into_iter().chain(extra.into_iter()) {
        let url_key = item.media_url.trim().to_string();
        if !url_key.is_empty() && !seen_urls.insert(url_key) {
            continue;
        }
        if !seen_ids.insert(item.id.clone()) {
            // Different media URL collided on `tweetId_num` across endpoints -> assign unique suffix
            let mut suffix = 2u32;
            loop {
                let candidate = format!("{}_m{}", item.id, suffix);
                if seen_ids.insert(candidate.clone()) {
                    item.id = candidate;
                    break;
                }
                suffix += 1;
            }
        }
        merged.push(item);
    }

    // Sort newest first by date, then numeric tweet_id descending
    merged.sort_by(|a, b| {
        b.date
            .cmp(&a.date)
            .then_with(|| {
                let aid = a.tweet_id.parse::<u128>().unwrap_or(0);
                let bid = b.tweet_id.parse::<u128>().unwrap_or(0);
                bid.cmp(&aid)
            })
            .then_with(|| a.id.cmp(&b.id))
    });
    merged
}

/// Fetches a creator's media metadata index (or a single tweet if a `/status/` URL is provided)
/// via `gallery-dl --dump-json` with automatic multi-strategy fallback for video-only accounts
/// (X's split `UserVideoTimeline` `/media?filter=video` and `UserOriginalsTimeline` `/posts`).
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
        .ok_or_else(|| {
            "gallery-dl is not installed yet. Open Settings -> Engine Manager to install it with one click."
                .to_string()
        })?;

    // Bridge optional oneshot cancellation into a multi-pass watch channel
    let (cancel_tx, mut cancel_watch) = tokio::sync::watch::channel(false);
    if let Some(rx) = cancel_rx {
        tokio::spawn(async move {
            let _ = rx.await;
            let _ = cancel_tx.send(true);
        });
    }

    let mut handle = initial_handle.clone();
    let mut display_name = initial_handle.clone();
    let mut avatar_url = String::new();
    let mut items: Vec<XMediaItem>;
    let mut last_stderr: String;
    let mut any_success = false;

    let absorb_profile = |out: &GdlRunOutcome,
                          h: &mut String,
                          dn: &mut String,
                          av: &mut String| {
        if (h.is_empty() || h == "unknown") && !out.handle.is_empty() && out.handle != "unknown" {
            *h = out.handle.clone();
        }
        if (dn.is_empty() || dn == h || dn == "unknown")
            && !out.display_name.is_empty()
            && out.display_name != "unknown"
        {
            *dn = out.display_name.clone();
        }
        if av.is_empty() && !out.avatar_url.is_empty() {
            *av = out.avatar_url.clone();
        }
    };

    if let Some(ref tweet_url) = single_tweet_url {
        let out = run_gallery_dl_x_query(
            &gdl,
            tweet_url,
            &initial_handle,
            req,
            settings,
            runtime_cookie_path,
            true,
            &mut cancel_watch,
        )
        .await?;
        absorb_profile(&out, &mut handle, &mut display_name, &mut avatar_url);
        any_success = out.success;
        last_stderr = out.stderr;
        items = out.items;
    } else if req.deep_search_mode {
        let mut date_clause = String::new();
        if let Some(s) = &req.date_start {
            if !s.is_empty() {
                date_clause.push_str(&format!(" since:{}", s));
            }
        }
        if let Some(e) = &req.date_end {
            if !e.is_empty() {
                date_clause.push_str(&format!(" until:{}", e));
            }
        }
        let q1 = format!("from:{} filter:media{}", initial_handle, date_clause);
        let url1 = format!("https://x.com/search?q={}&f=live", urlencoding_simple(&q1));
        let out1 = run_gallery_dl_x_query(
            &gdl,
            &url1,
            &initial_handle,
            req,
            settings,
            runtime_cookie_path,
            false,
            &mut cancel_watch,
        )
        .await?;
        absorb_profile(&out1, &mut handle, &mut display_name, &mut avatar_url);
        any_success |= out1.success;
        last_stderr = out1.stderr;
        items = out1.items;

        let video_count = items.iter().filter(|i| i.media_type != "image").count();
        if items.is_empty() || video_count == 0 {
            let q2 = format!("from:{} filter:native_video{}", initial_handle, date_clause);
            let url2 = format!("https://x.com/search?q={}&f=live", urlencoding_simple(&q2));
            if let Ok(out2) = run_gallery_dl_x_query(
                &gdl,
                &url2,
                &handle,
                req,
                settings,
                runtime_cookie_path,
                false,
                &mut cancel_watch,
            )
            .await
            {
                absorb_profile(&out2, &mut handle, &mut display_name, &mut avatar_url);
                any_success |= out2.success;
                if !out2.items.is_empty() {
                    items = merge_x_media_items(items, out2.items);
                }
            }
        }
    } else {
        // Standard profile fetch:
        // - With retweets: `/all` (UserTweetsAndReplies, fallback `/tweets` for older gallery-dl)
        // - Without retweets: `/media` first, then automatically probe `/media?filter=video`
        //   (X's 2026 dedicated UserVideoTimeline) and `/posts` (UserOriginalsTimeline, fallback `/tweets`)
        //   whenever `/media` returns empty or 0 videos!
        let primary_url = if req.include_retweets {
            format!("https://x.com/{}/all", initial_handle)
        } else {
            format!("https://x.com/{}/media", initial_handle)
        };

        let out1 = run_gallery_dl_x_query(
            &gdl,
            &primary_url,
            &initial_handle,
            req,
            settings,
            runtime_cookie_path,
            false,
            &mut cancel_watch,
        )
        .await?;
        absorb_profile(&out1, &mut handle, &mut display_name, &mut avatar_url);
        any_success |= out1.success;
        last_stderr = out1.stderr;
        items = out1.items;

        if req.include_retweets {
            // Older gallery-dl versions (< 1.32.22) don't support `/all` -> fallback to `/tweets`
            if items.is_empty() {
                let fallback_url = format!("https://x.com/{}/tweets", initial_handle);
                if let Ok(out2) = run_gallery_dl_x_query(
                    &gdl,
                    &fallback_url,
                    &handle,
                    req,
                    settings,
                    runtime_cookie_path,
                    false,
                    &mut cancel_watch,
                )
                .await
                {
                    absorb_profile(&out2, &mut handle, &mut display_name, &mut avatar_url);
                    any_success |= out2.success;
                    if !out2.stderr.trim().is_empty() {
                        last_stderr = out2.stderr;
                    }
                    if !out2.items.is_empty() {
                        items = merge_x_media_items(items, out2.items);
                    }
                }
            }
        } else {
            let mut video_count = items.iter().filter(|i| i.media_type != "image").count();

            // Fallback Pass 1: X's 2026 dedicated Videos tab (`UserVideoTimeline`)
            if items.is_empty() || video_count == 0 {
                let video_tab_url = format!("https://x.com/{}/media?filter=video", initial_handle);
                if let Ok(out_vid) = run_gallery_dl_x_query(
                    &gdl,
                    &video_tab_url,
                    &handle,
                    req,
                    settings,
                    runtime_cookie_path,
                    false,
                    &mut cancel_watch,
                )
                .await
                {
                    absorb_profile(&out_vid, &mut handle, &mut display_name, &mut avatar_url);
                    any_success |= out_vid.success;
                    if !out_vid.items.is_empty() {
                        items = merge_x_media_items(items, out_vid.items);
                        video_count = items.iter().filter(|i| i.media_type != "image").count();
                    }
                }
            }

            // Fallback Pass 2: Full posts timeline (`/posts` -> `UserOriginalsTimeline`, or `/tweets` on older gallery-dl)
            // Captures videos in quote-tweets, video cards, pinned posts, or accounts where UserMedia omits videos.
            if items.is_empty() || video_count == 0 {
                let mut got_posts = false;
                for candidate in [
                    format!("https://x.com/{}/posts", initial_handle),
                    format!("https://x.com/{}/tweets", initial_handle),
                ] {
                    if let Ok(out_posts) = run_gallery_dl_x_query(
                        &gdl,
                        &candidate,
                        &handle,
                        req,
                        settings,
                        runtime_cookie_path,
                        false,
                        &mut cancel_watch,
                    )
                    .await
                    {
                        absorb_profile(&out_posts, &mut handle, &mut display_name, &mut avatar_url);
                        any_success |= out_posts.success;
                        if !out_posts.items.is_empty() {
                            items = merge_x_media_items(items, out_posts.items);
                            got_posts = true;
                            break;
                        }
                        if out_posts.success {
                            // Endpoint is supported by this gallery-dl version; no need to hit legacy alias
                            got_posts = true;
                            break;
                        }
                    }
                }
                let _ = got_posts;
            }
        }
    }

    // Re-align item creator_handle if profile handle was resolved in a later pass
    for it in &mut items {
        if !handle.is_empty() && handle != "unknown" {
            it.creator_handle = handle.clone();
        }
    }

    if items.is_empty() && (!any_success || last_stderr.to_lowercase().contains("[error]")) {
        let detail = last_stderr.lines().take(4).collect::<Vec<_>>().join(" | ");
        return Err(if detail.is_empty() {
            "X 媒体拉取失败或权限不足，请前往「设置 → Cookie 认证」重新保存有效 Cookie，并在「引擎管理器」更新 gallery-dl 到最新版。"
                .to_string()
        } else {
            format!("X 拉取失败：{}", detail)
        });
    }

    if req.max_items > 0 && items.len() > req.max_items {
        items.truncate(req.max_items);
    }

    let warning = if items.is_empty() {
        if !last_stderr.trim().is_empty() {
            Some(last_stderr.lines().take(3).collect::<Vec<_>>().join(" "))
        } else {
            Some(
                "未抓取到媒体内容（已自动尝试媒体页、视频页与主贴时间线）。建议：1) 勾选「包含引用推文」或「包含转推」重试；2) 在「设置 → 引擎管理器」一键更新 gallery-dl 到最新版；3) 确认 X Cookie 有效且该账号非私密/空号。"
                    .to_string(),
            )
        }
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

/// Extracts cookies from the specified local browser (`firefox` / `chrome` / `edge`) into Netscape format,
/// verifies that an active X session (`auth_token`) is genuinely present, and returns the normalized
/// cookie text so the caller can encrypt and persist it via DPAPI.
pub async fn extract_and_verify_browser_cookies(
    browser: &str,
    settings: &AppSettings,
    engines_dir: &Path,
    cache_dir: &Path,
) -> Result<(String, XCookieSummary), String> {
    let gdl = resolve_engine_path("gallery-dl", &settings.custom_gallerydl_path, engines_dir);
    let ytdlp = resolve_engine_path("yt-dlp", &settings.custom_ytdlp_path, engines_dir);
    if gdl.is_none() && ytdlp.is_none() {
        return Err("请先在「设置 → 引擎管理器」一键安装 gallery-dl 或 yt-dlp 后再拉取浏览器 Cookie。".to_string());
    }

    let _ = fs::create_dir_all(cache_dir);
    let tmp_path = cache_dir.join(format!("browser_cookie_export_{}.txt", Uuid::new_v4()));
    let mut combined_stderr = String::new();
    let mut best_text = String::new();
    let mut best_summary = XCookieSummary::default();

    // Attempt 1: gallery-dl --cookies-from-browser <browser> --cookies-export <tmp_path>
    if let Some(ref gdl_bin) = gdl {
        let mut cmd = Command::new(gdl_bin);
        cmd.arg("--dump-json")
            .arg("--range")
            .arg("1-1")
            .arg("--cookies-from-browser")
            .arg(browser)
            .arg("--cookies-export")
            .arg(&tmp_path);
        let eff_proxy = resolve_effective_proxy(&settings.proxy_url);
        if !eff_proxy.is_empty() {
            cmd.arg("--proxy").arg(&eff_proxy);
        }
        cmd.arg("https://x.com/X/media");
        #[cfg(windows)]
        cmd.creation_flags(0x08000000);

        if let Ok(out) = cmd.output().await {
            let err_s = String::from_utf8_lossy(&out.stderr);
            if !err_s.trim().is_empty() {
                combined_stderr.push_str(&err_s);
                combined_stderr.push('\n');
            }
            if let Ok(raw) = fs::read_to_string(&tmp_path) {
                let summary = inspect_netscape_cookies(&raw);
                if summary.has_x_auth_token || summary.total_cookies > best_summary.total_cookies {
                    best_text = raw;
                    best_summary = summary;
                }
            }
        }
    }

    // Attempt 2 (fallback): yt-dlp --cookies-from-browser <browser> --cookies <tmp_path>
    // Useful when gallery-dl is missing or failed to export the full browser jar.
    if !best_summary.has_x_auth_token {
        if let Some(ref yt_bin) = ytdlp {
            let _ = fs::remove_file(&tmp_path);
            let mut cmd = Command::new(yt_bin);
            cmd.arg("--skip-download")
                .arg("--no-warnings")
                .arg("--ignore-errors")
                .arg("--cookies-from-browser")
                .arg(browser)
                .arg("--cookies")
                .arg(&tmp_path);
            let eff_proxy = resolve_effective_proxy(&settings.proxy_url);
            if !eff_proxy.is_empty() {
                cmd.arg("--proxy").arg(&eff_proxy);
            }
            cmd.arg("https://x.com/X");
            #[cfg(windows)]
            cmd.creation_flags(0x08000000);

            if let Ok(out) = cmd.output().await {
                let err_s = String::from_utf8_lossy(&out.stderr);
                if !err_s.trim().is_empty() {
                    combined_stderr.push_str(&err_s);
                    combined_stderr.push('\n');
                }
                if let Ok(raw) = fs::read_to_string(&tmp_path) {
                    let summary = inspect_netscape_cookies(&raw);
                    if summary.has_x_auth_token || summary.total_cookies > best_summary.total_cookies {
                        best_text = raw;
                        best_summary = summary;
                    }
                }
            }
        }
    }

    // Always clean up temporary plaintext cookie file immediately
    let _ = fs::remove_file(&tmp_path);

    if best_summary.has_x_auth_token {
        return Ok((normalize_netscape_cookies(&best_text), best_summary));
    }

    if let Some(diag) = diagnose_cookie_stderr(&combined_stderr) {
        return Err(diag);
    }

    if best_summary.total_cookies > 0 {
        return Err(format!(
            "已读取 {} 浏览器 Cookie（共 {} 条），但未检测到有效的 X 登录凭证 (auth_token)。请先在该浏览器打开并登录 x.com；若 Chrome/Edge 已登录仍读不到 auth_token（受 Windows 127+ v20 加密锁影响），请改用 Firefox，或使用「导入 cookies.txt」/「Token 快捷粘贴」。",
            browser, best_summary.total_cookies
        ));
    }

    let snippet = combined_stderr
        .lines()
        .filter(|l| !l.trim().is_empty())
        .take(3)
        .collect::<Vec<_>>()
        .join(" | ");
    Err(if snippet.is_empty() {
        format!(
            "未能从 {} 提取到任何 Cookie。请先点击「启动该浏览器打开 X 登录页」完成登录，或改用「导入 cookies.txt」/「Token 快捷粘贴」。",
            browser
        )
    } else {
        format!("从 {} 提取 Cookie 失败：{}", browser, snippet)
    })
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
        // Real gallery-dl emits enumerate(files, 1): video1=1, preview1=2, video2=3, preview2=4
        let sample = json!([
            [3, "https://video.twimg.com/v1.mp4", {
                "tweet_id": 2001, "num": 1, "type": "video", "extension": "mp4", "date": "2026-12-25"
            }],
            [3, "https://pbs.twimg.com/thumb1.jpg?name=orig", {
                "tweet_id": 2001, "num": 2, "type": "preview", "extension": "jpg", "date": "2026-12-25"
            }],
            [3, "https://video.twimg.com/v2.mp4", {
                "tweet_id": 2001, "num": 3, "type": "video", "extension": "mp4", "date": "2026-12-25"
            }],
            [3, "https://pbs.twimg.com/thumb2.jpg?name=orig", {
                "tweet_id": 2001, "num": 4, "type": "preview", "extension": "jpg", "date": "2026-12-25"
            }]
        ]);
        let (_, _, _, items) = parse_gallery_dl_x_json(&sample, "userA", None, None);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].thumb_url, "https://pbs.twimg.com/thumb1.jpg?name=small");
        assert_eq!(items[1].thumb_url, "https://pbs.twimg.com/thumb2.jpg?name=small");
    }

    #[test]
    fn test_ytdl_card_video_and_skip_text_blobs() {
        let sample = json!([
            [3, "text:<html>article</html>", {
                "tweet_id": 3001, "num": 1, "type": "article:html", "extension": "html", "date": "2026-12-28"
            }],
            [3, "ytdl:https://x.com/i/web/status/3002", {
                "tweet_id": 3002, "num": 1, "date": "2026-12-29", "content": "Card video"
            }]
        ]);
        let (_, _, _, items) = parse_gallery_dl_x_json(&sample, "shuguoai", None, None);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].tweet_id, "3002");
        assert_eq!(items[0].media_type, "video");
    }

    #[test]
    fn test_merge_x_media_items_dedup_and_sort() {
        let a = XMediaItem {
            id: "100_1".into(),
            creator_handle: "shuguoai".into(),
            tweet_id: "100".into(),
            media_type: "video".into(),
            date: "2026-12-20".into(),
            title: "v1".into(),
            thumb_url: "".into(),
            media_url: "https://video.twimg.com/a.mp4".into(),
            resolution: "".into(),
            duration_sec: 10,
            size_bytes: 0,
            archived: false,
            metadata_json: "{}".into(),
        };
        let b_dup = a.clone();
        let c_newer = XMediaItem {
            id: "1000_1".into(),
            tweet_id: "1000".into(),
            date: "2026-12-20".into(),
            media_url: "https://video.twimg.com/b.mp4".into(),
            ..a.clone()
        };
        let merged = merge_x_media_items(vec![a], vec![b_dup, c_newer]);
        assert_eq!(merged.len(), 2);
        // Numeric tweet_id descending: 1000 before 100
        assert_eq!(merged[0].tweet_id, "1000");
        assert_eq!(merged[1].tweet_id, "100");
    }

    #[test]
    fn test_diagnose_cookie_stderr_patterns() {
        assert!(diagnose_cookie_stderr("[twitter][error] AuthorizationError: 401 Unauthorized").unwrap().contains("401/403"));
        assert!(diagnose_cookie_stderr("Failed to decrypt with DPAPI (v20)").unwrap().contains("v20"));
        assert!(diagnose_cookie_stderr("Could not copy Chrome cookie database").unwrap().contains("锁定"));
        assert!(diagnose_cookie_stderr("HTTP Error 429: Too Many Requests").unwrap().contains("429"));
        assert!(diagnose_cookie_stderr("normal info output").is_none());
    }
}
