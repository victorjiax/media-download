# Changelog

All notable changes to **MediaDownload** are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/).

---

## [v1.2.2] - 2026-12-31

### Fixed
- **Windows Self-Updating & Relaunch Reliability Overhaul** (`updater.rs`, `commands.rs`):
  - Pre-extracts portable update ZIP packages inside Rust and validates the Windows PE (`MZ`) header of `MediaDownload.exe` *before* exiting.
  - Writes PowerShell update scripts with **UTF-8 BOM** + CRLF and uses **`-LiteralPath` / .NET File APIs** throughout so Chinese user folders and `[1]` bracket directory names never break.
  - Fixed mutually exclusive `CREATE_NO_WINDOW | DETACHED_PROCESS` Win32 spawn flags -> replaced with `CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP` + `-InputFormat None` + null stdio.
  - Added SQLite WAL flush, runtime cookie wipe, window hide, and a 1.5s hard exit watchdog (`std::process::exit(0)`) + PowerShell `Stop-Process -Force` scoped strictly to `$targetDir\` so zombie processes never lock the executable or `single_instance` mutex.
  - Implemented **atomic backup -> copy -> size verification -> rollback on error** with a native alert popup if antivirus locks replacement, and reliable visible GUI relaunch (`-WindowStyle Normal` + `explorer.exe` fallback).
  - Upgraded NSIS installer self-update to pass `/S /D=<installDir>`, auto-fallback to interactive UAC installer when directory is protected (e.g. `Program Files`), and relaunch the newest updated binary.
- **Windows System Proxy Auto-Forwarding** (`proxy_media.rs`, `x_adapter.rs`, `web_adapter.rs`, `scheduler.rs`, `commands.rs`): Automatically detects Windows `Internet Settings` proxy (Clash/v2rayN) and normalizes bare `host:port` strings so `gallery-dl`, `yt-dlp`, `tg-engine`, and `reqwest` all work seamlessly out of the box.
- **FFmpeg GitHub + Proxy Mirror Acceleration** (`engines.rs`): One-click FFmpeg installation now tries GitHub `BtbN/FFmpeg-Builds` + configured GitHub acceleration mirrors before falling back to `gyan.dev`.
- **Clipboard Startup Baseline** (`clipboard.rs`): Pre-seeds existing clipboard content on startup so old links copied before launch never trigger false popups.
- **Portable Drive Auto-Recovery** (`lib.rs`): Automatically recovers `download_dir` to `<exe_dir>/downloads` when a portable folder is moved to a new drive/PC.

### Added
- **X Batch Import Resilience & Live Progress** (`XPage.tsx`): Isolates per-creator failures during batch fetch and shows real-time `(i/N)` progress.
- **Updater UX & Distribution Polish** (`App.tsx`, `SettingsPage.tsx`, `release.yml`, `README*.md`): Added **Skip This Version**, **Open Update Log**, Windows SmartScreen first-run guidance, and structured bilingual GitHub Release tables.

---

## [v1.2.1] - 2026-12-31

### Fixed
- **Browser Cookie Pull & DPAPI Persistence** (`x_adapter.rs`, `commands.rs`, `utils.rs`, `SettingsPage.tsx`):
  - Pulling cookies from Firefox / Chrome / Edge now **exports** Netscape cookies via `gallery-dl --cookies-export` (with `yt-dlp` fallback), **verifies that an active X `auth_token` session actually exists** (eliminating false positives), and **immediately encrypts & persists them via Windows DPAPI** (`secrets/x_cookies.enc` + `cookies.runtime.txt`).
  - Subsequent X fetches and web downloads prioritize the saved encrypted cookie snapshot so running Chrome/Edge never causes SQLite DB lock failures or permission errors.
  - Clicking Cookie auth tabs in Settings no longer silently overwrites `cookieMode` or invalidates previously saved cookies.
  - Added saved cookie status bar (distinguishing verified X `auth_token` vs Web-only cookies), **Clear Saved Cookies** button, file input reset for re-importing edited `cookies.txt`, and live sidebar `X Cookie` status sync.
- **X Auth Diagnostics & Empty Fetch Protection** (`x_adapter.rs`): Recognizes `AuthorizationError` / HTTP 401 / 403 / DB-lock errors with clear Chinese guidance and prevents failed empty fetches from creating ghost entries in creator history.
- **X Subscription Sync HLS & True Extensions** (`commands.rs`): Routes `ytdl:` / `.m3u8` videos through `yt-dlp + FFmpeg` and preserves true image extensions (`.png`, `.webp`, `.jpg`) during subscription incremental sync.
- **Case-Insensitive X Creator Counts & Deduplication** (`db.rs`): Unified `lower(handle)` matching across `upsert_x_creator` and `list_x_creators` so `@nasa` and `NASA` never diverge or show `0`.
- **Real Tweet Publish Dates in Output Paths** (`scheduler.rs`, `XPage.tsx`): `{YYYY-MM}` and `{date}` placeholders now use the tweet's real publish date (`publishDate`) and item index instead of always using `Utc::now()`.
- **X Lightbox HD Preview Fallback** (`XPage.tsx`): Uses `name=large` (under the 10MB proxy cap) with graceful `onError` fallback to `thumbUrl`.
- **Telegram Guest Parser & Fallback URL Guard** (`tg_adapter.rs`, `TelegramPage.tsx`): Supports single-quoted, double-quoted, and unquoted `background-image:url(...)`, and guards against broken template URLs when `channel` is empty.
- **Queue Batch Resilience, Live Archive Counter & Parallel Engine Checks** (`QueuePage.tsx`, `App.tsx`, `engines.rs`): Isolated per-task errors in batch retry/resume/pause loops, live-refreshed sidebar archive count on completion, and parallelized engine version checks via `tokio::join!`.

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
