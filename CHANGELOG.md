# Changelog

All notable changes to **MediaDownload** are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/).

---

## [v1.2.4] - 2027-01-01

### Fixed
- **Browser Cookie Extraction & Persistent Saving Completely Repaired** (`x_adapter.rs`, `commands.rs`, `utils.rs`):
  - **Root cause #1 (`gallery-dl` `--dump-json` never saves exported cookies)**: Replaced `--dump-json` (`DataJob`) with `--simulate --cookies-from-browser <browser> --cookies-export <tmp> http://0/file.jpg` (`SimulationJob` -> `cookies_store()`) and added 20s subprocess timeouts plus a clean `yt-dlp` fallback (`--skip-download --ignore-errors --cookies <tmp> http://0/`).
  - **Root cause #2 (Live Firefox login cookies in SQLite WAL)**: Added a **Pure-Rust Firefox Live WAL Cookie Reader** (`rusqlite`) that snapshots `cookies.sqlite` together with `-wal` and `-shm` across all profiles sorted by newest modification time, capturing freshly logged-in X `auth_token` + `ct0` sessions immediately without closing Firefox.
  - **Root cause #3 (Auto-capture when fetching directly from X page)**: `fetch_x_media` now fail-soft auto-extracts and encrypts browser cookies via DPAPI if the user logged in and jumped straight to fetching without first clicking Save in Settings, immediately refreshing the sidebar `X Cookie` indicator.
  - **Root cause #4 (`yt-dlp` corrupting shared `cookies.runtime.txt`)**: Added RAII `ScopedCookieCopy` (`apply_ytdlp_cookie_args`) so every `yt-dlp` process uses an isolated temporary copy that cleans up on drop, and passed `-o cookies-update=false` to `gallery-dl` so concurrent tasks never race or erase `auth_token`.
  - **Token Paste Sanitization**: Automatically strips pasted quotes, `auth_token=` / `ct0=` prefixes, and trailing semicolons in Quick Token Paste.
- **Single-Tweet X Video Fetch & Download Overhaul** (`x_adapter.rs`, `scheduler.rs`, `web_adapter.rs`, `XPage.tsx`, `commands.rs`):
  - Canonicalizes `/video/1`, `/photo/1`, `/statuses/`, query params, and `fxtwitter` / `vxtwitter` / `fixupx` URLs into clean `https://x.com/<user_or_i>/status/<id>` targets and bypasses creator date filters on single-tweet fetches.
  - Added automatic **`yt-dlp` single-tweet fallback** (including anonymous syndication retry when cookies fail on public tweets) whenever `gallery-dl` is missing, errors, or returns no videos, supporting multi-video tweets via `--playlist-items <n>`.
  - Fixed `yt-dlp` crashes on X / `.m3u8` downloads by defaulting `embedMetadata` to `false` for X tasks, never passing `--embed-thumbnail` on raw HLS or X tasks, auto-attaching `--referer https://x.com/`, and escaping literal `%` -> `%%` in output templates.
  - Broadened X direct-HTTP -> `yt-dlp` fallback to recover from *any* non-cancel failure (expired signed URLs, 401/403/404/410, timeouts, `text/html` error pages, or 0-byte responses).
  - Unwrapped single-entry `_type == "playlist"` JSON in **Web Streams** (`unwrap_single_playlist_entry`) so single-video tweets/TikTok/Bilibili posts display full video/audio format selectors and metadata.
  - **X Page Single-Tweet UX**: Auto-resets hiding filters and auto-selects fetched single-tweet media so the floating **Add to Queue** bar appears immediately for 1-click download.
- **Livestream Stop Race, Cache Healing, Batch Title Persistence & Engine Probe Timeout** (`scheduler.rs`, `db.rs`, `engines.rs`):
  - Fixed `stop_task` with `graceful_finalize=true` so it lets the background worker finish lossless FFmpeg `.ts -> .mp4` remuxing before marking the task `done`.
  - Updated `save_x_media_items` `ON CONFLICT` to refresh `media_type`, `thumb_url`, `resolution`, `duration_sec`, and `title` so stale misclassified cache items self-heal on re-fetch.
  - Updated `upsert_task` `ON CONFLICT` to persist dynamically resolved batch Web `MVTITLE:` titles into SQLite.
  - Added a `10s` timeout around engine `--version` probes so Windows Defender cold scans never hang the Engine Manager.

---

## [v1.2.3] - 2027-01-01

### Fixed
- **X Video-Only Creators Returning Empty (e.g. `@shuguoai`)** (`x_adapter.rs`, `commands.rs`):
  - Added automatic **multi-strategy video fallback** in `fetch_x_creator_media`: after querying `/media`, if 0 items or 0 videos are found, automatically probes X's split Video tab (`/media?filter=video` / `UserVideoTimeline`) and full Posts timeline (`/posts` / `/tweets`), deduplicating and sorting newest-first by numeric `u128` tweet ID.
  - Enabled `videos=true`, `previews=true`, `pinned=true`, `cards=ytdl`, `articles=cover,media`, plus optional `retweets=true` (`/all`) and `quoted=true` toggles; deep search mode now also probes `filter:native_video` when `filter:media` finds no videos.
  - Fixed `parse_gallery_dl_x_json` to skip synthetic `text:` article blobs, accurately classify `ytdl:` / `video.twimg.com` / `.m3u8` / `.ts` videos without defaulting to `"image"`, and bind `previews=true` video posters on both `num` and `num - 1` for multi-video tweets.
  - Guarded against inserting 0-item ghost creator rows into history and fixed numeric `u128` cursor comparison in X subscription sync.
