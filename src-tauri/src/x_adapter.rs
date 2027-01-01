use crate::config::AppSettings;
use crate::db::XMediaItem;
use crate::engines::resolve_engine_path;
use crate::proxy_media::resolve_effective_proxy;
use crate::utils::{inspect_netscape_cookies, normalize_netscape_cookies, XCookieSummary};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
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

/// Detects whether input is a direct single-tweet URL (`https://x.com/<user>/status/<id>`)
/// and canonicalizes it by stripping `/video/1`, `/photo/1`, query params, and proxy domains.
pub fn extract_single_tweet_url(raw: &str) -> Option<String> {
    let s = raw.trim();
    let lower = s.to_lowercase();
    if (lower.contains("x.com/")
        || lower.contains("twitter.com/")
        || lower.contains("fxtwitter.com/")
        || lower.contains("vxtwitter.com/")
        || lower.contains("fixupx.com/"))
        && (lower.contains("/status/") || lower.contains("/statuses/"))
    {
        let clean = s.split(['?', '#']).next().unwrap_or(s);
        let with_scheme = if clean.starts_with("http://") || clean.starts_with("https://") {
            clean.to_string()
        } else {
            format!("https://{}", clean)
        };
        if let Ok(parsed) = url::Url::parse(&with_scheme) {
            let segs: Vec<&str> = parsed.path().split('/').filter(|p| !p.is_empty()).collect();
            if let Some(pos) = segs
                .iter()
                .position(|p| p.eq_ignore_ascii_case("status") || p.eq_ignore_ascii_case("statuses"))
            {
                if let Some(tid) = segs.get(pos + 1) {
                    if !tid.is_empty() && tid.chars().all(|c| c.is_ascii_digit()) {
                        let user_seg = if pos == 1 && !segs[0].eq_ignore_ascii_case("i") {
                            segs[0]
                        } else {
                            "i"
                        };
                        return Some(format!("https://x.com/{}/status/{}", user_seg, tid));
                    }
                }
            }
        }
        let normalized = with_scheme
            .replace("fxtwitter.com/", "x.com/")
            .replace("vxtwitter.com/", "x.com/")
            .replace("fixupx.com/", "x.com/");
        return Some(normalized);
    }
    None
}

/// RAII temporary copy of `cookies.runtime.txt` so `yt-dlp` (which writes back to `--cookies` on exit)
/// can never race, lock, or corrupt the shared runtime cookie file across concurrent downloads.
pub struct ScopedCookieCopy {
    path: Option<PathBuf>,
}

impl ScopedCookieCopy {
    pub fn from_runtime(runtime_cookie_path: &Path) -> Self {
        if !runtime_cookie_path.exists() {
            return Self { path: None };
        }
        let parent = runtime_cookie_path
            .parent()
            .unwrap_or_else(|| Path::new("."));
        let copy_path = parent.join(format!("yt_cookie_{}.txt", Uuid::new_v4()));
        if fs::copy(runtime_cookie_path, &copy_path).is_ok() {
            Self {
                path: Some(copy_path),
            }
        } else {
            Self { path: None }
        }
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }
}

impl Drop for ScopedCookieCopy {
    fn drop(&mut self) {
        if let Some(ref p) = self.path {
            let _ = fs::remove_file(p);
        }
    }
}

/// Applies cookie arguments to `gallery-dl` (read-only: disables `cookies-update` so the shared runtime jar is never mutated).
pub fn apply_cookie_args(cmd: &mut Command, settings: &AppSettings, runtime_cookie_path: &Path) {
    if runtime_cookie_path.exists() {
        cmd.arg("--cookies")
            .arg(runtime_cookie_path)
            .arg("-o")
            .arg("cookies-update=false");
    } else if settings.cookie_mode == "browser" && !settings.cookie_browser.is_empty() {
        cmd.arg("--cookies-from-browser").arg(&settings.cookie_browser);
    }
}

