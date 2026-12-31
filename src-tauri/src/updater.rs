use crate::config::{AppPaths, AppSettings, UpdateProxySite};
use crate::proxy_media::{build_http_client, build_streaming_http_client};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

pub const GITHUB_REPO: &str = "victorjiax/media-download";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

const LATEST_MANIFEST_URL: &str =
    "https://github.com/victorjiax/media-download/releases/latest/download/latest.json";
const GITHUB_API_LATEST_URL: &str =
    "https://api.github.com/repos/victorjiax/media-download/releases/latest";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateAssetInfo {
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LatestManifest {
    pub version: String,
    #[serde(default)]
    pub tag: String,
    #[serde(default)]
    pub published_at: String,
    #[serde(default)]
    pub release_url: String,
    #[serde(default)]
    pub notes: String,
    pub assets: LatestManifestAssets,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct LatestManifestAssets {
    pub installer: Option<UpdateAssetInfo>,
    pub portable_light: Option<UpdateAssetInfo>,
    pub portable_full: Option<UpdateAssetInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub current_version: String,
    pub latest_version: String,
    pub tag: String,
    pub has_update: bool,
    pub published_at: String,
    pub release_url: String,
    pub notes: String,
    pub asset_name: String,
    pub download_url: String,
    pub sha256: String,
    pub asset_size: u64,
    pub is_portable_package: bool,
    pub resolved_via: String,
}

/// Validates that a user-configured GitHub acceleration proxy URL uses http(s).
pub fn is_valid_http_proxy_base(raw: &str) -> bool {
    let trimmed = raw.trim();
    trimmed.starts_with("https://") || trimmed.starts_with("http://")
}

/// Applies a GitHub acceleration proxy prefix or `{url}` template to a raw GitHub URL.
pub fn apply_github_proxy(raw_url: &str, mirror_base: &str) -> String {
    let base = mirror_base.trim();
    if !is_valid_http_proxy_base(base) {
        return raw_url.to_string();
    }
    if base.contains("{url}") {
        return base.replace("{url}", raw_url);
    }
    let clean = base.trim_end_matches('/');
    format!("{}/{}", clean, raw_url)
}

/// Orders download candidates so the channel that already succeeded during `check_for_updates`
/// is tried FIRST (avoiding repeated timeouts when GitHub direct is blocked).
pub fn build_download_candidates(
    info: &UpdateCheckResult,
    proxies: &[UpdateProxySite],
) -> Vec<(String, String)> {
    let direct_entry = ("GitHub 直连".to_string(), info.download_url.clone());
    let mut mirror_entries: Vec<(String, String)> = proxies
        .iter()
        .filter(|p| p.enabled && is_valid_http_proxy_base(&p.base_url))
        .map(|p| {
            (
                format!("代理镜像: {}", p.name),
                apply_github_proxy(&info.download_url, &p.base_url),
            )
        })
        .collect();

    let mut ordered = Vec::with_capacity(mirror_entries.len() + 1);
    if let Some(pos) = mirror_entries.iter().position(|(lbl, _)| *lbl == info.resolved_via) {
        let preferred = mirror_entries.remove(pos);
        ordered.push(preferred);
        ordered.extend(mirror_entries);
        ordered.push(direct_entry);
    } else {
        ordered.push(direct_entry);
        ordered.extend(mirror_entries);
    }
    ordered
}

/// Parses semver strings such as `"v1.2.0"`, `"1.10.3-beta.1"` into `(major, minor, patch)`.
pub fn parse_semver(raw: &str) -> (u64, u64, u64) {
    let trimmed = raw
        .trim()
        .trim_start_matches(['v', 'V'])
        .split(['-', '+'])
        .next()
        .unwrap_or("0.0.0");
    let mut parts = trimmed.split('.');
    let major = parts.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    let minor = parts.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    let patch = parts.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    (major, minor, patch)
}

/// Returns `true` if `latest` is strictly newer than `current`.
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    parse_semver(latest) > parse_semver(current)
}

fn pick_asset_from_manifest(
    manifest: &LatestManifest,
    is_portable: bool,
) -> Option<(UpdateAssetInfo, bool)> {
    if is_portable {
        if let Some(a) = &manifest.assets.portable_light {
            return Some((a.clone(), true));
        }
        if let Some(a) = &manifest.assets.portable_full {
            return Some((a.clone(), true));
        }
        if let Some(a) = &manifest.assets.installer {
            return Some((a.clone(), false));
        }
    } else {
        if let Some(a) = &manifest.assets.installer {
            return Some((a.clone(), false));
        }
        if let Some(a) = &manifest.assets.portable_light {
            return Some((a.clone(), true));
        }
    }
    None
}

/// Converts a raw GitHub `/releases/latest` API response into our normalized `LatestManifest`.
pub fn manifest_from_github_api(val: &Value) -> Result<LatestManifest, String> {
    let tag = val
        .get("tag_name")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Missing tag_name in GitHub release response".to_string())?
        .to_string();
    let version = tag.trim_start_matches(['v', 'V']).to_string();
    let published_at = val
        .get("published_at")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let release_url = val
        .get("html_url")
        .and_then(|v| v.as_str())
        .unwrap_or(&format!("https://github.com/{}/releases/tag/{}", GITHUB_REPO, tag))
        .to_string();
    let notes = val
        .get("body")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let mut assets = LatestManifestAssets::default();
    if let Some(arr) = val.get("assets").and_then(|v| v.as_array()) {
        for item in arr {
            let name = item.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let url = item
                .get("browser_download_url")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let size = item.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
            if name.is_empty() || url.is_empty() {
                continue;
            }
            let info = UpdateAssetInfo {
                name: name.to_string(),
                url: url.to_string(),
                sha256: String::new(),
                size,
            };
            let lower = name.to_lowercase();
            if lower.ends_with("-setup.exe") {
                assets.installer = Some(info);
            } else if lower.contains("portable_light") && lower.ends_with(".zip") {
                assets.portable_light = Some(info);
            } else if lower.contains("portable_full") && lower.ends_with(".zip") {
                assets.portable_full = Some(info);
            }
        }
    }

    Ok(LatestManifest {
        version,
        tag,
        published_at,
        release_url,
        notes,
        assets,
    })
}

fn build_check_result(
    manifest: LatestManifest,
    is_portable: bool,
    resolved_via: String,
) -> Result<UpdateCheckResult, String> {
    let tag = if manifest.tag.is_empty() {
        format!("v{}", manifest.version)
    } else {
        manifest.tag.clone()
    };
    let release_url = if manifest.release_url.is_empty() {
        format!("https://github.com/{}/releases/tag/{}", GITHUB_REPO, tag)
    } else {
        manifest.release_url.clone()
    };
    let (asset, is_portable_package) = pick_asset_from_manifest(&manifest, is_portable)
        .ok_or_else(|| format!("Release {} contains no compatible Windows package", tag))?;

    Ok(UpdateCheckResult {
        current_version: CURRENT_VERSION.to_string(),
        latest_version: manifest.version.clone(),
        tag,
        has_update: is_newer_version(CURRENT_VERSION, &manifest.version),
        published_at: manifest.published_at,
        release_url,
        notes: manifest.notes,
        asset_name: asset.name,
        download_url: asset.url,
        sha256: asset.sha256,
        asset_size: asset.size,
        is_portable_package,
        resolved_via,
    })
}

async fn try_fetch_manifest_url(
    client: &reqwest::Client,
    url: &str,
) -> Result<LatestManifest, String> {
    let resp = client
        .get(url)
        .timeout(Duration::from_secs(12))
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    resp.json::<LatestManifest>()
        .await
        .map_err(|e| format!("Invalid latest.json: {}", e))
}

async fn try_fetch_github_api(client: &reqwest::Client) -> Result<LatestManifest, String> {
    let resp = client
        .get(GITHUB_API_LATEST_URL)
        .timeout(Duration::from_secs(12))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let val = resp
        .json::<Value>()
        .await
        .map_err(|e| format!("Invalid GitHub API JSON: {}", e))?;
    let mut manifest = manifest_from_github_api(&val)?;

    if let Some(arr) = val.get("assets").and_then(|v| v.as_array()) {
        if let Some(sum_url) = arr.iter().find_map(|a| {
            let name = a.get("name").and_then(|v| v.as_str()).unwrap_or("");
            if name.eq_ignore_ascii_case("SHA256SUMS.txt") {
                a.get("browser_download_url").and_then(|v| v.as_str())
            } else {
                None
            }
        }) {
            if let Ok(r) = client.get(sum_url).timeout(Duration::from_secs(8)).send().await {
                if r.status().is_success() {
                    if let Ok(txt) = r.text().await {
                        apply_sha256sums_to_manifest(&mut manifest, &txt);
                    }
                }
            }
        }
    }
    Ok(manifest)
}

pub fn apply_sha256sums_to_manifest(manifest: &mut LatestManifest, sums_text: &str) {
    for line in sums_text.lines() {
        let mut parts = line.split_whitespace();
        let Some(hash) = parts.next() else { continue };
        let Some(file) = parts.next() else { continue };
        if hash.len() != 64 {
            continue;
        }
        for slot in [
            &mut manifest.assets.installer,
            &mut manifest.assets.portable_light,
            &mut manifest.assets.portable_full,
        ] {
            if let Some(asset) = slot {
                if asset.name.eq_ignore_ascii_case(file) {
                    asset.sha256 = hash.to_lowercase();
                }
            }
        }
    }
}

/// Checks GitHub directly first; if direct GitHub is unreachable, automatically falls back
/// through all enabled `settings.update_proxies` acceleration sites.
pub async fn check_for_updates(
    settings: &AppSettings,
    is_portable: bool,
) -> Result<UpdateCheckResult, String> {
    let client = build_http_client(&settings.proxy_url)?;
    let mut errors: Vec<String> = Vec::new();

    // 1. Direct GitHub latest.json manifest (fast, no API rate limit)
    match try_fetch_manifest_url(&client, LATEST_MANIFEST_URL).await {
        Ok(manifest) => {
            return build_check_result(manifest, is_portable, "GitHub 直连".to_string());
        }
        Err(e) => errors.push(format!("Direct latest.json: {}", e)),
    }

    // 2. Direct GitHub Releases API (supports releases before latest.json existed)
    match try_fetch_github_api(&client).await {
        Ok(manifest) => {
            return build_check_result(manifest, is_portable, "GitHub 直连 (API)".to_string());
        }
        Err(e) => errors.push(format!("Direct GitHub API: {}", e)),
    }

    // 3. Fallback through enabled GitHub acceleration / proxy mirrors
    for proxy in settings
        .update_proxies
        .iter()
        .filter(|p| p.enabled && is_valid_http_proxy_base(&p.base_url))
    {
        let proxied_manifest = apply_github_proxy(LATEST_MANIFEST_URL, &proxy.base_url);
        match try_fetch_manifest_url(&client, &proxied_manifest).await {
            Ok(manifest) => {
                return build_check_result(
                    manifest,
                    is_portable,
                    format!("代理镜像: {}", proxy.name),
                );
            }
            Err(e) => errors.push(format!("{}: {}", proxy.name, e)),
        }
    }

    Err(format!(
        "无法连接 GitHub 及全部加速代理站（{}）",
        errors.into_iter().take(3).collect::<Vec<_>>().join("; ")
    ))
}

async fn download_candidate_file(
    app: &AppHandle,
    client: &reqwest::Client,
    url: &str,
    source_label: &str,
    dest_path: &Path,
    expected_sha256: &str,
) -> Result<String, String> {
    let _ = app.emit(
        "updater:progress",
        json!({
            "phase": "downloading",
            "source": source_label,
            "percent": 0.0,
            "downloaded": 0u64,
            "total": 0u64,
        }),
    );

    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("{} connect failed: {}", source_label, e))?;

    if !resp.status().is_success() {
        return Err(format!("{} returned HTTP {}", source_label, resp.status()));
    }

    let total = resp.content_length().unwrap_or(0);
    let tmp_path = dest_path.with_extension("part");
    let mut file = fs::File::create(&tmp_path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut downloaded: u64 = 0;
    let mut last_emit = std::time::Instant::now();
    let mut stream = resp.bytes_stream();

    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res.map_err(|e| {
            let _ = fs::remove_file(&tmp_path);
            format!("{} stream error: {}", source_label, e)
        })?;
        file.write_all(&chunk).map_err(|e| e.to_string())?;
        hasher.update(&chunk);
        downloaded += chunk.len() as u64;

        if last_emit.elapsed().as_millis() >= 200 || (total > 0 && downloaded >= total) {
            let pct = if total > 0 {
                (downloaded as f64 / total as f64 * 100.0).min(100.0)
            } else {
                0.0
            };
            let _ = app.emit(
                "updater:progress",
                json!({
                    "phase": "downloading",
                    "source": source_label,
                    "percent": pct,
                    "downloaded": downloaded,
                    "total": total,
                }),
            );
            last_emit = std::time::Instant::now();
        }
    }
    file.flush().map_err(|e| e.to_string())?;
    drop(file);

    if downloaded < 100_000 {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!(
            "{} returned an unexpectedly small file ({} bytes)",
            source_label, downloaded
        ));
    }

    let actual_sha = hex::encode(hasher.finalize());
    if !expected_sha256.trim().is_empty()
        && !actual_sha.eq_ignore_ascii_case(expected_sha256.trim())
    {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!(
            "SHA-256 mismatch from {} (expected {}, got {})",
            source_label, expected_sha256, actual_sha
        ));
    }

    let _ = fs::remove_file(dest_path);
    fs::rename(&tmp_path, dest_path).map_err(|e| e.to_string())?;

    let _ = app.emit(
        "updater:progress",
        json!({
            "phase": "verified",
            "source": source_label,
            "percent": 100.0,
            "downloaded": downloaded,
            "total": downloaded,
        }),
    );

    Ok(actual_sha)
}

