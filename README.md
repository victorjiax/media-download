# MediaVault

**A clean, fast, modern Windows desktop personal media archiver for X (Twitter), Telegram, and universal web streams.**

[简体中文](./README.zh-CN.md) | [Legal Disclaimer](./DISCLAIMER.md) | [Third-Party Licenses](./THIRD_PARTY_LICENSES.md)

> **Important Notice**: MediaVault is an open-source personal archiving & offline backup tool. It does **not** decrypt DRM-protected streams and is not affiliated with X Corp., Telegram FZ-LLC, or any video platform. Please review [DISCLAIMER.md](./DISCLAIMER.md) before use.

## Key Features

- **X (Twitter) Creator Archiver**:
  - Fetch full creator media (original-resolution images, HD videos, GIFs) with visual grid preview & selective batch download.
  - **History Creators Sidebar**: Quickly switch between previously fetched creators, filter by creator, remove single entries, clear history, or clear the current preview list.
  - Date-range filtering (standard timeline cutoff + Deep Search mode to bypass older timeline cursor caps), optional FFmpeg MP4-to-true-GIF conversion, and optional `.txt`/`.json` tweet metadata export.
  - Windows Chrome/Edge 127+ App-Bound Encryption (ABE v20)-aware authentication: supports encrypted `cookies.txt` import, quick `auth_token` + `ct0` paste, or direct Firefox cookie read (encrypted locally with Windows DPAPI).
- **Telegram Group, Channel & Link Archiver (Go `gotd/td` MTProto v2)**:
  - **Dual-Mode**: Guest preview fallback for small public channel links (`t.me/<channel>/<id>`), plus full MTProto v2 login (QR Code or Phone + Code + 2FA) for joined public/private groups, channels, forum topics, large 2GB/4GB videos, and content-protected chats you are authorized to view.
  - Batch link & range parser (`t.me/c/<id>/<msg>`, `100-150` ranges, automatic Album expansion).
  - Multi-worker parallel chunk downloads with automatic `file_reference` refresh and `FLOOD_WAIT` backoff.
- **Universal Web Streams & Audio Extraction (`yt-dlp` + `FFmpeg`)**:
  - Supports 1,000+ non-DRM websites (YouTube, Bilibili, TikTok, Instagram, Twitch, Vimeo, etc.) and direct `.m3u8` / `.mpd` streams.
  - Playlist / multi-part expansion checklist, video + audio merge, **audio-only extraction** (M4A / MP3 / FLAC / WAV with embedded cover & metadata), simultaneous video + audio output, custom `Referer` / `User-Agent` headers (anti-403), and graceful livestream stop finalization.
- **Desktop Efficiency**:
  - Subscriptions & one-click incremental sync (SQLite deduplication archive).
  - Optional background clipboard URL detector with quick floating prompt.
  - Windows System Tray close-to-tray downloads, single-instance lock, proxy-routed local thumbnail cache (`mvproxy://`), bilingual Chinese/English UI, and automatic Light/Dark theme.
  - One-click sanitized diagnostic log export (automatically scrubs cookies, tokens, API hashes, and phone numbers).

## Windows Releases & SmartScreen Transparency

Each GitHub Release publishes verifiable artifacts built directly by GitHub Actions along with `SHA256SUMS.txt`:

1. **`MediaVault_x.y.z_x64-setup.exe`** — Lightweight NSIS installer (downloads `yt-dlp`/`gallery-dl` on demand via in-app Engine Manager).
2. **`MediaVault_x.y.z_x64_portable_light.zip`** — Portable green build (`portable.flag` keeps all data in `./data/`).
3. **`MediaVault_x.y.z_x64_portable_full_offline.zip`** — Full offline portable bundle with official `yt-dlp`, `gallery-dl`, and `ffmpeg` binaries + third-party license notices.

> Because open-source community builds are not signed with a commercial EV certificate, Windows SmartScreen may show an unrecognized-app prompt on first launch. You can verify the file hash against `SHA256SUMS.txt` or inspect the public GitHub Actions build logs.

## Architecture

- **Desktop Core**: Tauri 2 (Rust) + SQLite (`rusqlite`) + Windows DPAPI
- **Frontend**: React 19 + TypeScript + Tailwind CSS v4
- **Telegram Sidecar**: Self-contained Go binary (`sidecars/tg-engine`) using `gotd/td` (Apache-2.0)

## Development

```bash
# 1. Install frontend dependencies
npm install

# 2. Build Go Telegram sidecar for your host OS
cd sidecars/tg-engine
go test ./...
go build -ldflags="-s -w" -o ../../src-tauri/binaries/tg-engine-x86_64-pc-windows-msvc.exe .

# 3. Run Tauri dev app
cd ../..
npm run tauri dev
```

## License

MIT License — see [LICENSE](./LICENSE).