/// Applies cookie arguments to `yt-dlp` using an isolated per-process copy of `cookies.runtime.txt`.
/// Caller MUST hold the returned `ScopedCookieCopy` alive until the child `yt-dlp` process finishes!
pub fn apply_ytdlp_cookie_args(
    cmd: &mut Command,
    settings: &AppSettings,
    runtime_cookie_path: &Path,
) -> ScopedCookieCopy {
    let scoped = ScopedCookieCopy::from_runtime(runtime_cookie_path);
    if let Some(copy_path) = scoped.path() {
        cmd.arg("--cookies").arg(copy_path);
    } else if runtime_cookie_path.exists() {
        cmd.arg("--cookies").arg(runtime_cookie_path);
    } else if settings.cookie_mode == "browser" && !settings.cookie_browser.is_empty() {
        cmd.arg("--cookies-from-browser").arg(&settings.cookie_browser);
    }
    scoped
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
        if is_single_tweet { None } else { req.date_start.as_deref() },
        if is_single_tweet { None } else { req.date_end.as_deref() },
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

/// Parses `yt-dlp -J` JSON output for a single tweet (both single-video and multi-video tweet playlists)
/// into `XMediaItem` records so single-tweet video URLs work even when `gallery-dl` misses or lacks cookies.
pub fn parse_ytdlp_single_tweet_json(
    val: &Value,
    tweet_url: &str,
    initial_handle: &str,
) -> (String, String, Vec<XMediaItem>) {
    let mut handle = initial_handle.to_string();
    let mut display_name = handle.clone();
    let mut items = Vec::new();

    let entries: Vec<&Value> = if val.get("_type").and_then(|v| v.as_str()) == Some("playlist") {
        val.get("entries")
            .and_then(|v| v.as_array())
            .map(|a| a.iter().collect())
            .unwrap_or_default()
    } else {
        vec![val]
    };

    let fallback_tid = tweet_url
        .rsplit('/')
        .next()
        .unwrap_or("")
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .to_string();

    let parent_uploader_id = val
        .get("uploader_id")
        .and_then(|v| v.as_str())
        .map(|s| s.trim_start_matches('@').to_string())
        .filter(|s| !s.is_empty());
    let parent_uploader = val
        .get("uploader")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty());

    let is_multi = entries.len() > 1;

    for (idx, entry) in entries.iter().enumerate() {
        let u_id = entry
            .get("uploader_id")
            .and_then(|v| v.as_str())
            .map(|s| s.trim_start_matches('@').to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| parent_uploader_id.clone());
        if (handle.is_empty() || handle == "unknown") && u_id.is_some() {
            handle = u_id.unwrap();
        }
        let u_nick = entry
            .get("uploader")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| parent_uploader.clone());
        if (display_name.is_empty() || display_name == handle || display_name == "unknown") && u_nick.is_some() {
            display_name = u_nick.unwrap();
        }

        let tid = entry
            .get("id")
            .and_then(|v| v.as_str())
            .map(|s| s.split('-').next().unwrap_or(s).to_string())
            .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()))
            .unwrap_or_else(|| fallback_tid.clone());
        let safe_tid = if tid.is_empty() {
            format!("yt{}", idx + 1)
        } else {
            tid
        };

        // Prefer highest-bitrate direct progressive MP4 (video+audio muxed) for fast direct download + Lightbox preview;
        // otherwise delegate directly to `ytdl:<tweet_url>` so yt-dlp + FFmpeg merges HLS/DASH cleanly.
        let mut best_mp4: Option<(i64, String, i64, i64)> = None;
        if let Some(fmts) = entry.get("formats").and_then(|v| v.as_array()) {
            for f in fmts {
                let ext = f.get("ext").and_then(|v| v.as_str()).unwrap_or("");
                let proto = f.get("protocol").and_then(|v| v.as_str()).unwrap_or("");
                let vcodec = f.get("vcodec").and_then(|v| v.as_str()).unwrap_or("none");
                let acodec = f.get("acodec").and_then(|v| v.as_str()).unwrap_or("none");
                let furl = f.get("url").and_then(|v| v.as_str()).unwrap_or("");
                if ext.eq_ignore_ascii_case("mp4")
                    && (proto.is_empty() || proto == "https" || proto == "http")
                    && vcodec != "none"
                    && acodec != "none"
                    && furl.starts_with("http")
                    && !furl.contains(".m3u8")
                {
                    let h = f.get("height").and_then(|v| v.as_i64()).unwrap_or(0);
                    let w = f.get("width").and_then(|v| v.as_i64()).unwrap_or(0);
                    let tbr = f.get("tbr").and_then(|v| v.as_f64()).unwrap_or(0.0) as i64;
                    let score = h * 100_000 + tbr;
                    if best_mp4.as_ref().map(|b| score > b.0).unwrap_or(true) {
                        best_mp4 = Some((score, furl.to_string(), w, h));
                    }
                }
            }
        }

        let (media_url, width, height) = if let Some((_, mp4_url, w, h)) = best_mp4 {
            (mp4_url, w, h)
        } else {
            let w = entry.get("width").and_then(|v| v.as_i64()).unwrap_or(0);
            let h = entry.get("height").and_then(|v| v.as_i64()).unwrap_or(0);
            (format!("ytdl:{}", tweet_url), w, h)
        };

        let resolution = if width > 0 && height > 0 {
            format!("{}×{}", width, height)
        } else {
            String::new()
        };
        let duration_sec = entry
            .get("duration")
            .and_then(|v| v.as_f64())
            .map(|f| f.round() as i64)
            .unwrap_or(0);
        let raw_date = entry
            .get("upload_date")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let date = if raw_date.len() == 8 && raw_date.bytes().all(|b| b.is_ascii_digit()) {
            format!("{}-{}-{}", &raw_date[0..4], &raw_date[4..6], &raw_date[6..8])
        } else {
            String::new()
        };
        let title = entry
            .get("description")
            .or_else(|| entry.get("title"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .lines()
            .next()
            .unwrap_or("")
            .to_string();
        let thumb_url = entry
            .get("thumbnail")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        let meta_obj = serde_json::json!({
            "extension": "mp4",
            "source": "yt-dlp",
            "playlistItem": if is_multi { Some(idx + 1) } else { None },
            "tweetUrl": tweet_url,
        });

        items.push(XMediaItem {
            id: format!("{}_{}", safe_tid, idx + 1),
            creator_handle: handle.clone(),
            tweet_id: safe_tid,
            media_type: "video".to_string(),
            date,
            title,
            thumb_url,
            media_url,
            resolution,
            duration_sec,
            size_bytes: 0,
            archived: false,
            metadata_json: meta_obj.to_string(),
        });
    }

    for it in &mut items {
        if it.creator_handle.is_empty() || it.creator_handle == "unknown" {
            it.creator_handle = handle.clone();
        }
    }

    (handle, display_name, items)
}

