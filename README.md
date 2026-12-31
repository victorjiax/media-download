<div align="center">

<img src="./docs/images/hero-banner.jpg" alt="MediaDownload Banner" width="100%" />

# MediaDownload

**A clean, fast, modern Windows desktop personal media archiver for X (Twitter), Telegram, and universal web streams.**

[![CI](https://github.com/victorjiax/media-download/actions/workflows/ci.yml/badge.svg)](https://github.com/victorjiax/media-download/actions/workflows/ci.yml)
[![Release](https://github.com/victorjiax/media-download/actions/workflows/release.yml/badge.svg)](https://github.com/victorjiax/media-download/releases)
[![Latest Version](https://img.shields.io/github/v/release/victorjiax/media-download?color=38bdf8&label=Latest)](https://github.com/victorjiax/media-download/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/victorjiax/media-download/total?color=22c55e)](https://github.com/victorjiax/media-download/releases)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](./LICENSE)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%2F11%20x64-0078D6.svg)](https://github.com/victorjiax/media-download/releases)

[简体中文](./README.zh-CN.md) · [Releases](https://github.com/victorjiax/media-download/releases) · [Changelog](./CHANGELOG.md) · [Legal Disclaimer](./DISCLAIMER.md) · [Third-Party Licenses](./THIRD_PARTY_LICENSES.md) · [Contributing](./CONTRIBUTING.md)

[Interface Previews](#-interface-previews) · [Capabilities Matrix](#-capabilities-at-a-glance) · [Downloads](#-windows-downloads--verification) · [Quick Start](#-quick-start-guide) · [Architecture](#-architecture--auto-update-flow) · [FAQ](#-faq--troubleshooting)

</div>

> **Compliance Notice**: MediaDownload is an independent open-source **personal media archiver and offline backup tool**. It is **not** affiliated with X Corp., Telegram FZ-LLC, YouTube/Google LLC, or any media platform, and it **does not** decrypt DRM-protected streams or bypass paywalls. Please review [DISCLAIMER.md](./DISCLAIMER.md) before using or distributing this software.

---

## 🖼️ Interface Previews (Real App Screenshots)

### 1. X Downloader — Visual Grid / List, History Creators & Date-Range Archiving
<p align="center">
  <img src="./docs/images/ui-x-downloader.png" alt="MediaDownload X Downloader Interface" width="96%" />
</p>

> Browse fetched creators in the left **History Creators** sidebar (with avatars, counts, search, and one-click switching), filter by date range or media type (`Image` / `Video` / `GIF`), toggle **Grid Preview** or **List View**, inspect full-size media in **Lightbox**, and use **`Shift + Click`** range selection to queue downloads.

### 2. Telegram Downloader — Zero-Login Guest Mode & Fallback Proxy Sites
<p align="center">
  <img src="./docs/images/ui-telegram-guest.png" alt="MediaDownload Telegram Guest Mode Interface" width="96%" />
</p>

> Works **out of the box without login or API keys**: paste public channel posts (`t.me/channel/123`), ranges (`100-105`), or public channels (`@channel`) to preview and selectively download photos, albums, and `≤20MB` preview videos. When a video exceeds the preview cap or direct access fails, **Fallback Proxy / Parser Sites** appear automatically — clicking any site auto-copies the link and opens it in your browser. Optional **MTProto v2** login unlocks private `/c/` chats and `2GB/4GB` files.

### 3. Settings — 3-Tab Cookie Auth, Portable `./config`, Engine Manager & Auto-Updater
<p align="center">
  <img src="./docs/images/ui-settings-auth.png" alt="MediaDownload 3-Tab Cookie Auth & Telegram Proxies" width="96%" />
</p>
<p align="center">
  <img src="./docs/images/ui-settings-updater.png" alt="MediaDownload Engine Manager & Startup Auto-Updater" width="96%" />
</p>

> Dedicated 3-tab cookie authentication (**Browser Direct Read** with one-click browser launch & cookie test, **Import `cookies.txt`**, and **Quick Token Paste** for Windows Chrome/Edge v20 ABE), **Portable `./config`** one-click directory migration, one-click **Engine Manager**, and **Startup Auto-Updater** with GitHub Direct → Acceleration Proxy Mirrors fallback (`ghfast.top` / `gh-proxy.com` + custom mirrors).

---

## ✨ Capabilities at a Glance

| Module | Key Capabilities | Login / API Required? |
| :--- | :--- | :--- |
| **𝕏 X Downloader** | Full creator gallery (`?name=orig` photos, HD MP4/HLS videos, GIFs), single tweet URLs, date ranges + Deep Search, History Creators sidebar, Grid/List + Lightbox, `Shift+Click`, optional `.gif` conversion & `.txt`/`.json` metadata export | Optional Cookie (3-tab auth: Firefox direct / `cookies.txt` / `auth_token`+`ct0`) |
| **✈️ Telegram (Guest Mode)** | Public post links, `100-105` ranges, `@channel` feeds, photo & multi-photo album extraction, `≤20MB` preview videos, **3 built-in + custom fallback proxy/parser sites** | **None (Zero-Login / Zero-API)** |
| **✈️ Telegram (MTProto v2)** | Go `gotd/td` sidecar, QR Code & Phone + 2FA sign-in, private `/c/` chats, Forum Topics, content-protected chats you can view, **2GB / 4GB** files, 512KB `.mvresume` chunk resume, album expansion | Personal `api_id` / `api_hash` from `my.telegram.org` |
| **🌐 Web Streams & Audio** | 1,000+ non-DRM sites (YouTube, Bilibili, TikTok, Instagram, Twitch, etc.) & `.m3u8`/`.mpd`, Video+Audio merge, **Audio Only** (`M4A`/`MP3`/`FLAC`/`WAV`), playlists, batch import, cancelable inspection, graceful livestream stop | Optional cookies for HD login streams |
| **⚙️ Desktop & Automation** | **Startup Auto-Updater** (GitHub Direct → proxy mirrors → SHA-256 → auto-replace & restart), Portable `./config` + `./downloads`, Windows system proxy auto-detection (Clash/v2rayN), Subscriptions incremental sync, Local Vault gallery, Clipboard watcher, System Tray, DPAPI credential encryption | Built-in |

---

## 📦 Windows Downloads & Verification

Download the latest Windows x64 release from **[GitHub Releases](https://github.com/victorjiax/media-download/releases/latest)**. Every release is built transparently by GitHub Actions and ships with `SHA256SUMS.txt` and `latest.json`:

| Package | Best For | Config & Data Location | External Engines Included? |
| :--- | :--- | :--- | :--- |
| **`MediaDownload_x.y.z_x64-setup.exe`** | Standard Windows install (Start Menu + Uninstall) | `%APPDATA%\MediaDownload\` | One-click in-app install (with GitHub proxy fallback) |
| **`MediaDownload_x.y.z_x64_portable_light.zip`** | Lightweight green / USB portable use | `./config/` & `./downloads/` beside `.exe` | One-click in-app install (with GitHub proxy fallback) |
| **`MediaDownload_x.y.z_x64_portable_full_offline.zip`** | Air-gapped / zero-setup instant launch | `./config/` & `./downloads/` beside `.exe` | **Pre-bundled** (`yt-dlp.exe`, `gallery-dl.exe`, `ffmpeg.exe`) |

> [!TIP]
> **Windows SmartScreen First-Run Note**: Because this is a free open-source personal tool without a commercial EV code-signing certificate, Windows Defender SmartScreen may show *"Windows protected your PC"* on first launch. Click **"More info → Run anyway"** to proceed. Every release is built transparently via GitHub Actions and can be verified against `SHA256SUMS.txt` using `Get-FileHash <file> -Algorithm SHA256`.

---

## 🚀 Quick Start Guide

1. **Network Proxy (Automatic)**: MediaDownload automatically detects and forwards your Windows system proxy (e.g., Clash / v2rayN) to all sub-engines. You can also set an explicit proxy under **Settings → Proxy** (e.g., `socks5://127.0.0.1:7890`) and click **Test Connection**.
2. **External Engines (Lightweight Builds)**: Click **One-Click Install Missing Engines** on the top banner (or in **Settings → Engine Manager**). Downloads for `yt-dlp`, `gallery-dl`, and `ffmpeg` automatically fall back to configured GitHub proxy mirrors if direct GitHub is unreachable.
3. **X (Twitter) Auth**: Open **Settings → X / Web Login & Cookie Auth**:
   - **Pull from Browser**: Pick Firefox (recommended), Chrome, or Edge → click **Launch Browser to X Login** → **Pull & Save Cookies** to verify `auth_token` and encrypt-persist cookies via Windows DPAPI.
   - **Import `cookies.txt`** or **Quick Token Paste (`auth_token` + `ct0`)**: Recommended for Windows Chrome/Edge 127+ (bypasses App-Bound Encryption v20).
4. **Telegram Downloads**:
   - **Zero-Login**: Open the **Telegram** tab and paste public links directly — no API setup required.
   - **Full MTProto (Optional)**: For private `/c/` chats or `2GB/4GB` videos, obtain your personal `api_id` & `api_hash` at [my.telegram.org](https://my.telegram.org), save them in Settings, and sign in via QR Code.

---

## 🏗️ Architecture & Auto-Update Flow

### System Architecture
```mermaid
flowchart TB
    UI["React 19 + TypeScript + Tailwind v4\nWin11 Fluent UI (ZH/EN · Light/Dark)"] <--> Rust["Tauri 2 Core (Rust · MIT)\nSQLite · DPAPI · mvproxy · Scheduler · Auto-Updater · Tray"]
    Rust --> TG["tg-engine.exe (Go + gotd/td · Apache-2.0)\nMTProto v2 · QR/2FA · 512KB Chunk Resume"]
    Rust --> YTDLP["yt-dlp.exe (Unlicense)\n1000+ Web Streams · Playlists · .m3u8/.mpd"]
    Rust --> GDL["gallery-dl.exe (GPL-2.0 External)\nX Creator Galleries · Video Previews · Orig Photos"]
    YTDLP --> FF["ffmpeg.exe (External)\nMuxing · Audio Extraction · GIF Palette"]
    GDL --> FF
```

### Startup Auto-Updater & Proxy Fallback Flow
```mermaid
flowchart LR
    Start["App Launch"] --> Direct["1. Check GitHub Direct\n(latest.json / Releases API)"]
    Direct -- "Reachable" --> Compare{"Newer Version?"}
    Direct -- "Blocked / Timeout" --> Mirrors["2. Auto-Fallback Proxy Mirrors\n(ghfast.top → gh-proxy.com → Custom)"]
    Mirrors --> Compare
    Compare -- "Yes" --> Modal["Prompt User Modal"]
    Modal -- "Update Now" --> DL["Download via Winning Channel\n+ SHA-256 Verification"]
    DL --> Replace["Stop Tasks & tg-engine → Delete Old Binaries\n→ Replace (Preserve ./config) → Relaunch"]
```

---

## 📁 Repository Structure

```text
media-download/
├── src/                         # React 19 + TypeScript + Tailwind v4 frontend
│   ├── i18n/                    # Bilingual dictionaries (zh.ts / en.ts)
│   ├── lib/                     # Tauri IPC client & formatting utilities
│   ├── pages/                   # XPage, TelegramPage, WebStreamPage, QueuePage, VaultPage, SettingsPage
│   └── types/                   # Shared TypeScript interfaces matching Rust serde schemas
├── src-tauri/                   # Tauri 2 Rust backend (17 unit tests)
│   ├── src/
│   │   ├── config.rs            # Portable ./config resolution, migration & Windows DPAPI secrets
│   │   ├── updater.rs           # Startup auto-updater, proxy fallback, SHA-256 & self-replace script
│   │   ├── x_adapter.rs         # gallery-dl JSON parser, preview poster binding & cookie probe
│   │   ├── tg_adapter.rs        # Zero-login guest parser, mirror fallback & Go sidecar RPC bridge
│   │   ├── web_adapter.rs       # Cancelable yt-dlp track/playlist inspector
│   │   ├── scheduler.rs         # Streaming HTTP + yt-dlp + MTProto concurrent download scheduler
│   │   ├── proxy_media.rs       # System-proxy HTTP clients, SSRF guard & mvproxy thumbnail cache
│   │   └── engines.rs           # One-click engine installer with GitHub proxy mirror fallback
│   └── tauri.conf.json          # App identity, window & NSIS bundler config
├── sidecars/tg-engine/          # Go MTProto v2 sidecar (gotd/td, 10 tests)
├── docs/images/                 # README visual banner & UI preview graphics
└── .github/workflows/           # CI (Ubuntu + Windows) & Release Windows Builds (latest.json + SHA256SUMS)
```

---

## ❓ FAQ & Troubleshooting

<details>
<summary><b>1. Windows Defender SmartScreen shows "Unknown publisher" on first launch</b></summary>

Community open-source releases are not signed with a commercial EV code-signing certificate. You can verify file integrity against `SHA256SUMS.txt` on the Releases page or inspect the public GitHub Actions build logs in this repository.
</details>

<details>
<summary><b>2. Chrome / Edge direct cookie reading fails with App-Bound Encryption (v20)</b></summary>

Windows Chrome/Edge 127+ encrypts cookies using an OS-level `v20` key that blocks external decryption. Switch to the **Import `cookies.txt`** tab (using *Get cookies.txt LOCALLY*) or **Quick Token Paste** (`auth_token` + `ct0`), or use **Firefox** for direct reading.
</details>

<details>
<summary><b>3. How does Portable mode keep my settings when updating or moving to another PC?</b></summary>

Portable builds contain `portable.flag`, storing all settings, SQLite history, encrypted secrets, and engines inside `./config/` and downloads inside `./downloads/`. During automatic self-updates, MediaDownload deletes and replaces only the application binaries (`MediaDownload.exe`, `tg-engine.exe`, docs) and **never overwrites `./config/` or `./downloads/`**.
</details>

<details>
<summary><b>4. Why can't Telegram Guest Mode download a 500MB video or a private `/c/` link?</b></summary>

Telegram's public web preview limits direct video streams to ~20MB and restricts private `/c/` channels to authenticated members. MediaDownload automatically displays clickable **Fallback Proxy / Parser Sites** for public links; for private groups or `2GB/4GB` videos, sign in once via **MTProto**.
</details>

---

## 🛠️ Local Development

### Prerequisites
- **Node.js** 22+ · **Rust** stable (`rustup`) · **Go** 1.26+
- On Windows: Microsoft C++ Build Tools & WebView2 (pre-installed on Windows 10/11)

```bash
# 1. Clone & install frontend dependencies
git clone https://github.com/victorjiax/media-download.git
cd media-download
npm install

# 2. Test & build Go Telegram MTProto sidecar (Windows x64)
cd sidecars/tg-engine
go test -v ./...
go build -ldflags="-s -w" -o ../../src-tauri/binaries/tg-engine-x86_64-pc-windows-msvc.exe .
cd ../..

# 3. Run Rust backend tests & frontend typecheck
(cd src-tauri && cargo test)
npm run typecheck && npm run build

# 4. Run in development mode or build Windows NSIS installer
npm run tauri dev
npm run tauri build -- --bundles nsis
```

---

## 📄 License & Disclaimer

- Source code is licensed under the **[MIT License](./LICENSE)**.
- Third-party dependencies and external CLI licenses are listed in **[THIRD_PARTY_LICENSES.md](./THIRD_PARTY_LICENSES.md)**.
- See **[DISCLAIMER.md](./DISCLAIMER.md)** for personal archiving scope, copyright compliance, and DMCA notice procedures.
