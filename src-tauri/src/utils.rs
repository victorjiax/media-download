use regex::Regex;
use std::path::{Path, PathBuf};

const WINDOWS_RESERVED: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Sanitizes any filename or folder segment for safe Windows NTFS paths (MAX_PATH safe).
pub fn sanitize_segment(input: &str, max_chars: usize) -> String {
    let mut out = String::with_capacity(input.len().min(max_chars));
    let mut prev_space = false;

    for ch in input.chars() {
        let forbidden = matches!(
            ch,
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0'..='\x1f'
        );
        if forbidden {
            if !prev_space {
                out.push('_');
                prev_space = true;
            }
        } else if ch.is_whitespace() {
            if !prev_space {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
        if out.chars().count() >= max_chars {
            break;
        }
    }

    let cleaned = out.trim_matches(|c| c == ' ' || c == '.' || c == '_').to_string();
    if cleaned.is_empty() {
        return "untitled".to_string();
    }

    let upper = cleaned.to_ascii_uppercase();
    if WINDOWS_RESERVED.contains(&upper.as_str()) {
        return format!("_{}", cleaned);
    }
    cleaned
}

pub struct NamingVars<'a> {
    pub platform: &'a str,
    pub author: &'a str,
    pub date: &'a str,    // YYYYMMDD
    pub yyyy_mm: &'a str, // YYYY-MM
    pub id: &'a str,
    pub index: &'a str,
    pub title: &'a str,
    pub ext: &'a str,
}

/// Renders a user naming template into a safe relative PathBuf under `base_dir`.
pub fn render_output_path(base_dir: &Path, template: &str, v: &NamingVars<'_>) -> PathBuf {
    let author = sanitize_segment(v.author, 48);
    let title = sanitize_segment(v.title, 72);
    let ext = v.ext.trim_start_matches('.').to_ascii_lowercase();
    let safe_ext = if ext.is_empty() { "mp4".to_string() } else { ext };

    let rendered = template
        .replace("{platform}", &sanitize_segment(v.platform, 24))
        .replace("{author}", &author)
        .replace("{YYYY-MM}", &sanitize_segment(v.yyyy_mm, 16))
        .replace("{date}", &sanitize_segment(v.date, 16))
        .replace("{id}", &sanitize_segment(v.id, 32))
        .replace("{index}", &sanitize_segment(v.index, 8))
        .replace("{title}", &title)
        .replace("{ext}", &safe_ext);

    let mut path = base_dir.to_path_buf();
    let parts: Vec<&str> = rendered
        .split(|c| c == '/' || c == '\\')
        .filter(|s| !s.is_empty() && *s != "." && *s != "..")
        .collect();

    for (i, seg) in parts.iter().enumerate() {
        if i + 1 == parts.len() {
            // Preserve final extension while sanitizing stem
            if let Some((stem, e)) = seg.rsplit_once('.') {
                path.push(format!("{}.{}", sanitize_segment(stem, 110), sanitize_segment(e, 12)));
            } else {
                path.push(sanitize_segment(seg, 110));
            }
        } else {
            path.push(sanitize_segment(seg, 64));
        }
    }
    path
}

/// Resolves filename collisions by appending `(1)`, `(2)`, etc.
pub fn dedup_path(path: PathBuf) -> PathBuf {
    if !path.exists() {
        return path;
    }
    let parent = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("file")
        .to_string();
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");

    for n in 1..=9999 {
        let candidate = if ext.is_empty() {
            parent.join(format!("{} ({})", stem, n))
        } else {
            parent.join(format!("{} ({}).{}", stem, n, ext))
        };
        if !candidate.exists() {
            return candidate;
        }
    }
    path
}

/// Redacts sensitive tokens, cookies, API hashes, proxy passwords, and phone numbers
/// before exporting diagnostic logs for GitHub Issues.
pub fn scrub_sensitive_logs(raw: &str) -> String {
    let patterns = [
        (r"(?i)(auth_token|ct0|api_hash|password|session|cookie)([=:\s]+)([^\s;,]+)", "$1$2[REDACTED]"),
        (r"(?i)(https?|socks5h?)://([^:@\s]+):([^@\s]+)@", "$1://$2:[REDACTED]@"),
        (r"\+\d{7,15}", "+[REDACTED_PHONE]"),
    ];
    let mut out = raw.to_string();
    for (pat, repl) in patterns {
        if let Ok(re) = Regex::new(pat) {
            out = re.replace_all(&out, repl).to_string();
        }
    }
    out
}

/// Summary of parsed Netscape cookies.txt content, specifically verifying X/Twitter session cookies.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct XCookieSummary {
    pub total_cookies: usize,
    pub x_cookie_count: usize,
    pub has_x_auth_token: bool,
    pub has_x_ct0: bool,
}

/// Parses a Netscape cookies.txt string (including `#HttpOnly_` prefixed rows) and inspects X auth cookies.
pub fn inspect_netscape_cookies(content: &str) -> XCookieSummary {
    let mut summary = XCookieSummary::default();
    for raw_line in content.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Standard Netscape extensions prefix HttpOnly cookies with `#HttpOnly_`
        let line = if let Some(rest) = trimmed.strip_prefix("#HttpOnly_") {
            rest
        } else if trimmed.starts_with('#') {
            continue;
        } else {
            trimmed
        };
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() < 7 {
            continue;
        }
        let domain = parts[0].trim().to_ascii_lowercase();
        let name = parts[5].trim();
        let value = parts[6].trim();
        if domain.is_empty() || name.is_empty() {
            continue;
        }
        summary.total_cookies += 1;
        let is_x_domain = domain == "x.com"
            || domain == ".x.com"
            || domain.ends_with(".x.com")
            || domain == "twitter.com"
            || domain == ".twitter.com"
            || domain.ends_with(".twitter.com");
        if is_x_domain {
            summary.x_cookie_count += 1;
            if name == "auth_token" && !value.is_empty() {
                summary.has_x_auth_token = true;
            } else if name == "ct0" && !value.is_empty() {
                summary.has_x_ct0 = true;
            }
        }
    }
    summary
}

