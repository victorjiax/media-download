use arboard::Clipboard;
use regex::Regex;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedUrlEvent {
    pub url: String,
    pub platform: String, // "X" | "TG" | "WEB"
}

fn web_url_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r"(?i)(youtube\.com/(watch|playlist|shorts|live)|youtu\.be/|bilibili\.com/video|b23\.tv/|tiktok\.com/|douyin\.com/|v\.douyin\.com/|instagram\.com/(p|reel)/|twitch\.tv/|vimeo\.com/|reddit\.com/|xiaohongshu\.com/|xhslink\.com/|weibo\.com/|threads\.net/|\.m3u8(\?|$)|\.mpd(\?|$))",
        )
        .expect("valid clipboard regex")
    })
}

/// Classifies a clipboard string into a supported MediaDownload platform URL, if any.
pub fn classify_supported_url(text: &str) -> Option<DetectedUrlEvent> {
    let trimmed = text.trim();
    if trimmed.len() > 2048 || trimmed.contains('\n') || trimmed.contains(' ') {
        return None;
    }
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return None;
    }

    let lower = trimmed.to_lowercase();
    if lower.contains("://x.com/")
        || lower.contains("://www.x.com/")
        || lower.contains("://mobile.x.com/")
        || lower.contains("://twitter.com/")
        || lower.contains("://www.twitter.com/")
        || lower.contains("://mobile.twitter.com/")
        || lower.contains("://fxtwitter.com/")
        || lower.contains("://vxtwitter.com/")
        || lower.contains("://fixupx.com/")
    {
        return Some(DetectedUrlEvent {
            url: trimmed.to_string(),
            platform: "X".to_string(),
        });
    }
    if lower.contains("://t.me/") || lower.contains("://telegram.me/") || lower.contains("://telegram.dog/") {
        return Some(DetectedUrlEvent {
            url: trimmed.to_string(),
            platform: "TG".to_string(),
        });
    }

    if web_url_regex().is_match(trimmed) {
        return Some(DetectedUrlEvent {
            url: trimmed.to_string(),
            platform: "WEB".to_string(),
        });
    }

    None
}

/// Spawns a lightweight background watcher polling the system clipboard every 900ms when enabled.
pub fn spawn_clipboard_watcher(app: AppHandle, enabled: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        // Seed baseline with whatever is already on the clipboard at app startup so old URLs don't pop up
        let mut last_seen = Clipboard::new()
            .ok()
            .and_then(|mut cb| cb.get_text().ok())
            .map(|t| t.trim().to_string())
            .unwrap_or_default();
        loop {
            std::thread::sleep(Duration::from_millis(900));
            if !enabled.load(Ordering::Relaxed) {
                continue;
            }
            let Ok(mut cb) = Clipboard::new() else {
                continue;
            };
            let Ok(text) = cb.get_text() else {
                continue;
            };
            let trimmed = text.trim().to_string();
            if trimmed.is_empty() || trimmed == last_seen {
                continue;
            }
            last_seen = trimmed.clone();
            if let Some(ev) = classify_supported_url(&trimmed) {
                let _ = app.emit("clipboard:url_detected", ev);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_classify_urls() {
        assert_eq!(classify_supported_url("https://x.com/NASA/status/123").unwrap().platform, "X");
        assert_eq!(classify_supported_url("https://fxtwitter.com/shuguoai/status/456").unwrap().platform, "X");
        assert_eq!(classify_supported_url("https://mobile.x.com/shuguoai").unwrap().platform, "X");
        assert_eq!(classify_supported_url("https://t.me/c/1984220194/512").unwrap().platform, "TG");
        assert_eq!(classify_supported_url("https://cdn.example.com/live/index.m3u8?token=1").unwrap().platform, "WEB");
        assert_eq!(classify_supported_url("https://www.youtube.com/shorts/abc123").unwrap().platform, "WEB");
        assert_eq!(classify_supported_url("https://v.douyin.com/iAbCdEf/").unwrap().platform, "WEB");
        assert!(classify_supported_url("just some plain text").is_none());
    }
}
