use crate::config::AppSettings;
use crate::engines::resolve_engine_path;
use crate::proxy_media::resolve_effective_proxy;
use crate::x_adapter::{apply_ytdlp_cookie_args, diagnose_cookie_stderr};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;
use tokio::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebStreamFormat {
    pub format_id: String,
    pub ext: String,
    pub resolution: String,
    pub fps: Option<f64>,
    pub vcodec: String,
    pub acodec: String,
    pub abr: Option<f64>,
    pub filesize: i64,
    pub kind: String, // "video_only" | "audio_only" | "muxed"
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebPlaylistEntry {
    pub index: usize,
    pub id: String,
    pub title: String,
    pub url: String,
    pub duration_sec: i64,
    pub thumbnail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebInspectResult {
    pub is_playlist: bool,
    pub is_live: bool,
    pub site: String,
    pub id: String,
    pub title: String,
    pub uploader: String,
    pub upload_date: String,
    pub duration_sec: i64,
    pub thumbnail: String,
    pub description: String,
    pub webpage_url: String,
    pub video_formats: Vec<WebStreamFormat>,
    pub audio_formats: Vec<WebStreamFormat>,
    pub subtitles: Vec<String>,
    pub playlist_entries: Vec<WebPlaylistEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebInspectRequest {
    pub url: String,
    pub use_cookies: bool,
    pub referer: Option<String>,
    pub user_agent: Option<String>,
    pub custom_headers: Option<HashMap<String, String>>,
}

/// Unwraps single-entry playlist JSON responses (e.g. X/Twitter single-video tweets or
/// TikTok/Bilibili single posts returned by `yt-dlp -J`) so callers can inspect the entry's
/// `formats`, `thumbnail`, `duration`, and `title` directly instead of seeing empty formats.
pub fn unwrap_single_playlist_entry(mut val: Value) -> Value {
    let is_single_entry_playlist = val.get("_type").and_then(|v| v.as_str()) == Some("playlist")
        && val
            .get("entries")
            .and_then(|v| v.as_array())
            .map(|a| a.len() == 1)
            .unwrap_or(false)
        && val
            .get("formats")
            .and_then(|v| v.as_array())
            .map(|a| a.is_empty())
            .unwrap_or(true);

    if !is_single_entry_playlist {
        return val;
    }

    let parent_extractor_key = val.get("extractor_key").cloned();
    let parent_extractor = val.get("extractor").cloned();
    let parent_uploader = val.get("uploader").or_else(|| val.get("channel")).cloned();
    let parent_webpage_url = val.get("webpage_url").cloned();
    let parent_title = val.get("title").cloned();

    let Some(mut entry) = val
        .get_mut("entries")
        .and_then(|v| v.as_array_mut())
        .and_then(|arr| arr.pop())
    else {
        return val;
    };

    if let Some(obj) = entry.as_object_mut() {
        let missing_or_empty = |obj: &serde_json::Map<String, Value>, key: &str| {
            obj.get(key)
                .and_then(|v| v.as_str())
                .map(|s| s.trim().is_empty())
                .unwrap_or(true)
        };
        if missing_or_empty(obj, "extractor_key") {
            if let Some(v) = parent_extractor_key {
                obj.insert("extractor_key".to_string(), v);
            }
        }
        if missing_or_empty(obj, "extractor") {
            if let Some(v) = parent_extractor {
                obj.insert("extractor".to_string(), v);
            }
        }
        if missing_or_empty(obj, "uploader") && missing_or_empty(obj, "channel") {
            if let Some(v) = parent_uploader {
                obj.insert("uploader".to_string(), v);
            }
        }
        if missing_or_empty(obj, "webpage_url") {
            if let Some(v) = parent_webpage_url {
                obj.insert("webpage_url".to_string(), v);
            }
        }
        if missing_or_empty(obj, "title") {
            if let Some(v) = parent_title {
                obj.insert("title".to_string(), v);
            }
        }
    }

    entry
}

/// Inspects any web media URL, playlist/multi-P collection, or direct `.m3u8` / `.mpd` stream via `yt-dlp`.
/// Note: DRM-encrypted streams are explicitly rejected and unsupported. Supports mid-flight cancellation.
pub async fn inspect_web_stream(
    req: &WebInspectRequest,
    settings: &AppSettings,
    engines_dir: &Path,
    runtime_cookie_path: &Path,
    cancel_rx: Option<tokio::sync::oneshot::Receiver<()>>,
) -> Result<WebInspectResult, String> {
    let url = req.url.trim();
    if url.is_empty() {
        return Err("Please enter a valid video or stream URL".to_string());
    }

    let ytdlp = resolve_engine_path("yt-dlp", &settings.custom_ytdlp_path, engines_dir)
        .ok_or_else(|| "yt-dlp is not installed yet. Open Settings -> Engine Manager to install it with one click.".to_string())?;

    let mut cmd = Command::new(&ytdlp);
    cmd.arg("-J")
        .arg("--flat-playlist")
        .arg("--no-warnings")
        .arg("--skip-download");

    let eff_proxy = resolve_effective_proxy(&settings.proxy_url);
    if !eff_proxy.is_empty() {
        cmd.arg("--proxy").arg(&eff_proxy);
    }
    // Keep isolated temp cookie copy alive across the entire yt-dlp invocation
    let _cookie_guard = if req.use_cookies {
        Some(apply_ytdlp_cookie_args(&mut cmd, settings, runtime_cookie_path))
    } else {
        None
    };
    if let Some(ref r) = req.referer {
        if !r.trim().is_empty() {
            cmd.arg("--referer").arg(r.trim());
        }
    }
    if let Some(ref ua) = req.user_agent {
        if !ua.trim().is_empty() {
            cmd.arg("--user-agent").arg(ua.trim());
        }
    }
    if let Some(ref headers) = req.custom_headers {
        for (k, v) in headers {
            if !k.trim().is_empty() && !v.trim().is_empty() {
                cmd.arg("--add-header").arg(format!("{}:{}", k.trim(), v.trim()));
            }
        }
    }

    cmd.arg(url)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);

    let mut child = cmd.spawn().map_err(|e| format!("Launch yt-dlp failed: {}", e))?;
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

    let status = if let Some(rx) = cancel_rx {
        tokio::select! {
            _ = rx => {
                let _ = child.kill().await;
                stdout_task.abort();
                stderr_task.abort();
                return Err("Inspection canceled by user".to_string());
            }
            res = child.wait() => res.map_err(|e| format!("yt-dlp wait failed: {}", e))?,
        }
    } else {
        child.wait().await.map_err(|e| format!("yt-dlp wait failed: {}", e))?
    };

    let stdout_bytes = stdout_task.await.unwrap_or_default();
    let stderr_bytes = stderr_task.await.unwrap_or_default();
    let stderr = String::from_utf8_lossy(&stderr_bytes).to_string();
    let stderr_lower = stderr.to_lowercase();

    if stderr_lower.contains("drm") {
        return Err("This stream is DRM-protected. MediaDownload does not decrypt or bypass DRM content.".to_string());
    }
    if stderr_lower.contains("sign in to confirm") || stderr_lower.contains("not a bot") {
        return Err(
            "YouTube requested anti-bot verification. Please check 'Attach local cookies' and import cookies.txt (or select Firefox) in Settings -> Browser Cookie Auth."
                .to_string(),
        );
    }
    if let Some(diag) = diagnose_cookie_stderr(&stderr) {
        return Err(diag);
    }
    if !status.success() {
        return Err(format!(
            "Stream inspection failed: {}",
            stderr.lines().take(5).collect::<Vec<_>>().join(" | ")
        ));
    }

    let raw_val: Value = serde_json::from_slice(&stdout_bytes)
        .map_err(|e| format!("Failed to parse yt-dlp metadata JSON: {}", e))?;
    let val = unwrap_single_playlist_entry(raw_val);

    let is_playlist = val.get("_type").and_then(|v| v.as_str()) == Some("playlist")
        && val.get("entries").and_then(|v| v.as_array()).map(|a| a.len() > 1).unwrap_or(false);

    let site = val
        .get("extractor_key")
        .or_else(|| val.get("extractor"))
        .and_then(|v| v.as_str())
        .unwrap_or("Web")
        .to_string();

    let mut playlist_entries = Vec::new();
    if is_playlist {
        if let Some(entries) = val.get("entries").and_then(|v| v.as_array()) {
            for (i, e) in entries.iter().enumerate() {
                let entry_url = e
                    .get("url")
                    .or_else(|| e.get("webpage_url"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let final_url = if entry_url.starts_with("http") {
                    entry_url
                } else if site.to_lowercase().contains("youtube") && !entry_url.is_empty() {
                    format!("https://www.youtube.com/watch?v={}", entry_url)
                } else {
                    entry_url
                };
                playlist_entries.push(WebPlaylistEntry {
                    index: i + 1,
                    id: e.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                    title: e.get("title").and_then(|v| v.as_str()).unwrap_or("Untitled").to_string(),
                    url: final_url,
                    duration_sec: e.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0) as i64,
                    thumbnail: e.get("thumbnail").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                });
            }
        }
    }

    let (video_formats, audio_formats) = val
        .get("formats")
        .and_then(|v| v.as_array())
        .map(|fmts| parse_web_formats(fmts))
        .unwrap_or_default();

    let mut subtitles = Vec::new();
    if let Some(subs) = val.get("subtitles").and_then(|v| v.as_object()) {
        for lang in subs.keys() {
            subtitles.push(lang.clone());
        }
    }

    Ok(WebInspectResult {
        is_playlist,
        is_live: val.get("is_live").and_then(|v| v.as_bool()).unwrap_or(false),
        site,
        id: val.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        title: val.get("title").and_then(|v| v.as_str()).unwrap_or("Untitled Stream").to_string(),
        uploader: val
            .get("uploader")
            .or_else(|| val.get("channel"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        upload_date: val.get("upload_date").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        duration_sec: val.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0) as i64,
        thumbnail: val.get("thumbnail").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        description: val.get("description").and_then(|v| v.as_str()).unwrap_or("").chars().take(600).collect(),
        webpage_url: val
            .get("webpage_url")
            .and_then(|v| v.as_str())
            .unwrap_or(url)
            .to_string(),
        video_formats,
        audio_formats,
        subtitles,
        playlist_entries,
    })
}

/// Parses yt-dlp `formats` JSON array into sorted video and audio tracks, filtering out
/// non-video storyboard image sheets (`mhtml`, `vcodec="images"`, `sb*`).
pub fn parse_web_formats(fmts: &[Value]) -> (Vec<WebStreamFormat>, Vec<WebStreamFormat>) {
    let mut video_scored: Vec<((i64, i64, u8, i64), WebStreamFormat)> = Vec::new();
    let mut audio_scored: Vec<((i64, u8, i64), WebStreamFormat)> = Vec::new();

    for f in fmts {
        let fid = f.get("format_id").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let ext = f.get("ext").and_then(|v| v.as_str()).unwrap_or("mp4").to_lowercase();
        let vcodec = f.get("vcodec").and_then(|v| v.as_str()).unwrap_or("none").to_string();
        let acodec = f.get("acodec").and_then(|v| v.as_str()).unwrap_or("none").to_string();
        let vcodec_lower = vcodec.to_lowercase();
        let fid_lower = fid.to_lowercase();

        // Skip YouTube/site storyboard thumbnail sheets (`mhtml`, `vcodec="images"`, `sb0..sb3`)
        if ext == "mhtml"
            || vcodec_lower == "images"
            || vcodec_lower.starts_with("image")
            || (fid_lower.starts_with("sb") && fid_lower[2..].chars().all(|c| c.is_ascii_digit()))
        {
            continue;
        }

        let height = f.get("height").and_then(|v| v.as_i64()).unwrap_or(0);
        let fps = f.get("fps").and_then(|v| v.as_f64());
        let abr = f.get("abr").and_then(|v| v.as_f64());
        let tbr = f.get("tbr").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let filesize = f
            .get("filesize")
            .or_else(|| f.get("filesize_approx"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0);

        if vcodec_lower == "none" && acodec.to_lowercase() != "none" {
            let kbps = abr.map(|a| format!("{}kbps", a.round() as i64)).unwrap_or_default();
            let codec_rank: u8 = if ext == "m4a" {
                2
            } else if ext == "webm" || ext == "opus" {
                1
            } else {
                0
            };
            let score = ((abr.unwrap_or(tbr) * 10.0).round() as i64, codec_rank, filesize);
            audio_scored.push((
                score,
                WebStreamFormat {
                    format_id: fid,
                    ext: ext.clone(),
                    resolution: "audio".to_string(),
                    fps: None,
                    vcodec,
                    acodec: acodec.clone(),
                    abr,
                    filesize,
                    kind: "audio_only".to_string(),
                    label: format!("{} · {} {} ({})", ext.to_uppercase(), acodec, kbps, format_size(filesize)),
                },
            ));
        } else if vcodec_lower != "none" {
            let res = if height > 0 { format!("{}p", height) } else { "stream".to_string() };
            let fps_str = fps.map(|x| format!("{}fps", x.round() as i64)).unwrap_or_default();
            let kind = if acodec.to_lowercase() == "none" { "video_only" } else { "muxed" };
            let compat_rank: u8 = if ext == "mp4" && vcodec_lower.starts_with("avc") {
                3
            } else if ext == "mp4" {
                2
            } else if ext == "webm" {
                1
            } else {
                0
            };
            let score = (
                height,
                fps.unwrap_or(0.0).round() as i64,
                compat_rank,
                (tbr * 10.0).round() as i64 + (filesize / 1_000_000),
            );
            video_scored.push((
                score,
                WebStreamFormat {
                    format_id: fid,
                    ext: ext.clone(),
                    resolution: res.clone(),
                    fps,
                    vcodec: vcodec.clone(),
                    acodec,
                    abr,
                    filesize,
                    kind: kind.to_string(),
                    label: format!("{} {} · {} · {} ({})", res, fps_str, vcodec, ext.to_uppercase(), format_size(filesize)),
                },
            ));
        }
    }

    video_scored.sort_by(|a, b| b.0.cmp(&a.0));
    audio_scored.sort_by(|a, b| b.0.cmp(&a.0));

    (
        video_scored.into_iter().map(|(_, f)| f).collect(),
        audio_scored.into_iter().map(|(_, f)| f).collect(),
    )
}

fn format_size(bytes: i64) -> String {
    if bytes <= 0 {
        return "~auto".to_string();
    }
    let mb = bytes as f64 / (1024.0 * 1024.0);
    if mb >= 1024.0 {
        format!("{:.2} GB", mb / 1024.0)
    } else {
        format!("{:.1} MB", mb)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_parse_web_formats_filters_storyboards_and_sorts_quality() {
        let fmts = vec![
            json!({"format_id": "sb0", "ext": "mhtml", "vcodec": "images", "acodec": "none", "height": 180}),
            json!({"format_id": "18", "ext": "mp4", "vcodec": "avc1.42001E", "acodec": "mp4a.40.2", "height": 360, "fps": 30.0}),
            json!({"format_id": "137", "ext": "mp4", "vcodec": "avc1.640028", "acodec": "none", "height": 1080, "fps": 60.0}),
            json!({"format_id": "248", "ext": "webm", "vcodec": "vp9", "acodec": "none", "height": 1080, "fps": 60.0}),
            json!({"format_id": "140", "ext": "m4a", "vcodec": "none", "acodec": "mp4a.40.2", "abr": 128.0}),
            json!({"format_id": "251", "ext": "webm", "vcodec": "none", "acodec": "opus", "abr": 160.0}),
        ];
        let (videos, audios) = parse_web_formats(&fmts);
        assert_eq!(videos.len(), 3);
        assert!(!videos.iter().any(|v| v.format_id == "sb0"));
        // 1080p 60fps MP4 H.264 should rank first over VP9 and 360p
        assert_eq!(videos[0].format_id, "137");
        assert_eq!(videos[1].format_id, "248");
        assert_eq!(videos[2].format_id, "18");
        // Highest bitrate audio first
        assert_eq!(audios.len(), 2);
        assert_eq!(audios[0].format_id, "251");
    }

    #[test]
    fn test_unwrap_single_playlist_entry() {
        let raw = json!({
            "_type": "playlist",
            "extractor_key": "Twitter",
            "uploader": "demo_user",
            "webpage_url": "https://x.com/demo_user/status/1234567890",
            "entries": [
                {
                    "id": "1234567890",
                    "title": "Single tweet video",
                    "duration": 42.0,
                    "thumbnail": "https://pbs.twimg.com/thumb.jpg",
                    "formats": [
                        {"format_id": "http-2176", "ext": "mp4", "vcodec": "avc1", "acodec": "mp4a", "height": 720}
                    ]
                }
            ]
        });
        let unwrapped = unwrap_single_playlist_entry(raw);
        assert_eq!(unwrapped.get("id").and_then(|v| v.as_str()), Some("1234567890"));
        assert_eq!(unwrapped.get("extractor_key").and_then(|v| v.as_str()), Some("Twitter"));
        assert_eq!(unwrapped.get("uploader").and_then(|v| v.as_str()), Some("demo_user"));
        assert_eq!(
            unwrapped.get("formats").and_then(|v| v.as_array()).map(|a| a.len()),
            Some(1)
        );
    }
}