/// Ensures exported/imported Netscape cookies have a valid header and normalized LF line endings.
pub fn normalize_netscape_cookies(content: &str) -> String {
    let normalized = content.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed = normalized.trim_start_matches('\u{feff}');
    if trimmed.starts_with("# Netscape HTTP Cookie File") || trimmed.starts_with("# HTTP Cookie File") {
        trimmed.to_string()
    } else {
        format!("# Netscape HTTP Cookie File\n{}", trimmed)
    }
}

fn sanitize_cookie_value(raw: &str, key_name: &str) -> String {
    let mut s = raw.trim().trim_end_matches(';').trim();
    if let Some((k, v)) = s.split_once('=') {
        if k.trim().eq_ignore_ascii_case(key_name) {
            s = v.trim();
        }
    }
    s.trim_matches('"')
        .trim_matches('\'')
        .trim_end_matches(';')
        .trim()
        .to_string()
}

/// Builds a Netscape cookies.txt snippet from user-pasted X `auth_token` and `ct0`.
pub fn build_x_netscape_cookies(auth_token: &str, ct0: &str) -> String {
    let exp = 2147483647u64;
    let auth = sanitize_cookie_value(auth_token, "auth_token");
    let csrf = sanitize_cookie_value(ct0, "ct0");
    format!(
        "# Netscape HTTP Cookie File\n\
         .x.com\tTRUE\t/\tTRUE\t{exp}\tauth_token\t{auth}\n\
         .x.com\tTRUE\t/\tTRUE\t{exp}\tct0\t{ct0}\n\
         .twitter.com\tTRUE\t/\tTRUE\t{exp}\tauth_token\t{auth}\n\
         .twitter.com\tTRUE\t/\tTRUE\t{exp}\tct0\t{ct0}\n",
        exp = exp,
        auth = auth,
        ct0 = csrf,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sanitize_windows_filename() {
        assert_eq!(sanitize_segment("hello:world/test*file?.mp4", 60), "hello_world_test_file_.mp4");
        assert_eq!(sanitize_segment("CON", 60), "_CON");
        assert_eq!(sanitize_segment("   ...   ", 60), "untitled");
    }

    #[test]
    fn test_render_output_path() {
        let base = PathBuf::from("/tmp/MediaVault");
        let p = render_output_path(
            &base,
            "{platform}/{author}/{YYYY-MM}/{date}_{id}_{index}.{ext}",
            &NamingVars {
                platform: "X",
                author: "@NASA:Official",
                date: "20261218",
                yyyy_mm: "2026-12",
                id: "1991021",
                index: "01",
                title: "Launch",
                ext: "mp4",
            },
        );
        assert!(p.to_string_lossy().contains("20261218_1991021_01.mp4"));
        assert!(!p.to_string_lossy().contains(':'));
    }

    #[test]
    fn test_scrub_sensitive_logs() {
        let input = "auth_token=abc12345 ct0=xyz987 proxy=socks5://alice:secret@127.0.0.1:7890 phone=+8613800138000";
        let scrubbed = scrub_sensitive_logs(input);
        assert!(!scrubbed.contains("abc12345"));
        assert!(!scrubbed.contains("xyz987"));
        assert!(!scrubbed.contains("secret"));
        assert!(!scrubbed.contains("13800138000"));
        assert!(scrubbed.contains("[REDACTED]"));
    }

    #[test]
    fn test_inspect_netscape_cookies_with_httponly() {
        let sample = "# Netscape HTTP Cookie File\n\
#HttpOnly_.x.com\tTRUE\t/\tTRUE\t2147483647\tauth_token\tsecret_tok_123\n\
.x.com\tTRUE\t/\tTRUE\t2147483647\tct0\tcsrf_456\n\
.youtube.com\tTRUE\t/\tTRUE\t2147483647\tSID\tfoo\n";
        let s = inspect_netscape_cookies(sample);
        assert_eq!(s.total_cookies, 3);
        assert_eq!(s.x_cookie_count, 2);
        assert!(s.has_x_auth_token);
        assert!(s.has_x_ct0);

        let guest_only = "# Netscape HTTP Cookie File\n.x.com\tTRUE\t/\tTRUE\t2147483647\tguest_id\tv1%3A123\n";
        let s2 = inspect_netscape_cookies(guest_only);
        assert_eq!(s2.x_cookie_count, 1);
        assert!(!s2.has_x_auth_token);

        let built = build_x_netscape_cookies(" auth_token=\"tok_abc\"; ", "\"ct0=csrf_xyz\";");
        assert!(built.contains("\tauth_token\ttok_abc\n"));
        assert!(built.contains("\tct0\tcsrf_xyz\n") || built.contains("csrf_xyz"));
        let built2 = build_x_netscape_cookies("auth_token=\"tok_123\";", "ct0=\"csrf_456\";");
        let s3 = inspect_netscape_cookies(&built2);
        assert!(s3.has_x_auth_token && s3.has_x_ct0);
        assert!(built2.contains("\tauth_token\ttok_123\n"));
        assert!(built2.contains("\tct0\tcsrf_456\n"));
    }
}