async fn run_ytdlp_single_tweet_once(
    ytdlp: &Path,
    tweet_url: &str,
    settings: &AppSettings,
    runtime_cookie_path: &Path,
    use_cookies: bool,
    cancel_watch: &mut tokio::sync::watch::Receiver<bool>,
) -> Result<(Value, String), String> {
    if *cancel_watch.borrow() {
        return Err("Fetch canceled by user".to_string());
    }
    let mut cmd = Command::new(ytdlp);
    cmd.arg("-J")
        .arg("--no-warnings")
        .arg("--skip-download")
        .arg("--referer")
        .arg("https://x.com/");
    let eff_proxy = resolve_effective_proxy(&settings.proxy_url);
    if !eff_proxy.is_empty() {
        cmd.arg("--proxy").arg(&eff_proxy);
    }
    let _cookie_guard = if use_cookies {
        Some(apply_ytdlp_cookie_args(&mut cmd, settings, runtime_cookie_path))
    } else {
        None
    };
    cmd.arg(tweet_url)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to launch yt-dlp: {}", e))?;
    let mut stdout_pipe = child.stdout.take().ok_or("yt-dlp stdout missing")?;
    let mut stderr_pipe = child.stderr.take().ok_or("yt-dlp stderr missing")?;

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
            child.wait().await.map_err(|e| format!("yt-dlp process failed: {}", e))?
        }
        res = child.wait() => {
            res.map_err(|e| format!("yt-dlp process failed: {}", e))?
        }
    };

    let stdout_bytes = stdout_task.await.unwrap_or_default();
    let stderr_bytes = stderr_task.await.unwrap_or_default();
    let stderr = String::from_utf8_lossy(&stderr_bytes).to_string();

    if !status.success() {
        return Err(stderr);
    }
    let val: Value = serde_json::from_slice(&stdout_bytes)
        .map_err(|e| format!("Parse yt-dlp single tweet JSON failed: {}", e))?;
    Ok((val, stderr))
}

