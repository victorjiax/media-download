use crate::config::TgProxySite;
use crate::engines::resolve_engine_path;
use crate::proxy_media::build_http_client;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{oneshot, Mutex};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GuestPreviewResult {
    pub supported: bool,
    pub reason: String,
    pub title: String,
    pub direct_video_url: Option<String>,
    pub thumbnail_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GuestMediaItem {
    pub id: String,
    pub channel: String,
    pub message_id: String,
    pub media_type: String, // "video" | "photo"
    pub title: String,
    pub media_url: String,
    pub thumbnail_url: String,
    pub ext: String,
    pub source_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GuestFailure {
    pub input: String,
    pub channel: String,
    pub message_id: String,
    pub reason: String,
    pub is_private: bool,
    pub suggest_proxy_sites: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GuestInspectResult {
    pub items: Vec<GuestMediaItem>,
    pub failures: Vec<GuestFailure>,
}

struct RunningSidecar {
    child: Child,
    stdin: ChildStdin,
}

/// Manages the persistent Go `tg-engine` MTProto sidecar over NDJSON stdin/stdout.
pub struct TgSidecar {
    process: Arc<Mutex<Option<RunningSidecar>>>,
    pending: Arc<Mutex<HashMap<String, oneshot::Sender<Result<Value, String>>>>>,
}

impl TgSidecar {
    pub fn new() -> Self {
        Self {
            process: Arc::new(Mutex::new(None)),
            pending: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Cleanly terminates any running `tg-engine` process (called on application exit).
    pub async fn shutdown(&self) {
        let mut guard = self.process.lock().await;
        if let Some(mut running) = guard.take() {
            let _ = running.stdin.shutdown().await;
            let _ = running.child.kill().await;
        }
    }

    async fn ensure_started(&self, app: &AppHandle, engines_dir: &Path) -> Result<(), String> {
        let mut guard = self.process.lock().await;
        if let Some(ref mut running) = *guard {
            match running.child.try_wait() {
                Ok(None) => return Ok(()),
                _ => {
                    *guard = None;
                }
            }
        }

        let bin = resolve_engine_path("tg-engine", "", engines_dir)
            .ok_or_else(|| "Telegram sidecar binary (tg-engine) was not found.".to_string())?;

        let mut cmd = Command::new(&bin);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        cmd.creation_flags(0x08000000);

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Failed to spawn tg-engine sidecar: {}", e))?;

        let stdin = child.stdin.take().ok_or("tg-engine stdin unavailable")?;
        let stdout = child.stdout.take().ok_or("tg-engine stdout unavailable")?;
        let stderr = child.stderr.take();

        if let Some(err_stream) = stderr {
            let app_err = app.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(err_stream).lines();
                while let Ok(Some(line)) = reader.next_line().await {
                    let trimmed = line.trim();
                    if !trimmed.is_empty() {
                        let _ = app_err.emit("tg:stderr", trimmed.to_string());
                    }
                }
            });
        }

        let pending_map = Arc::clone(&self.pending);
        let process_ref = Arc::clone(&self.process);
        let app_clone = app.clone();

        tokio::spawn(async move {
            let mut reader = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                let Ok(val) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                if let Some(ev) = val.get("event").and_then(|v| v.as_str()) {
                    let data = val.get("data").cloned().unwrap_or(Value::Null);
                    let _ = app_clone.emit(&format!("tg:{}", ev), data);
                    continue;
                }
                if let Some(id) = val.get("id").and_then(|v| v.as_str()) {
                    let tx = pending_map.lock().await.remove(id);
                    if let Some(tx) = tx {
                        let ok = val.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
                        if ok {
                            let _ = tx.send(Ok(val.get("data").cloned().unwrap_or(Value::Null)));
                        } else {
                            let err = val
                                .get("error")
                                .and_then(|v| v.as_str())
                                .unwrap_or("Unknown tg-engine error")
                                .to_string();
                            let _ = tx.send(Err(err));
                        }
                    }
                }
            }
            *process_ref.lock().await = None;
            let mut map = pending_map.lock().await;
            for (_, tx) in map.drain() {
                let _ = tx.send(Err("tg-engine process exited unexpectedly".to_string()));
            }
        });

        *guard = Some(RunningSidecar { child, stdin });
        Ok(())
    }

    pub async fn call(
        &self,
        app: &AppHandle,
        engines_dir: &Path,
        method: &str,
        params: Value,
    ) -> Result<Value, String> {
        self.ensure_started(app, engines_dir).await?;
        let req_id = Uuid::new_v4().to_string();
        let (tx, rx) = oneshot::channel();
        self.pending.lock().await.insert(req_id.clone(), tx);

        let payload = json!({
            "id": req_id,
            "method": method,
            "params": params,
        });
        let mut line = serde_json::to_string(&payload).map_err(|e| e.to_string())?;
        line.push('\n');

        {
            let mut guard = self.process.lock().await;
            let Some(ref mut proc_handle) = *guard else {
                self.pending.lock().await.remove(&req_id);
                return Err("tg-engine is not running".to_string());
            };
            if let Err(e) = proc_handle.stdin.write_all(line.as_bytes()).await {
                *guard = None;
                self.pending.lock().await.remove(&req_id);
                return Err(format!("Write to tg-engine failed: {}", e));
            }
            let _ = proc_handle.stdin.flush().await;
        }

        rx.await.map_err(|_| "tg-engine RPC channel closed".to_string())?
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ParsedGuestTarget {
    PrivateLink,
    PublicChannelFeed(String),
    PublicPosts { channel: String, ids: Vec<i64> },
    Invalid(String),
}

fn parse_guest_input(raw: &str) -> ParsedGuestTarget {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return ParsedGuestTarget::Invalid("Empty link".to_string());
    }
    if trimmed.starts_with('@') {
        let ch = trimmed.trim_start_matches('@').split(['/', '?', '#']).next().unwrap_or("").trim();
        if !ch.is_empty() {
            return ParsedGuestTarget::PublicChannelFeed(ch.to_string());
        }
    }
    let normalized = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else if trimmed.starts_with("t.me/") || trimmed.starts_with("telegram.me/") || trimmed.starts_with("telegram.dog/") {
        format!("https://{}", trimmed)
    } else {
        // Treat bare channel username like "durov" as public channel feed
        if trimmed.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && trimmed.len() >= 3 {
            return ParsedGuestTarget::PublicChannelFeed(trimmed.to_string());
        }
        format!("https://{}", trimmed)
    };

    let Ok(parsed) = url::Url::parse(&normalized) else {
        return ParsedGuestTarget::Invalid(format!("Invalid Telegram URL: {}", trimmed));
    };
    let host = parsed.host_str().unwrap_or("").to_lowercase();
    if !(host == "t.me" || host == "telegram.me" || host == "telegram.dog" || host.ends_with(".t.me")) {
        return ParsedGuestTarget::Invalid("Not a Telegram (t.me) link".to_string());
    }

    let mut segs: Vec<&str> = parsed
        .path()
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();
    if segs.is_empty() {
        return ParsedGuestTarget::Invalid("Missing Telegram channel or post path".to_string());
    }
    if segs[0] == "s" {
        segs.remove(0);
    }
    if segs.is_empty() {
        return ParsedGuestTarget::Invalid("Missing Telegram channel name".to_string());
    }
    if segs[0] == "c" || segs[0].starts_with('+') || segs[0] == "joinchat" {
        return ParsedGuestTarget::PrivateLink;
    }

    let channel = segs[0].to_string();
    if segs.len() == 1 {
        return ParsedGuestTarget::PublicChannelFeed(channel);
    }

    // Last segment is either a single message ID (`123`) or a range (`100-105`)
    let id_seg = *segs.last().unwrap();
    if let Some((a, b)) = id_seg.split_once('-') {
        if let (Ok(start), Ok(end)) = (a.parse::<i64>(), b.parse::<i64>()) {
            if start > 0 && end >= start && (end - start) <= 30 {
                return ParsedGuestTarget::PublicPosts {
                    channel,
                    ids: (start..=end).collect(),
                };
            }
            return ParsedGuestTarget::Invalid("Guest mode supports ID ranges up to 30 posts at once".to_string());
        }
    }
    if let Ok(id) = id_seg.parse::<i64>() {
        if id > 0 {
            return ParsedGuestTarget::PublicPosts {
                channel,
                ids: vec![id],
            };
        }
    }
    ParsedGuestTarget::PublicChannelFeed(channel)
}

fn unescape_html(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
}

/// Extracts all photos, album images, and previewable videos from Telegram public HTML (`?embed=1` or `/s/<channel>`).
pub fn extract_guest_media_from_html(
    html: &str,
    channel: &str,
    default_msg_id: &str,
) -> (Vec<GuestMediaItem>, bool) {
    let mut items = Vec::new();
    let mut seen_urls = HashSet::new();

    let too_big = html.contains("Media is too big")
        || html.contains("tgme_widget_message_video_player") && !html.contains("<video");

    let video_re = Regex::new(r#"<(?:video|source)[^>]+src=["']([^"']+)["']"#).unwrap();
    let photo_re = Regex::new(r#"tgme_widget_message_photo_wrap[^>]+style=["'][^"']*background-image\s*:\s*url\(\s*['"]?([^'")\s]+)['"]?\s*\)"#).unwrap();
    let video_thumb_re = Regex::new(r#"tgme_widget_message_(?:video|roundvideo)_thumb[^>]+style=["'][^"']*background-image\s*:\s*url\(\s*['"]?([^'")\s]+)['"]?\s*\)"#).unwrap();
    let text_re = Regex::new(r#"<div class="tgme_widget_message_text[^"]*"[^>]*>([\s\S]*?)</div>"#).unwrap();
    let tag_re = Regex::new(r"<[^>]+>").unwrap();
    let post_id_re = Regex::new(r#"data-post="[^"/]+/(\d+)""#).unwrap();

    // Split by message blocks if scraping a `/s/<channel>` multi-post feed
    let blocks: Vec<&str> = if html.contains("tgme_widget_message_wrap") {
        html.split("tgme_widget_message_wrap").skip(1).collect()
    } else {
        vec![html]
    };

    for block in blocks {
        let msg_id = post_id_re
            .captures(block)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str().to_string())
            .unwrap_or_else(|| default_msg_id.to_string());

        let caption = text_re
            .captures(block)
            .and_then(|c| c.get(1))
            .map(|m| {
                let plain = tag_re.replace_all(m.as_str(), " ");
                unescape_html(plain.trim())
            })
            .unwrap_or_default();
        let short_title = if caption.is_empty() {
            format!("@{} #{}", channel, msg_id)
        } else {
            caption.chars().take(80).collect()
        };

        let first_video_thumb = video_thumb_re
            .captures(block)
            .and_then(|c| c.get(1))
            .map(|m| unescape_html(m.as_str()))
            .unwrap_or_default();

        let mut idx = 0usize;
        for cap in video_re.captures_iter(block) {
            let vurl = unescape_html(&cap[1]);
            if vurl.starts_with("http") && seen_urls.insert(vurl.clone()) {
                idx += 1;
                items.push(GuestMediaItem {
                    id: format!("{}_{}_v{}", channel, msg_id, idx),
                    channel: channel.to_string(),
                    message_id: msg_id.clone(),
                    media_type: "video".to_string(),
                    title: short_title.clone(),
                    media_url: vurl,
                    thumbnail_url: first_video_thumb.clone(),
                    ext: "mp4".to_string(),
                    source_url: format!("https://t.me/{}/{}", channel, msg_id),
                });
            }
        }

        for cap in photo_re.captures_iter(block) {
            let purl = unescape_html(&cap[1]);
            if purl.starts_with("http") && seen_urls.insert(purl.clone()) {
                idx += 1;
                items.push(GuestMediaItem {
                    id: format!("{}_{}_p{}", channel, msg_id, idx),
                    channel: channel.to_string(),
                    message_id: msg_id.clone(),
                    media_type: "photo".to_string(),
                    title: short_title.clone(),
                    media_url: purl.clone(),
                    thumbnail_url: purl,
                    ext: "jpg".to_string(),
                    source_url: format!("https://t.me/{}/{}", channel, msg_id),
                });
            }
        }
    }

    let is_too_big = too_big && items.is_empty();
    (items, is_too_big)
}

fn render_mirror_url(template: &str, channel: &str, msg_id: Option<&str>) -> String {
    let raw_post = match msg_id {
        Some(id) if !id.is_empty() => format!("https://t.me/{}/{}", channel, id),
        _ => format!("https://t.me/s/{}", channel),
    };
    if template.contains("{channel}") || template.contains("{id}") || template.contains("{url}") {
        template
            .replace("{channel}", channel)
            .replace("{id}", msg_id.unwrap_or(""))
            .replace("{url}", &url::form_urlencoded::byte_serialize(raw_post.as_bytes()).collect::<String>())
    } else {
        // Treat plain base URL like `https://my-tme.workers.dev` as a `t.me` reverse proxy
        let base = template.trim_end_matches('/');
        match msg_id {
            Some(id) if !id.is_empty() => format!("{}/{}/{}?embed=1", base, channel, id),
            _ => format!("{}/s/{}", base, channel),
        }
    }
}

/// Zero-login, zero-API Telegram guest inspector:
/// - Supports public post links (`t.me/ch/123`), ID ranges (`t.me/ch/100-105`), and public channels (`@ch` / `t.me/s/ch`).
/// - Extracts photos, albums, and previewable videos.
/// - Automatically falls back to user-configured `mirror` proxy sites when direct `t.me` fails.
/// - Flags failures with `suggest_proxy_sites = true` when external proxy/parser sites can help.
pub async fn inspect_guest_telegram_inputs(
    inputs: &[String],
    proxy_url: &str,
    guest_proxies: &[TgProxySite],
) -> Result<GuestInspectResult, String> {
    let client = build_http_client(proxy_url)?;
    let mirror_sites: Vec<&TgProxySite> = guest_proxies
        .iter()
        .filter(|s| s.enabled && s.kind == "mirror" && !s.url_template.trim().is_empty())
        .collect();

    let mut all_items = Vec::new();
    let mut failures = Vec::new();

    for raw in inputs {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        match parse_guest_input(trimmed) {
            ParsedGuestTarget::PrivateLink => {
                failures.push(GuestFailure {
                    input: trimmed.to_string(),
                    channel: String::new(),
                    message_id: String::new(),
                    reason: "私有群/邀请链接（/c/ 或 /+）受 Telegram 服务端权限保护，必须登录 MTProto 后才能下载。".to_string(),
                    is_private: true,
                    suggest_proxy_sites: false,
                });
            }
            ParsedGuestTarget::Invalid(msg) => {
                failures.push(GuestFailure {
                    input: trimmed.to_string(),
                    channel: String::new(),
                    message_id: String::new(),
                    reason: msg,
                    is_private: false,
                    suggest_proxy_sites: true,
                });
            }
            ParsedGuestTarget::PublicChannelFeed(channel) => {
                let mut candidate_urls = vec![format!("https://t.me/s/{}", channel)];
                for m in &mirror_sites {
                    let u = render_mirror_url(&m.url_template, &channel, None);
                    if !candidate_urls.contains(&u) {
                        candidate_urls.push(u);
                    }
                }
                let mut found = false;
                let mut last_err = String::new();
                for url in candidate_urls {
                    match client.get(&url).send().await {
                        Ok(resp) if resp.status().is_success() => {
                            if let Ok(html) = resp.text().await {
                                let (mut items, _) = extract_guest_media_from_html(&html, &channel, "feed");
                                if !items.is_empty() {
                                    // Newest posts first
                                    items.reverse();
                                    all_items.append(&mut items);
                                    found = true;
                                    break;
                                }
                                last_err = "该公开频道网页预览未返回图片或可预览视频（可能为私有频道或仅含 >20MB 大视频）".to_string();
                            }
                        }
                        Ok(resp) => {
                            last_err = format!("HTTP {}", resp.status());
                        }
                        Err(e) => {
                            last_err = format!("网络请求失败：{}", e);
                        }
                    }
                }
                if !found {
                    failures.push(GuestFailure {
                        input: trimmed.to_string(),
                        channel,
                        message_id: String::new(),
                        reason: last_err,
                        is_private: false,
                        suggest_proxy_sites: true,
                    });
                }
            }
            ParsedGuestTarget::PublicPosts { channel, ids } => {
                for id in ids {
                    let id_str = id.to_string();
                    let mut candidate_urls = vec![
                        format!("https://t.me/{}/{}?embed=1", channel, id),
                        format!("https://t.me/s/{}/{}", channel, id),
                    ];
                    for m in &mirror_sites {
                        let u = render_mirror_url(&m.url_template, &channel, Some(&id_str));
                        if !candidate_urls.contains(&u) {
                            candidate_urls.push(u);
                        }
                    }

                    let mut found = false;
                    let mut too_big_hit = false;
                    let mut last_err = String::new();

                    for url in candidate_urls {
                        match client.get(&url).send().await {
                            Ok(resp) if resp.status().is_success() => {
                                if let Ok(html) = resp.text().await {
                                    let (mut items, too_big) = extract_guest_media_from_html(&html, &channel, &id_str);
                                    if !items.is_empty() {
                                        all_items.append(&mut items);
                                        found = true;
                                        break;
                                    }
                                    if too_big {
                                        too_big_hit = true;
                                    }
                                }
                            }
                            Ok(resp) => last_err = format!("HTTP {}", resp.status()),
                            Err(e) => last_err = format!("网络请求失败：{}", e),
                        }
                    }

                    if !found {
                        let reason = if too_big_hit {
                            "该视频超过 Telegram 免登网页预览上限（约 20MB）。可尝试下方免登录备选解析网站，或登录 MTProto 下载完整原画大视频。".to_string()
                        } else if !last_err.is_empty() {
                            format!("免登直连未获取到媒体（{}）。可尝试下方免登录代理/解析网站或检查代理设置。", last_err)
                        } else {
                            "未在公开网页预览中发现可直连媒体（可能为超大视频、文字消息或受限频道）。可尝试下方备选解析网站。".to_string()
                        };
                        failures.push(GuestFailure {
                            input: format!("https://t.me/{}/{}", channel, id),
                            channel: channel.clone(),
                            message_id: id_str,
                            reason,
                            is_private: false,
                            suggest_proxy_sites: true,
                        });
                    }
                }
            }
        }
    }

    Ok(GuestInspectResult {
        items: all_items,
        failures,
    })
}

/// Legacy single-link compatibility wrapper.
pub async fn inspect_guest_telegram_link(raw_url: &str, proxy_url: &str) -> Result<GuestPreviewResult, String> {
    let res = inspect_guest_telegram_inputs(&[raw_url.to_string()], proxy_url, &[]).await?;
    if let Some(first) = res.items.first() {
        Ok(GuestPreviewResult {
            supported: true,
            reason: "Public preview media found (no login required).".to_string(),
            title: first.title.clone(),
            direct_video_url: Some(first.media_url.clone()),
            thumbnail_url: if first.thumbnail_url.is_empty() {
                None
            } else {
                Some(first.thumbnail_url.clone())
            },
        })
    } else {
        let reason = res
            .failures
            .first()
            .map(|f| f.reason.clone())
            .unwrap_or_else(|| "No direct public media found.".to_string());
        Ok(GuestPreviewResult {
            supported: false,
            reason,
            title: String::new(),
            direct_video_url: None,
            thumbnail_url: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_guest_input_parser() {
        assert_eq!(parse_guest_input("https://t.me/c/1984220194/512"), ParsedGuestTarget::PrivateLink);
        assert_eq!(
            parse_guest_input("@durov"),
            ParsedGuestTarget::PublicChannelFeed("durov".to_string())
        );
        assert_eq!(
            parse_guest_input("https://t.me/s/telegram/100-102"),
            ParsedGuestTarget::PublicPosts {
                channel: "telegram".to_string(),
                ids: vec![100, 101, 102]
            }
        );
    }

    #[test]
    fn test_guest_html_photo_and_video_extraction() {
        let html = r#"
        <div class="tgme_widget_message_wrap">
          <div class="tgme_widget_message" data-post="demo/42">
            <a class="tgme_widget_message_photo_wrap" style="background-image:url('https://cdn4.telesco.pe/file/photo1.jpg')"></a>
            <i class="tgme_widget_message_video_thumb" style="background-image:url('https://cdn4.telesco.pe/file/thumb1.jpg')"></i>
            <video src="https://cdn4.telesco.pe/file/clip.mp4"></video>
            <div class="tgme_widget_message_text">Hello <b>World</b></div>
          </div>
        </div>"#;
        let (items, too_big) = extract_guest_media_from_html(html, "demo", "42");
        assert!(!too_big);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].media_type, "video");
        assert_eq!(items[0].media_url, "https://cdn4.telesco.pe/file/clip.mp4");
        assert_eq!(items[0].thumbnail_url, "https://cdn4.telesco.pe/file/thumb1.jpg");
        assert_eq!(items[1].media_type, "photo");
        assert_eq!(items[1].media_url, "https://cdn4.telesco.pe/file/photo1.jpg");

        let html_unquoted = r#"
        <div class="tgme_widget_message_wrap">
          <div class="tgme_widget_message" data-post="demo/43">
            <a class="tgme_widget_message_photo_wrap" style='background-image: url("https://cdn4.telesco.pe/file/photo2.jpg")'></a>
            <a class="tgme_widget_message_photo_wrap" style="background-image:url(https://cdn4.telesco.pe/file/photo3.jpg)"></a>
          </div>
        </div>"#;
        let (items2, _) = extract_guest_media_from_html(html_unquoted, "demo", "43");
        assert_eq!(items2.len(), 2);
        assert_eq!(items2[0].media_url, "https://cdn4.telesco.pe/file/photo2.jpg");
        assert_eq!(items2[1].media_url, "https://cdn4.telesco.pe/file/photo3.jpg");
    }
}
