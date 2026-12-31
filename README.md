# MediaDownload

<div align="center">

**A clean, fast, modern Windows desktop personal media archiver for X (Twitter), Telegram, and universal web streams.**

[![CI](https://github.com/victorjiax/media-download/actions/workflows/ci.yml/badge.svg)](https://github.com/victorjiax/media-download/actions/workflows/ci.yml)
[![Release](https://github.com/victorjiax/media-download/actions/workflows/release.yml/badge.svg)](https://github.com/victorjiax/media-download/releases)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](./LICENSE)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%2F11%20x64-0078D6.svg)](https://github.com/victorjiax/media-download/releases)

[简体中文](./README.zh-CN.md) · [Releases](https://github.com/victorjiax/media-download/releases) · [Legal Disclaimer](./DISCLAIMER.md) · [Third-Party Licenses](./THIRD_PARTY_LICENSES.md) · [Contributing](./CONTRIBUTING.md)

</div>

> **Compliance Notice**: MediaDownload is an independent open-source **personal media archiver and offline backup tool**. It is **not** affiliated with X Corp., Telegram FZ-LLC, YouTube/Google LLC, or any media platform, and it **does not** decrypt DRM-protected streams or bypass paywalls. Please read [DISCLAIMER.md](./DISCLAIMER.md) before using or distributing this software.

---

## ✨ Key Capabilities

### 1. X Downloader (Twitter Creator & Tweet Archiver)
- **Visual Grid & List Views**: Fetch a creator's full media gallery (original-resolution images, HD MP4/HLS videos, GIFs) with visual thumbnail previews, creator avatars, video duration badges, full-size **Lightbox preview**, and **`Shift + Click`** range selection.
- **History Creators Sidebar**: Automatically tracks previously fetched creators with search, one-click switching (single creator or all fetched), individual deletion, two-step confirmed "Clear History", and "Clear Current List".
- **Flexible Date-Range & Batch Modes**: Filter by date range with quick presets (30 days / This Year / All), switch to **Deep Search** (`from:user since:.. until:.. filter:media`) to bypass older timeline cursor limits, pinpoint-fetch single tweet URLs (`/status/<id>`), or **Batch Import** multiple `@handles` / tweet URLs at once.
- **3-Tab Windows-Friendly Cookie Auth**: Dedicated tabs for **Browser Direct Read** (with one-click *"Launch Browser to X Login"* & *"Test Reading Cookies"*), **Import `cookies.txt`** (drag-and-drop), and **Quick Token Paste** (`auth_token` + `ct0`) to seamlessly handle Windows Chrome/Edge 127+ App-Bound Encryption (`v20`). All secrets are encrypted locally via **Windows DPAPI**.
- **Extras**: Automatic Windows system proxy detection (works out of the box with Clash/v2rayN), optional FFmpeg MP4-to-true-`.gif` conversion, and optional `.txt` + `.meta.json` tweet text/metadata export.

### 2. Telegram Downloader (Zero-Login Guest Mode + Go `gotd/td` MTProto v2)
- **Zero-Login / Zero-API Guest Mode (Default)**: Paste public channel posts (`t.me/<channel>/<id>`), message ID ranges (`100-105`), or public channel handles (`@channel`) to preview and selectively download photos, multi-photo albums, GIFs, and previewable videos (`≤ ~20MB`) without logging in or applying for API keys.
- **Fallback Proxy & Online Parser Websites**: Ships with 3 configurable fallback proxy/parser sites and supports adding your own custom sites. In-app mirror sites retry automatically; when direct guest extraction cannot fetch a video (e.g. `>20MB`), MediaDownload highlights fallback sites where clicking any site auto-copies the link and opens it in your browser.
- **Optional Full MTProto v2 Client Mode**: Sign in via **scannable QR Code** or **Phone + Verification Code + 2FA** to browse joined public/private channels, supergroups, forum topics, and content-protected chats you are authorized to view (supports up to **2GB** / **4GB Premium** files with 512KB chunk-bitmap `.mvresume` resume and `FLOOD_WAIT` backoff).

### 3. Universal Web Streams & Audio Extraction (`yt-dlp` + `FFmpeg`)
- **1,000+ Non-DRM Websites & `.m3u8` / `.mpd` Streams**: Works with YouTube, Bilibili, TikTok, Instagram, Twitch, Vimeo, Reddit, and generic HLS/DASH streams, with cancelable inspection.
- **Track Control & Pure Audio Extraction**: Choose Video + Audio merge (with muxed/HLS automatic fallback), **Audio Only** (`M4A` / `MP3 320k` / `FLAC` / `WAV` with embedded cover & metadata), or **Video + Separate Audio**, plus optional `.srt` subtitles.
- **Playlist, Batch & Livestream Support**: Auto-expands playlists/multi-part collections into a selectable checklist, supports **Batch URL Import**, custom `Referer` / `User-Agent` headers (for anti-403 `.m3u8`), and **graceful livestream stop** (`CTRL_BREAK_EVENT` on Windows) so MP4 containers finalize cleanly.

### 4. Modern Windows Desktop Experience
- **Portable Local Config Directory**: Portable builds automatically store all configuration, SQLite database, encrypted credentials, cache, and engines in **`./config/`** and downloads in **`./downloads/`** right next to `MediaDownload.exe` — with one-click config directory migration in Settings.
- **Subscriptions & One-Click Incremental Sync**: Subscribe to X creators, Telegram channels, or web playlists; SQLite deduplication ensures zero duplicate downloads.
- **Local Media Vault Gallery**: Grid & List gallery to search, play directly, reveal in Windows Explorer (works across any custom or portable path), or prune archived entries.
- **System Efficiency**: Background clipboard URL detector, per-task bandwidth limit (`KB/s`), dynamic concurrency control, throttled SQLite progress persistence, proxy-routed local thumbnail cache (`http://mvproxy.localhost`), Windows System Tray close-to-tray background downloads, single-instance lock, desktop completion notifications, and optional post-queue Sleep / 60s Shutdown.
- **Bilingual & Adaptive**: Built-in **Chinese / English** switching, automatic **System / Light / Dark** Win11 Fluent theme, one-click Engine Manager (`yt-dlp`, `gallery-dl`, `ffmpeg`), and sanitized diagnostic log export.

---

## 🏗 Architecture

```mermaid
flowchart TB
    UI["React 19 + TypeScript + Tailwind v4\nFluent Win11 UI (ZH/EN · Light/Dark)"] <--> Rust["Tauri 2 Core (Rust · MIT)\nSQLite · DPAPI · Tray · Single-Instance · mvproxy · Scheduler"]
    Rust --> TG["tg-engine.exe (Go + gotd/td · Apache-2.0)\nMTProto v2 · QR/2FA · 512KB Chunk Resume · Full Dialog Pagination"]
    Rust --> YTDLP["yt-dlp.exe (Unlicense)\n1000+ Web Streams · Playlists · .m3u8/.mpd"]
    Rust --> GDL["gallery-dl.exe (GPL-2.0 External)\nX Creator Media · Previews · Orig Photos"]
    YTDLP --> FF["ffmpeg.exe (External)\nMuxing · Audio Extraction · GIF Palette"]
    GDL --> FF
```

---

## 📦 Windows Downloads & Verification

Visit the [GitHub Releases](https://github.com/victorjiax/media-download/releases) page to download the latest Windows x64 build. Every release is built transparently by GitHub Actions and includes `SHA256SUMS.txt`:

| Package | Description |
| :--- | :--- |
| **`MediaDownload_x.y.z_x64-setup.exe`** | Lightweight Windows NSIS Installer (Chinese/English wizard). Uses the in-app **Engine Manager** to download official `yt-dlp`, `gallery-dl`, and `ffmpeg` binaries on first launch. |
| **`MediaDownload_x.y.z_x64_portable_light.zip`** | Portable green build (`portable.flag` keeps database, encrypted credentials, cache, and engines inside `./config/` and downloads in `./downloads/`). |
| **`MediaDownload_x.y.z_x64_portable_full_offline.zip`** | Full offline portable bundle pre-populated with official unmodified `yt-dlp.exe`, `gallery-dl.exe`, and `ffmpeg.exe` inside `./config/engines/` plus third-party license notices. |

> **Windows SmartScreen Note**: Community open-source builds are not signed with a commercial EV certificate, so Windows Defender SmartScreen may display an "Unknown publisher" notice on first launch. Verify your download against `SHA256SUMS.txt` or review the public GitHub Actions workflow logs in this repository.

---

## 🚀 Quick Setup Guide

1. **Network Proxy (Automatic / Optional)**: MediaDownload automatically follows your Windows system proxy (e.g., Clash / v2rayN). You can also set an explicit proxy in **Settings → Proxy** (e.g., `socks5://127.0.0.1:7890`) and click **Test Connection**.
2. **External Engines (Lightweight Build)**: Click **One-Click Install Missing Engines** on the top banner (or in **Settings → Engine Manager**) to fetch `yt-dlp`, `gallery-dl`, and `ffmpeg`.
3. **X (Twitter) Cookie Auth**:
   - Open **Settings → X / Web Login & Cookie Auth**: use **Browser Direct Read** (launch your chosen browser to X login & test reading cookies — Firefox works directly), **Import `cookies.txt`** (drag-and-drop), or **Quick Token Paste** (`auth_token` + `ct0`, ideal for Windows Chrome/Edge 127+ ABE v20).
4. **Telegram Downloads**:
   - **Zero-Login**: Paste public Telegram post/channel links right away on the **Telegram** tab — no API key required! Manage fallback proxy/parser sites in Settings or inline.
   - **Optional MTProto Login** (for private `/c/` chats & `2GB/4GB` videos): Obtain your personal `api_id` and `api_hash` for free at [my.telegram.org](https://my.telegram.org), save them in Settings, and sign in via QR Code or Phone + 2FA.

---

## 🛠 Local Development

### Prerequisites
- **Node.js** 22+
- **Rust** stable toolchain (`rustup`)
- **Go** 1.26+ (for `sidecars/tg-engine`)
- On Windows: Microsoft C++ Build Tools & WebView2 (pre-installed on Windows 10/11)

### Build & Run

```bash
# 1. Clone and install frontend dependencies
git clone https://github.com/victorjiax/media-download.git
cd media-download
npm install

# 2. Test and build the Go Telegram MTProto sidecar (Windows x64)
cd sidecars/tg-engine
go test -v ./...
go build -ldflags="-s -w" -o ../../src-tauri/binaries/tg-engine-x86_64-pc-windows-msvc.exe .
cd ../..

# 3. Run Rust backend tests
cd src-tauri && cargo test && cd ..

# 4. Launch Tauri desktop app in development mode
npm run tauri dev

# 5. Build Windows NSIS installer locally
npm run tauri build -- --bundles nsis
```

---

## 📄 License & Disclaimer

- Source code is licensed under the **[MIT License](./LICENSE)**.
- Third-party open-source dependencies and external CLI tool licenses are documented in **[THIRD_PARTY_LICENSES.md](./THIRD_PARTY_LICENSES.md)**.
- Please review **[DISCLAIMER.md](./DISCLAIMER.md)** regarding personal archiving scope, copyright compliance, and DMCA notice procedures.