async fn fetch_single_tweet_via_ytdlp(
    tweet_url: &str,
    initial_handle: &str,
    settings: &AppSettings,
    engines_dir: &Path,
    runtime_cookie_path: &Path,
    cancel_watch: &mut tokio::sync::watch::Receiver<bool>,
) -> Result<(String, String, Vec<XMediaItem>), String> {
    let ytdlp = resolve_engine_path("yt-dlp", &settings.custom_ytdlp_path, engines_dir)
        .ok_or_else(|| "yt-dlp not installed".to_string())?;

    let has_cookies = runtime_cookie_path.exists()
        || (settings.cookie_mode == "browser" && !settings.cookie_browser.is_empty());

    // Try with cookies first if present; if that fails (e.g. stale cookies on a public tweet),
    // automatically retry anonymously via yt-dlp's Twitter syndication fallback!
    let val = if has_cookies {
        match run_ytdlp_single_tweet_once(
            &ytdlp,
            tweet_url,
            settings,
            runtime_cookie_path,
            true,
            cancel_watch,
        )
        .await
        {
            Ok((v, _)) => v,
            Err(e) if e.contains("canceled") => return Err(e),
            Err(err_with_cookie) => {
                match run_ytdlp_single_tweet_once(
                    &ytdlp,
                    tweet_url,
                    settings,
                    runtime_cookie_path,
                    false,
                    cancel_watch,
                )
                .await
                {
                    Ok((v, _)) => v,
                    Err(_) => return Err(err_with_cookie),
                }
            }
        }
    } else {
        run_ytdlp_single_tweet_once(
            &ytdlp,
            tweet_url,
            settings,
            runtime_cookie_path,
            false,
            cancel_watch,
        )
        .await?
        .0
    };

    Ok(parse_ytdlp_single_tweet_json(&val, tweet_url, initial_handle))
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
/// (X's split `UserVideoTimeline` `/media?filter=video` and `UserOriginalsTimeline` `/posts`)
/// and automatic `yt-dlp` fallback for single-tweet videos.
pub async fn fetch_x_creator_media(
    req: &XFetchRequest,
    settings: &AppSettings,
    engines_dir: &Path,
    runtime_cookie_path: &Path,
    cancel_rx: Option<tokio::sync::oneshot::Receiver<()>>,
) -> Result<XFetchResult, String> {
    let single_tweet_url = extract_single_tweet_url(&req.input);
    let initial_handle = normalize_x_handle(&req.input);
    if initial_handle.is_empty() && single_tweet_url.is_none() {
        return Err("Please enter a valid X username, profile URL, or tweet URL".to_string());
    }

    let gdl_opt = resolve_engine_path("gallery-dl", &settings.custom_gallerydl_path, engines_dir);
    if gdl_opt.is_none() && single_tweet_url.is_none() {
        return Err(
            "gallery-dl is not installed yet. Open Settings -> Engine Manager to install it with one click."
                .to_string(),
        );
    }

    // Bridge optional oneshot cancellation into a multi-pass watch channel
    let (cancel_tx, mut cancel_watch) = tokio::sync::watch::channel(false);
    if let Some(rx) = cancel_rx {
        tokio::spawn(async move {
            let _ = rx.await;
            let _ = cancel_tx.send(true);
        });
    }

    let mut handle = if initial_handle.is_empty() {
        "unknown".to_string()
    } else {
        initial_handle.clone()
    };
    let mut display_name = handle.clone();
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
        let mut gdl_err: Option<String> = None;
        if let Some(ref gdl) = gdl_opt {
            match run_gallery_dl_x_query(
                gdl,
                tweet_url,
                &handle,
                req,
                settings,
                runtime_cookie_path,
                true,
                &mut cancel_watch,
            )
            .await
            {
                Ok(out) => {
                    absorb_profile(&out, &mut handle, &mut display_name, &mut avatar_url);
                    any_success = out.success;
                    last_stderr = out.stderr;
                    items = out.items;
                }
                Err(e) if e.contains("canceled") => return Err(e),
                Err(e) => {
                    gdl_err = Some(e.clone());
                    last_stderr = e;
                    items = Vec::new();
                }
            }
        } else {
            last_stderr = String::new();
            items = Vec::new();
        }

        // Single-tweet video fallback via yt-dlp whenever gallery-dl failed, returned empty,
        // or found no videos (handles syndication/public videos, embedded cards, and rotated GraphQL IDs).
        let has_video = items.iter().any(|i| i.media_type != "image");
        if items.is_empty() || !has_video {
            match fetch_single_tweet_via_ytdlp(
                tweet_url,
                &handle,
                settings,
                engines_dir,
                runtime_cookie_path,
                &mut cancel_watch,
            )
            .await
            {
                Ok((yt_handle, yt_nick, yt_items)) => {
                    if (handle.is_empty() || handle == "unknown") && !yt_handle.is_empty() && yt_handle != "unknown" {
                        handle = yt_handle;
                    }
                    if (display_name.is_empty() || display_name == handle || display_name == "unknown")
                        && !yt_nick.is_empty()
                        && yt_nick != "unknown"
                    {
                        display_name = yt_nick;
                    }
                    if !yt_items.is_empty() {
                        any_success = true;
                        items = merge_x_media_items(items, yt_items);
                    }
                }
                Err(e) if e.contains("canceled") => return Err(e),
                Err(yt_err) => {
                    if items.is_empty() {
                        if let Some(orig) = gdl_err {
                            return Err(orig);
                        }
                        if last_stderr.trim().is_empty() {
                            last_stderr = yt_err;
                        }
                    }
                }
            }
        } else if let Some(orig) = gdl_err {
            if items.is_empty() {
                return Err(orig);
            }
        }
    } else if req.deep_search_mode {
        let gdl = gdl_opt.unwrap();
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
        let gdl = gdl_opt.unwrap();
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

/// Reads Firefox `cookies.sqlite` TOGETHER with `cookies.sqlite-wal` and `cookies.sqlite-shm`
/// by copying all three files into a temp directory and opening with `rusqlite`.
/// Unlike `gallery-dl` (`immutable=1`) and `yt-dlp` (which omits `-wal`), this immediately sees
/// brand-new `auth_token` cookies even 1 second after signing in while Firefox is still open!
pub fn extract_firefox_cookies_from_db(db_path: &Path, work_dir: &Path) -> Result<(String, XCookieSummary), String> {
    let tmp_dir = work_dir.join(format!("ff_wal_{}", Uuid::new_v4()));
    fs::create_dir_all(&tmp_dir).map_err(|e| e.to_string())?;
    let dst_db = tmp_dir.join("cookies.sqlite");
    fs::copy(db_path, &dst_db).map_err(|e| {
        let _ = fs::remove_dir_all(&tmp_dir);
        format!("copy firefox cookies.sqlite failed: {}", e)
    })?;
    // Copy WAL + SHM sidecars if present so uncommitted Firefox login cookies are replayed!
    for suffix in ["-wal", "-shm"] {
        let mut src_os = db_path.as_os_str().to_os_string();
        src_os.push(suffix);
        let src_sidecar = PathBuf::from(src_os);
        if src_sidecar.exists() {
            let mut dst_os = dst_db.as_os_str().to_os_string();
            dst_os.push(suffix);
            let _ = fs::copy(&src_sidecar, PathBuf::from(dst_os));
        }
    }

    let res = (|| -> Result<(String, XCookieSummary), String> {
        let conn = rusqlite::Connection::open(&dst_db)
            .map_err(|e| format!("open copied firefox db failed: {}", e))?;
        let mut stmt = conn
            .prepare("SELECT host, path, isSecure, expiry, name, value, isHttpOnly FROM moz_cookies")
            .map_err(|e| format!("query moz_cookies failed: {}", e))?;

        let mut out = String::from("# Netscape HTTP Cookie File\n");
        let rows = stmt
            .query_map([], |r| {
                let host: String = r.get(0)?;
                let path: String = r.get(1)?;
                let is_secure: i64 = r.get(2)?;
                let expiry: i64 = r.get(3)?;
                let name: String = r.get(4)?;
                let value: String = r.get(5)?;
                let is_httponly: i64 = r.get(6)?;
                Ok((host, path, is_secure, expiry, name, value, is_httponly))
            })
            .map_err(|e| format!("iterate moz_cookies failed: {}", e))?;

        for row in rows.flatten() {
            let (host, path, is_secure, expiry_raw, name, value, is_httponly) = row;
            if host.is_empty() || name.is_empty() {
                continue;
            }
            // Sanitize tabs/newlines so malformed values cannot break Netscape format
            let clean_val = value.replace(['\t', '\r', '\n'], "");
            let include_subdomains = if host.starts_with('.') { "TRUE" } else { "FALSE" };
            let secure_flag = if is_secure != 0 { "TRUE" } else { "FALSE" };
            let expiry = if expiry_raw > 10_000_000_000 {
                expiry_raw / 1000
            } else {
                expiry_raw.max(0)
            };
            let domain_col = if is_httponly != 0 {
                format!("#HttpOnly_{}", host)
            } else {
                host
            };
            out.push_str(&format!(
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                domain_col,
                include_subdomains,
                if path.is_empty() { "/" } else { &path },
                secure_flag,
                expiry,
                name,
                clean_val
            ));
        }

        let summary = inspect_netscape_cookies(&out);
        Ok((out, summary))
    })();

    let _ = fs::remove_dir_all(&tmp_dir);
    res
}

fn find_firefox_cookie_dbs() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    #[cfg(windows)]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            roots.push(PathBuf::from(appdata).join("Mozilla").join("Firefox").join("Profiles"));
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = dirs::home_dir() {
            roots.push(home.join("Library/Application Support/Firefox/Profiles"));
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(home) = dirs::home_dir() {
            roots.push(home.join(".mozilla/firefox"));
            roots.push(home.join("snap/firefox/common/.mozilla/firefox"));
        }
    }

    let mut dbs: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for root in roots {
        let Ok(entries) = fs::read_dir(&root) else { continue };
        for entry in entries.flatten() {
            let candidate = entry.path().join("cookies.sqlite");
            if candidate.is_file() {
                // Sort by the newest mtime of either cookies.sqlite OR cookies.sqlite-wal!
                let mut mtime = fs::metadata(&candidate)
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::UNIX_EPOCH);
                let wal = entry.path().join("cookies.sqlite-wal");
                if let Ok(wm) = fs::metadata(&wal).and_then(|m| m.modified()) {
                    if wm > mtime {
                        mtime = wm;
                    }
                }
                dbs.push((mtime, candidate));
            }
        }
    }
    dbs.sort_by(|a, b| b.0.cmp(&a.0));
    dbs.into_iter().map(|(_, p)| p).collect()
}

