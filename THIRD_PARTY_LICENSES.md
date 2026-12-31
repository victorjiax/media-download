# Third-Party Open-Source Licenses

MediaDownload's own source code (Rust Tauri host, React TypeScript UI, and the `sidecars/tg-engine` Go sidecar) is licensed under the **MIT License**.

MediaDownload interacts with or depends on the following open-source projects:

| Component | Usage Mode | License | Upstream Repository |
| :--- | :--- | :--- | :--- |
| **Tauri 2** | Rust desktop framework (linked) | MIT / Apache-2.0 | https://github.com/tauri-apps/tauri |
| **React / Tailwind CSS / Lucide** | Frontend UI (bundled) | MIT / ISC | https://github.com/facebook/react |
| **gotd/td** | Go MTProto v2 library in `tg-engine` | Apache-2.0 | https://github.com/gotd/td |
| **rusqlite** | Embedded SQLite engine | MIT | https://github.com/rusqlite/rusqlite |
| **yt-dlp** | External CLI binary (invoked via IPC; downloaded by Engine Manager or bundled in Full Offline release) | Unlicense | https://github.com/yt-dlp/yt-dlp |
| **gallery-dl** | External CLI binary (invoked via IPC; downloaded by Engine Manager or bundled in Full Offline release) | GPL-2.0 | https://github.com/mikf/gallery-dl |
| **FFmpeg** | External CLI binary (invoked via IPC; downloaded by user or bundled in Full Offline release) | LGPL-2.1+ / GPL-2.0+ | https://ffmpeg.org/ |

### External Binary Distribution Note

- **Lightweight Installer & Portable Light builds** do **not** bundle `yt-dlp`, `gallery-dl`, or `ffmpeg`; users download official unmodified upstream releases directly via the in-app Engine Manager or point to local binaries.
- **Full Offline Portable builds** include unmodified upstream binaries solely as separate executables invoked over standard process boundaries, accompanied by this notice and upstream source links in full compliance with their respective licenses.
