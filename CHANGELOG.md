# Changelog

All notable changes to **MediaDownload** are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/).

---

## [v1.2.0] - 2026-12-31

### Added
- **Startup Auto-Updater with GitHub Direct + Acceleration Proxy Fallback** (`src-tauri/src/updater.rs`):
  - Automatically checks for updates on every startup (configurable in Settings).
  - Tries **GitHub Direct** (`latest.json` + Releases API) first, then automatically falls back across **2 built-in acceleration mirrors** (`ghfast.top`, `gh-proxy.com`) and any user-added custom proxy mirrors.
  - Verifies package integrity via **SHA-256** against `latest.json` / `SHA256SUMS.txt`.
  - Automatically stops active tasks & `tg-engine.exe`, deletes old binaries (with file-lock retry backoff + `%TEMP%\mediadownload_update.log`), replaces them with the new version while preserving portable `./config/` and `./downloads/`, deletes temporary archives, and relaunches `MediaDownload.exe`.
- **Engine Manager GitHub Proxy Fallback**: One-click installation of `yt-dlp` and `gallery-dl` automatically reuses configured GitHub acceleration proxy mirrors when direct GitHub fails.
- **Release Manifest (`latest.json`)**: GitHub Actions release pipeline now publishes `latest.json` with exact SHA-256 hashes and sizes for all Windows packages.
- **Repository Visuals & Templates**: Added `docs/images/` UI showcase previews, `CHANGELOG.md`, structured GitHub Issue forms, and Pull Request template.

### Fixed
- **Streaming Download Timeout Bug**: Separated `build_streaming_http_client` (`connect_timeout: 15s`, `read_timeout: 45s`, no total response-body cap) from short metadata requests so large X/Telegram videos, 85MB `ffmpeg.zip`, and update downloads never abort at 30 seconds.
- **Direct HTTP `Referer` Headers**: Attached `Referer: https://x.com/` and `Referer: https://t.me/` in `run_direct_http_download` to prevent HTTP 403 on X and Telegram guest CDNs.
- **Portable Migration Safety**: Flushed SQLite WAL (`PRAGMA wal_checkpoint(TRUNCATE)`) before migrating portable `./config`, blocked self-nested target directories, and skipped ephemeral `cookies.runtime.txt`.
- **Multi-Video Tweet Thumbnails**: Bound X video previews by `(tweet_id, num)` with deferred `tweet_id` fallback so multi-video tweets keep distinct cover posters.

---

## [v1.1.0] - 2026-12-31

### Added
- **Unified Branding (`MediaDownload`)**: Renamed product, binary, installer, portable bundles, tray, notifications, and docs to match the `media-download` repository.
- **3-Tab X / Web Cookie Auth**: Separated **Browser Direct Read** (with one-click *"Launch Browser to X Login"* and *"Test Reading Cookies"*), **Import `cookies.txt`**, and **Quick Token Paste** (`auth_token` + `ct0`), with instant auto-save and sticky unsaved-changes bar.
- **Zero-Login Telegram Mode + Fallback Proxy/Parser Sites**:
  - Telegram tab now opens directly into zero-login **Batch Links** mode (no API key or sign-in required for public channels, posts, and ID ranges `100-105`), displaying visual Grid/List previews for photos, albums, and `≤20MB` preview videos.
  - Added 3 built-in fallback proxy/parser sites with full add/edit/delete/reset management; in-app mirrors auto-retry, and browser parser sites auto-copy the failed TG link to clipboard before opening.
- **Portable Local Config Directory**: Portable mode defaults to `./config/` (DB, encrypted credentials, engines, cache, logs) and `./downloads/` beside `MediaDownload.exe`, with one-click directory migration in Settings and seamless upgrade from v1.0 `./data/`.
- **Web Stream Cancel Button**: Added mid-flight `cancel_web_inspect` cancellation for `yt-dlp` inspections.

### Fixed
- **X Previews & Creator Avatars on Windows**: Enabled `reqwest` `system-proxy` feature (auto-honors Clash/v2rayN), enabled `gallery-dl` `-o extractor.twitter.previews=true`, added `Access-Control-Allow-Origin: *` on `mvproxy`, and fixed avatar extraction & broken-avatar fallback.
- **Pinned Tweet Date Filter Bug**: Removed `gallery-dl` `or abort()` filter that stopped early on old pinned tweets.
- **X Extension & HLS Video Enqueue**: Preserved true file extensions and routed `.m3u8` / `ytdl:` streams through `yt-dlp + FFmpeg`.
- **Opening/Revealing Files in Custom Folders**: Added native Rust `open_local_file` and `reveal_local_file` commands bypassing Tauri opener path-scope limits.

---

## [v1.0.0] - 2026-12-31

### Added
- Initial public Windows release supporting X (Twitter) creator & date-range media archiving, Telegram MTProto v2 (`gotd/td` Go sidecar with QR/2FA, 512KB chunk-bitmap resume, album expansion), and universal 1000+ site web streaming & audio extraction (`yt-dlp` + `FFmpeg`).
- History Creators sidebar, Grid/List preview switcher, Lightbox media viewer, Local Media Vault, Subscriptions incremental sync, Clipboard URL watcher, Windows System Tray, DPAPI secret encryption, and automated GitHub Actions Windows NSIS + Portable Light + Full Offline builds.