fn extract_firefox_cookies_native(cache_dir: &Path) -> Option<(String, XCookieSummary)> {
    let dbs = find_firefox_cookie_dbs();
    let mut best: Option<(String, XCookieSummary)> = None;
    for db in dbs {
        if let Ok((txt, summary)) = extract_firefox_cookies_from_db(&db, cache_dir) {
            if summary.has_x_auth_token {
                return Some((txt, summary));
            }
            if best
                .as_ref()
                .map(|(_, bs)| summary.total_cookies > bs.total_cookies)
                .unwrap_or(summary.total_cookies > 0)
            {
                best = Some((txt, summary));
            }
        }
    }
    best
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
    let _ = fs::create_dir_all(cache_dir);
    let mut combined_stderr = String::new();
    let mut best_text = String::new();
    let mut best_summary = XCookieSummary::default();

    // Attempt 0 (Firefox Native Live WAL Reader):
    // Reads `cookies.sqlite` + `cookies.sqlite-wal` + `-shm` directly in pure Rust across all profiles.
    // Instant, zero network, works even while Firefox is open right after logging in!
    if browser == "firefox" {
        if let Some((txt, summary)) = extract_firefox_cookies_native(cache_dir) {
            if summary.has_x_auth_token {
                return Ok((normalize_netscape_cookies(&txt), summary));
            }
            best_text = txt;
            best_summary = summary;
        }
    }

    let gdl = resolve_engine_path("gallery-dl", &settings.custom_gallerydl_path, engines_dir);
    let ytdlp = resolve_engine_path("yt-dlp", &settings.custom_ytdlp_path, engines_dir);
    if gdl.is_none() && ytdlp.is_none() {
        if best_summary.total_cookies > 0 {
            return Err(format!(
                "已读取 {} 浏览器 Cookie（共 {} 条），但未检测到有效的 X 登录凭证 (auth_token)。请先在该浏览器打开并登录 x.com。",
                browser, best_summary.total_cookies
            ));
        }
        return Err("请先在「设置 → 引擎管理器」一键安装 gallery-dl 或 yt-dlp 后再拉取浏览器 Cookie。".to_string());
    }

    let tmp_path = cache_dir.join(format!("browser_cookie_export_{}.txt", Uuid::new_v4()));

    // Attempt 1: gallery-dl --simulate --cookies-from-browser <browser> --cookies-export <tmp_path> http://0/file.jpg
    // NOTE: Must use `--simulate` (SimulationJob -> DownloadJob::handle_finalize -> cookies_store),
    // NOT `--dump-json` (DataJob NEVER calls cookies_store!). `http://0/file.jpg` triggers DirectlinkExtractor
    // with zero network requests and exports the complete browser cookie jar!
    if let Some(ref gdl_bin) = gdl {
        let mut cmd = Command::new(gdl_bin);
        cmd.arg("--simulate")
            .arg("--cookies-from-browser")
            .arg(browser)
            .arg("--cookies-export")
            .arg(&tmp_path)
            .arg("http://0/file.jpg");
        #[cfg(windows)]
        cmd.creation_flags(0x08000000);

        if let Ok(out) = tokio::time::timeout(std::time::Duration::from_secs(20), cmd.output()).await {
            if let Ok(out) = out {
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

    // Attempt 2 (fallback): yt-dlp --skip-download --ignore-errors --cookies-from-browser <browser> --cookies <tmp_path> http://0/
    // `YoutubeDL.close()` always calls `self.cookiejar.save()` on exit, writing all extracted browser cookies to `tmp_path`.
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
                .arg(&tmp_path)
                .arg("http://0/");
            #[cfg(windows)]
            cmd.creation_flags(0x08000000);

            if let Ok(out) = tokio::time::timeout(std::time::Duration::from_secs(20), cmd.output()).await {
                if let Ok(out) = out {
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
        assert_eq!(
            extract_single_tweet_url("https://x.com/NASA/status/1991021/video/1?t=abc").as_deref(),
            Some("https://x.com/NASA/status/1991021")
        );
        assert_eq!(
            extract_single_tweet_url("https://fxtwitter.com/i/web/status/1991021/photo/2").as_deref(),
            Some("https://x.com/i/status/1991021")
        );
        assert!(extract_single_tweet_url("https://x.com/NASA").is_none());
        assert!(extract_single_tweet_url("@NASA").is_none());
        assert_eq!(normalize_x_handle("https://x.com/NASA/status/1991021?s=20"), "NASA");
        assert_eq!(normalize_x_handle("@SpaceX"), "SpaceX");
    }

    #[test]
    fn test_parse_ytdlp_single_tweet_json_single_and_playlist() {
        let single = json!({
            "id": "1991021",
            "uploader_id": "@shuguoai",
            "uploader": "Shuguo AI",
            "upload_date": "20261230",
            "description": "Demo single tweet video\nline 2",
            "thumbnail": "https://pbs.twimg.com/thumb.jpg",
            "duration": 18.4,
            "formats": [
                {"format_id": "hls-1", "ext": "mp4", "protocol": "m3u8_native", "vcodec": "avc1", "acodec": "mp4a", "height": 1080, "tbr": 2000.0, "url": "https://video.twimg.com/pl.m3u8"},
                {"format_id": "http-720", "ext": "mp4", "protocol": "https", "vcodec": "avc1", "acodec": "mp4a", "width": 1280, "height": 720, "tbr": 1500.0, "url": "https://video.twimg.com/v720.mp4"}
            ]
        });
        let (h, dn, items) = parse_ytdlp_single_tweet_json(&single, "https://x.com/shuguoai/status/1991021", "unknown");
        assert_eq!(h, "shuguoai");
        assert_eq!(dn, "Shuguo AI");
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].media_type, "video");
        assert_eq!(items[0].media_url, "https://video.twimg.com/v720.mp4");
        assert_eq!(items[0].date, "2026-12-30");
        assert_eq!(items[0].resolution, "1280×720");

        let multi = json!({
            "_type": "playlist",
            "uploader_id": "NASA",
            "uploader": "NASA",
            "entries": [
                {"id": "555-1", "title": "Clip 1", "upload_date": "20261231", "formats": []},
                {"id": "555-2", "title": "Clip 2", "upload_date": "20261231", "formats": []}
            ]
        });
        let (h2, _, items2) = parse_ytdlp_single_tweet_json(&multi, "https://x.com/NASA/status/555", "NASA");
        assert_eq!(h2, "NASA");
        assert_eq!(items2.len(), 2);
        assert_eq!(items2[0].media_url, "ytdl:https://x.com/NASA/status/555");
        assert!(items2[1].metadata_json.contains("\"playlistItem\":2"));
    }

    #[test]
    fn test_firefox_native_wal_cookie_extraction_and_scoped_copy() {
        let tmp = std::env::temp_dir().join(format!("md_ff_test_{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        let db_path = tmp.join("cookies.sqlite");
        {
            let conn = rusqlite::Connection::open(&db_path).unwrap();
            conn.execute_batch(
                "PRAGMA journal_mode = WAL;
                 CREATE TABLE moz_cookies (
                   host TEXT, path TEXT, isSecure INTEGER, expiry INTEGER,
                   name TEXT, value TEXT, isHttpOnly INTEGER
                 );
                 INSERT INTO moz_cookies VALUES ('.x.com', '/', 1, 2147483647, 'auth_token', 'live_wal_secret', 1);
                 INSERT INTO moz_cookies VALUES ('.x.com', '/', 1, 2147483647, 'ct0', 'live_csrf_tok', 0);",
            )
            .unwrap();
            // Keep connection open while reading to prove live WAL extraction works while Firefox is running!
            let (text, summary) = extract_firefox_cookies_from_db(&db_path, &tmp).unwrap();
            assert!(summary.has_x_auth_token);
            assert!(summary.has_x_ct0);
            assert!(text.contains("#HttpOnly_.x.com\tTRUE\t/\tTRUE\t2147483647\tauth_token\tlive_wal_secret"));
            assert!(text.contains(".x.com\tTRUE\t/\tTRUE\t2147483647\tct0\tlive_csrf_tok"));

            // Also verify ScopedCookieCopy isolates & auto-cleans temp copy
            let master = tmp.join("cookies.runtime.txt");
            fs::write(&master, &text).unwrap();
            let copy_p;
            {
                let guard = ScopedCookieCopy::from_runtime(&master);
                copy_p = guard.path().unwrap().to_path_buf();
                assert!(copy_p.exists());
                assert_ne!(copy_p, master);
            }
            assert!(!copy_p.exists());
            assert!(master.exists());
        }
        let _ = fs::remove_dir_all(&tmp);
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