- **Expired X CDN Direct Download Auto-Fallback** (`scheduler.rs`, `XPage.tsx`, `commands.rs`): When a cached X media URL returns HTTP `403`/`404`/`410`, automatically falls back to `yt-dlp` against `https://x.com/{author}/status/{tweetId}` instead of failing the task.
- **Windows Livestream Recording & Lossless MP4 Remux** (`scheduler.rs`): Streams live recordings into crash-safe MPEG-TS (`.ts`) via `--hls-use-mpegts`, waits cleanly on stop, and automatically remuxes losslessly (`-c copy -movflags +faststart`) into `.mp4` so stopping a stream on Windows never leaves corrupted containers.
- **Web Streams, Playlists & `both` Mode Fixes** (`web_adapter.rs`, `scheduler.rs`, `WebStreamPage.tsx`):
  - Filtered YouTube `sb0..sbN` storyboard image sheets (`ext=mhtml`, `vcodec=images`) out of video format lists and sorted tracks cleanly by resolution, FPS, MP4/H.264 compatibility, and bitrate.
  - Playlist downloads no longer lock every episode to a single video's format ID.
  - `mode === "both"` now specifies explicit FFmpeg audio encoders (`libmp3lame` / `aac` / `flac` / `pcm_s16le`) and checks exit codes; guarded `--embed-thumbnail` and `--convert-subs` when FFmpeg is absent.
  - Batch Web URL imports now save with real video titles (`useAutoTitle`) and dynamically update queue task titles.
- **Telegram MTProto Auto-Connect & Filter Closure Fix** (`commands.rs`, `scheduler.rs`, `TelegramPage.tsx`, `tg_adapter.rs`):
  - Automatically ensures `tg-engine` MTProto connection before `tg_list_dialogs` (limit raised to 300), `tg_list_messages`, `tg_resolve_links`, `sync_subscription`, and post-restart queued MTProto downloads.
  - Fixed stale React closure bug when switching Telegram media filters (`all` / `video` / `photo` / `document`).
  - Expanded Telegram guest parser to match `<source src>` and round video message thumbnails.
- **Local Vault SQL Filtering, Large Video Playback & Engine Safe Swap** (`db.rs`, `lib.rs`, `engines.rs`, `updater.rs`):
  - Pushed platform/keyword filters into SQLite `WHERE` before `LIMIT 500` so older archived media is always searchable.
  - Served `>25 MiB` local non-range requests as `206 Partial Content` (4 MiB initial slice) instead of `416`.
  - Added Windows-safe atomic `.old` swap + rollback when hot-updating `yt-dlp`, `gallery-dl`, and `ffmpeg`.
  - Cut unreachable-GitHub auto-update fallback latency from ~24s down to ~6s.
- **Runtime Cookie Self-Healing & Error Surfacing** (`commands.rs`, `scheduler.rs`, `SubscriptionsPage.tsx`, `QueuePage.tsx`): Automatically re-hydrates `cookies.runtime.txt` from DPAPI if missing before X/Web fetches and downloads; isolated per-subscription failures in **Sync All** and added `.catch` error notifications to all Queue task controls.

### Added
- **X Lightbox Direct Video / GIF Playback** (`proxy_media.rs`, `lib.rs`, `XPage.tsx`): Stream remote X videos and GIFs directly inside the Lightbox via SSRF-guarded `mvproxy?media=` range forwarding with graceful thumbnail fallback.
- **X UX Upgrades** (`XPage.tsx`): Added **Include Quotes** checkbox, configurable **Fetch Limit** (`80 / 180 / 500 / 1000`), live per-type media counts (`Video · Image · GIF`), one-click **Reset Filters** banner when cached items are hidden by active filters, and `fxtwitter.com` / `vxtwitter.com` / `fixupx.com` support.
- **Vault Audio Player & Prune Missing Records** (`VaultPage.tsx`, `db.rs`, `commands.rs`): Added debounced search, in-Lightbox `<audio>` player for `.mp3`/`.m4a`/`.flac`/`.wav`/`.ogg`, and one-click **Prune Missing** cleanup.
- **Settings, Header & Clipboard Polish** (`App.tsx`, `SettingsPage.tsx`, `TelegramPage.tsx`, `clipboard.rs`): Displayed detected **System Proxy (Auto)** in header, added **Update All Engines** button, **Regenerate QR Code** button in Telegram auth modal, unsaved-settings navigation confirmation, and expanded clipboard detection (`fxtwitter`, `vxtwitter`, `fixupx`, `youtube.com/shorts|live`, `douyin`, `xhslink`, `weibo`, `threads`).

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