/// Downloads the update package prioritizing the resolved working channel,
/// with automatic GitHub Direct / Proxy Mirror fallback and SHA-256 verification.
pub async fn download_update_package(
    app: &AppHandle,
    info: &UpdateCheckResult,
    settings: &AppSettings,
    cache_dir: &Path,
) -> Result<(PathBuf, String), String> {
    let client = build_streaming_http_client(&settings.proxy_url)?;
    let updates_dir = cache_dir.join("updates");
    let _ = fs::create_dir_all(&updates_dir);
    let safe_name = info
        .asset_name
        .replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "_");
    let dest_path = updates_dir.join(safe_name);

    let candidates = build_download_candidates(info, &settings.update_proxies);
    let mut errors = Vec::new();
    for (label, url) in candidates {
        match download_candidate_file(app, &client, &url, &label, &dest_path, &info.sha256).await {
            Ok(_) => return Ok((dest_path, label)),
            Err(e) => errors.push(e),
        }
    }

    Err(format!(
        "更新包下载失败（已尝试 GitHub 直连与全部加速代理）：{}",
        errors.into_iter().take(3).collect::<Vec<_>>().join(" | ")
    ))
}

/// Spawns a detached OS updater helper that waits for the current app process to exit,
/// deletes the old binaries (with retry backoff for AV/handle release), replaces them with the new version
/// (preserving portable `./config` & `./downloads`), removes temp files, and relaunches `MediaDownload`.
pub fn spawn_self_replace_updater(
    downloaded_pkg: &Path,
    is_portable_package: bool,
    paths: &AppPaths,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;

        let current_exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let pid = std::process::id();
        let script_path = std::env::temp_dir().join(format!("mediadownload_update_{}.ps1", pid));
        let log_path = std::env::temp_dir().join("mediadownload_update.log");

        let ps_escape = |p: &Path| p.to_string_lossy().replace('\'', "''");
        let pkg_s = ps_escape(downloaded_pkg);
        let exe_dir_s = ps_escape(&paths.exe_dir);
        let cur_exe_s = ps_escape(&current_exe);
        let self_s = ps_escape(&script_path);
        let log_s = ps_escape(&log_path);

        let script = if is_portable_package {
            format!(
                r#"$ErrorActionPreference = 'Continue'
$log = '{log_s}'
function Write-Log([string]$m) {{ Add-Content -Path $log -Value ("[" + (Get-Date -Format 'HH:mm:ss') + "] " + $m) }}
function Retry-Op([scriptblock]$Action, [string]$Label) {{
  for ($try = 1; $try -le 10; $try++) {{
    try {{ & $Action; return $true }} catch {{
      Write-Log "Retry $try failed for $Label : $_"
      Start-Sleep -Milliseconds 500
    }}
  }}
  return $false
}}

Write-Log "Starting portable self-update for PID {pid}"
$pidToWait = {pid}
for ($i = 0; $i -lt 50; $i++) {{
  if (-not (Get-Process -Id $pidToWait -ErrorAction SilentlyContinue)) {{ break }}
  Start-Sleep -Milliseconds 400
}}
Start-Sleep -Milliseconds 600

$pkg = '{pkg_s}'
$targetDir = '{exe_dir_s}'
$stageDir = Join-Path $env:TEMP ("mediadownload_stage_" + $pidToWait)
if (Test-Path $stageDir) {{ Remove-Item -Recurse -Force $stageDir -ErrorAction SilentlyContinue }}
Expand-Archive -Path $pkg -DestinationPath $stageDir -Force

# Delete old application executables & docs while preserving ./config, ./downloads, and portable.flag
$oldFiles = @(
  'MediaDownload.exe',
  'MediaVault.exe',
  'tg-engine.exe',
  'LICENSE',
  'DISCLAIMER.md',
  'THIRD_PARTY_LICENSES.md'
)
foreach ($f in $oldFiles) {{
  $fp = Join-Path $targetDir $f
  if (Test-Path $fp) {{
    [void](Retry-Op {{ Remove-Item -Force -ErrorAction Stop $fp }} "delete $f")
  }}
}}

# Copy new binaries & docs (never overwrite existing config/, downloads/, or portable.flag)
Get-ChildItem -Path $stageDir -File | ForEach-Object {{
  if ($_.Name -ieq 'portable.flag' -and (Test-Path (Join-Path $targetDir 'portable.flag'))) {{
    return
  }}
  $dst = Join-Path $targetDir $_.Name
  $src = $_.FullName
  [void](Retry-Op {{ Copy-Item -Path $src -Destination $dst -Force -ErrorAction Stop }} "copy $($_.Name)")
}}

# Cleanup downloaded package and temporary extraction staging
Remove-Item -Recurse -Force $stageDir -ErrorAction SilentlyContinue
Remove-Item -Force $pkg -ErrorAction SilentlyContinue
Write-Log "Portable replacement finished; launching updated MediaDownload"

# Relaunch updated MediaDownload
$newExe = Join-Path $targetDir 'MediaDownload.exe'
if (Test-Path $newExe) {{
  Start-Process -FilePath $newExe -WorkingDirectory $targetDir
}} elseif (Test-Path '{cur_exe_s}') {{
  Start-Process -FilePath '{cur_exe_s}' -WorkingDirectory $targetDir
}}
Remove-Item -Force '{self_s}' -ErrorAction SilentlyContinue
"#,
                pid = pid,
                pkg_s = pkg_s,
                exe_dir_s = exe_dir_s,
                cur_exe_s = cur_exe_s,
                self_s = self_s,
                log_s = log_s,
            )
        } else {
            format!(
                r#"$ErrorActionPreference = 'Continue'
$log = '{log_s}'
function Write-Log([string]$m) {{ Add-Content -Path $log -Value ("[" + (Get-Date -Format 'HH:mm:ss') + "] " + $m) }}

Write-Log "Starting installer self-update for PID {pid}"
$pidToWait = {pid}
for ($i = 0; $i -lt 50; $i++) {{
  if (-not (Get-Process -Id $pidToWait -ErrorAction SilentlyContinue)) {{ break }}
  Start-Sleep -Milliseconds 400
}}
Start-Sleep -Milliseconds 600
$installer = '{pkg_s}'
$oldExe = '{cur_exe_s}'

# Run NSIS silent upgrade to replace existing installed version cleanly
$proc = Start-Process -FilePath $installer -ArgumentList '/S' -Wait -PassThru
if (-not $proc -or $proc.ExitCode -ne 0) {{
  Write-Log "Silent NSIS exit=$($proc.ExitCode), falling back to interactive installer"
  Start-Process -FilePath $installer -Wait
}}

# Clean up downloaded installer after update finishes
Remove-Item -Force $installer -ErrorAction SilentlyContinue
Write-Log "Installer update finished; launching updated MediaDownload"

# Relaunch updated MediaDownload
$candidates = @(
  $oldExe,
  (Join-Path $env:LOCALAPPDATA 'MediaDownload\MediaDownload.exe'),
  (Join-Path $env:ProgramFiles 'MediaDownload\MediaDownload.exe')
)
foreach ($c in $candidates) {{
  if ($c -and (Test-Path $c)) {{
    Start-Process -FilePath $c
    break
  }}
}}
Remove-Item -Force '{self_s}' -ErrorAction SilentlyContinue
"#,
                pid = pid,
                pkg_s = pkg_s,
                cur_exe_s = cur_exe_s,
                self_s = self_s,
                log_s = log_s,
            )
        };

        fs::write(&script_path, script.as_bytes()).map_err(|e| e.to_string())?;

        std::process::Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-ExecutionPolicy",
                "Bypass",
                "-WindowStyle",
                "Hidden",
                "-File",
                &script_path.to_string_lossy(),
            ])
            .creation_flags(0x08000000 | 0x00000008) // CREATE_NO_WINDOW | DETACHED_PROCESS
            .spawn()
            .map_err(|e| format!("Failed to spawn Windows updater script: {}", e))?;

        Ok(())
    }

    #[cfg(not(windows))]
    {
        let _ = (downloaded_pkg, is_portable_package, paths);
        Err(format!(
            "Update package downloaded to {}, automatic binary replacement is supported on Windows builds.",
            downloaded_pkg.display()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_semver_comparison() {
        assert!(is_newer_version("1.1.0", "1.2.0"));
        assert!(is_newer_version("1.2.0", "v1.10.0"));
        assert!(is_newer_version("1.2.0", "2.0.0"));
        assert!(!is_newer_version("1.2.0", "1.2.0"));
        assert!(!is_newer_version("1.2.0", "v1.1.9"));
        assert_eq!(parse_semver("v1.2.3-rc.1"), (1, 2, 3));
    }

    #[test]
    fn test_apply_github_proxy_url() {
        let raw = "https://github.com/victorjiax/media-download/releases/download/v1.2.0/MediaDownload_1.2.0_x64-setup.exe";
        assert_eq!(
            apply_github_proxy(raw, "https://ghfast.top/"),
            format!("https://ghfast.top/{}", raw)
        );
        assert_eq!(
            apply_github_proxy(raw, "https://gh-proxy.com"),
            format!("https://gh-proxy.com/{}", raw)
        );
        assert_eq!(
            apply_github_proxy(raw, "https://custom.mirror/fetch?u={url}"),
            format!("https://custom.mirror/fetch?u={}", raw)
        );
        assert!(!is_valid_http_proxy_base("javascript:alert(1)"));
        assert_eq!(apply_github_proxy(raw, "ftp://bad.host/"), raw);
    }

    #[test]
    fn test_download_candidate_ordering_prioritizes_resolved_mirror() {
        let proxies = vec![
            UpdateProxySite {
                name: "ghfast.top".into(),
                base_url: "https://ghfast.top/".into(),
                enabled: true,
            },
            UpdateProxySite {
                name: "gh-proxy.com".into(),
                base_url: "https://gh-proxy.com/".into(),
                enabled: true,
            },
            UpdateProxySite {
                name: "bad".into(),
                base_url: "file:///etc/passwd".into(),
                enabled: true,
            },
        ];
        let info = UpdateCheckResult {
            current_version: "1.2.0".into(),
            latest_version: "1.3.0".into(),
            tag: "v1.3.0".into(),
            has_update: true,
            published_at: String::new(),
            release_url: String::new(),
            notes: String::new(),
            asset_name: "MediaDownload_1.3.0_x64-setup.exe".into(),
            download_url: "https://github.com/victorjiax/media-download/releases/download/v1.3.0/MediaDownload_1.3.0_x64-setup.exe".into(),
            sha256: String::new(),
            asset_size: 1000,
            is_portable_package: false,
            resolved_via: "代理镜像: gh-proxy.com".into(),
        };
        let list = build_download_candidates(&info, &proxies);
        assert_eq!(list.len(), 3); // invalid file:// skipped
        assert_eq!(list[0].0, "代理镜像: gh-proxy.com");
        assert_eq!(list[1].0, "代理镜像: ghfast.top");
        assert_eq!(list[2].0, "GitHub 直连");
    }

    #[test]
    fn test_parse_github_api_and_sha256sums() {
        let api_json = json!({
            "tag_name": "v1.3.0",
            "published_at": "2027-01-01T00:00:00Z",
            "html_url": "https://github.com/victorjiax/media-download/releases/tag/v1.3.0",
            "body": "Changelog line",
            "assets": [
                {
                    "name": "MediaDownload_1.3.0_x64-setup.exe",
                    "browser_download_url": "https://github.com/victorjiax/media-download/releases/download/v1.3.0/MediaDownload_1.3.0_x64-setup.exe",
                    "size": 9000000
                },
                {
                    "name": "MediaDownload_1.3.0_x64_portable_light.zip",
                    "browser_download_url": "https://github.com/victorjiax/media-download/releases/download/v1.3.0/MediaDownload_1.3.0_x64_portable_light.zip",
                    "size": 12000000
                }
            ]
        });

        let mut manifest = manifest_from_github_api(&api_json).unwrap();
        let sha_setup = "a".repeat(64);
        let sha_zip = "b".repeat(64);
        apply_sha256sums_to_manifest(
            &mut manifest,
            &format!(
                "{}  MediaDownload_1.3.0_x64-setup.exe\n{}  MediaDownload_1.3.0_x64_portable_light.zip\n",
                sha_setup, sha_zip
            ),
        );

        let portable_res = build_check_result(manifest.clone(), true, "GitHub 直连".into()).unwrap();
        assert!(portable_res.has_update);
        assert!(portable_res.is_portable_package);
        assert_eq!(portable_res.asset_name, "MediaDownload_1.3.0_x64_portable_light.zip");
        assert_eq!(portable_res.sha256, sha_zip);

        let installer_res = build_check_result(manifest, false, "GitHub 直连".into()).unwrap();
        assert!(!installer_res.is_portable_package);
        assert_eq!(installer_res.asset_name, "MediaDownload_1.3.0_x64-setup.exe");
        assert_eq!(installer_res.sha256, sha_setup);
    }
}
