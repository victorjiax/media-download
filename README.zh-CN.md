# MediaDownload

<div align="center">

**简洁、高效、现代化的 Windows 桌面端个人媒体归档与离线下载工具，一站式支持 X (Twitter)、Telegram 与全网流媒体/音频。**

[![CI](https://github.com/victorjiax/media-download/actions/workflows/ci.yml/badge.svg)](https://github.com/victorjiax/media-download/actions/workflows/ci.yml)
[![Release](https://github.com/victorjiax/media-download/actions/workflows/release.yml/badge.svg)](https://github.com/victorjiax/media-download/releases)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](./LICENSE)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%2F11%20x64-0078D6.svg)](https://github.com/victorjiax/media-download/releases)

[English](./README.md) · [版本下载](https://github.com/victorjiax/media-download/releases) · [免责声明](./DISCLAIMER.md) · [第三方开源许可](./THIRD_PARTY_LICENSES.md) · [贡献指南](./CONTRIBUTING.md)

</div>

> **合规与免责提示**：MediaDownload 是一款独立的开源**个人媒体离线归档与备份工具**，与 X Corp.、Telegram FZ-LLC、YouTube / Bilibili 及任何内容平台无任何关联；本软件**严禁且不支持**任何 DRM 加密流解密或付费墙绕过。使用前请完整阅读 [DISCLAIMER.md](./DISCLAIMER.md)。

---

## ✨ 核心功能亮点

### 1. X 下载（博主采集与日期批量下载）
- **可视化预览视图 / 列表视图**：按 `@用户名` 或主页链接获取博主全部原图、高清 MP4/HLS 视频与 GIF；支持完整缩略图预览、博主头像、视频时长角标、**大图灯箱预览（Lightbox）**与 **`Shift + 点击`** 区间连选。
- **历史博主侧栏**：自动记录采集过的博主，支持搜索筛选、按单个博主或「全部已拉取」一键切换视图、单条移除、两步防误触「清空历史」以及「清理当前预览列表」。
- **日期范围、单条推文与批量导入**：支持自定义日期范围与快捷周期（近30天/今年/全部）、开启**深度搜索模式**突破平台时间线游标上限、精准解析单条推文链接（`/status/<id>`），并支持**批量导入**多个博主/推文链接。
- **三标签页 Windows 友好 Cookie 认证**：拆分为「浏览器登录直读（一键拉起对应浏览器打开 X 登录页 + 一键测试读取 Cookie）」「导入 `cookies.txt`」「Token 快捷粘贴（`auth_token` + `ct0`）」，优雅适配 Windows Chrome/Edge 127+ ABE v20 加密锁，全部凭据经 **Windows DPAPI** 本地加密保管。
- **实用扩展**：自动跟随 Windows 系统代理（Clash / v2rayN 无需重复填写），支持 FFmpeg 将 X 动图转为真 `.gif`，以及可选同步导出推文正文与元数据（`.txt` + `.meta.json`）。

### 2. Telegram 下载（免登录直连 + 备选代理网站 + MTProto v2）
- **免登录 / 免 API 轻量直连（默认开箱即用）**：无需申请个人 API 或登录，直接粘贴公开频道单条链接（`t.me/<channel>/<id>`）、区间链接（`100-105`）或公开频道（`@channel`）即可可视化预览并勾选下载图片、相册、GIF 与 `≤ ~20MB` 预览视频。
- **免登录备选代理 / 解析网站**：默认内置 3 个代理/解析站点并支持手动增删改；镜像站点在应用内自动重试，遇 `>20MB` 大视频或直连失败时自动弹出备选网站面板，点击即自动复制 TG 链接并在浏览器打开。
- **可选 MTProto v2 完整模式**：支持**真二维码扫码登录**或**手机号 + 验证码 + 两步验证（2FA）**，完整支持已加入的公开/私有群组、频道、话题群（Forum Topics）、**2GB / 4GB（Premium）大视频**及您有合法访问权限的受保护频道离线备份，内置 512KB 真分片断点续传（`.mvresume`）与 `FLOOD_WAIT` 智能退避。

### 3. 全网流媒体与音频提取（`yt-dlp` + `FFmpeg`）
- **覆盖 1000+ 非 DRM 网站与 `.m3u8` / `.mpd`**：支持 YouTube、Bilibili、TikTok、Instagram、Twitch、Vimeo 等主流站点及通用 HLS/DASH 流媒体地址，解析过程支持一键停止取消。
- **音视频自由组合与纯音频无损提取**：支持「视频 + 音频合并」（含 Muxed/HLS 自动回退）、「**仅提取音频**」（`M4A` / `MP3 320k` / `FLAC` / `WAV` + 嵌入封面与元数据）以及「同时保存视频与独立音频」，可选下载中/英 `.srt` 字幕。
- **播放列表、批量导入与直播录制**：自动展开播放列表/多 P 合集勾选下载、支持多链接**批量导入**、折叠面板支持自定义 `Referer` / `User-Agent`（防 `.m3u8` 403），直播流在 Windows 下通过 `CTRL_BREAK_EVENT` 优雅停止并完整封包 MP4。

### 4. Windows 现代化桌面体验
- **便携版独立本地配置目录**：便携版默认将数据库、加密凭据、缓存与引擎保存在程序同级 **`./config/`**，默认下载保存在 **`./downloads/`**；支持在设置页一键打开或更改并自动迁移配置目录。
- **订阅与一键增量同步**：支持订阅 X 博主、Telegram 频道与网页播放列表，基于 SQLite 本地去重库实现零重复增量同步。
- **本地归档库画廊（Vault）**：支持预览视图 / 列表视图按平台与关键词检索全部已下载文件，一键播放、在资源管理器定位（兼容任意自定义/便携目录）或清理记录。
- **效率与系统集成**：后台剪贴板自动识别浮窗、单任务限速（`KB/s`）、动态并发调控、SQLite 3 秒节流落盘、系统代理穿透缩略图本地缓存（`http://mvproxy.localhost`）、关闭最小化到 Windows 系统托盘、单实例防冲突锁、完成系统通知与可选完成后自动休眠 / 60 秒关机。
- **开箱即用**：内置中/英双语切换、跟随 Windows 暗/亮色 Fluent 主题、三大外部引擎（`yt-dlp` / `gallery-dl` / `ffmpeg`）一键在线安装/热更新，以及自动脱敏的诊断日志导出。

---

## 📦 Windows 安装包与便携版下载

前往 [Releases 页面](https://github.com/victorjiax/media-download/releases) 下载最新 Windows x64 构建产物（全部由 GitHub Actions 公开透明构建并附带 `SHA256SUMS.txt`）：

| 分发版本 | 说明 |
| :--- | :--- |
| **`MediaDownload_x.y.z_x64-setup.exe`** | 轻量级 Windows NSIS 安装包（支持中/英文安装向导），首次启动可通过内置「引擎管理器」一键在线拉取 `yt-dlp`、`gallery-dl` 与 `ffmpeg`。 |
| **`MediaDownload_x.y.z_x64_portable_light.zip`** | 绿色免安装轻量便携版（内置 `portable.flag`，所有配置、数据库、加密凭据与引擎保存在同级 `./config/`，下载默认保存于 `./downloads/`，不写注册表）。 |
| **`MediaDownload_x.y.z_x64_portable_full_offline.zip`** | 全量离线开箱便携版（已在 `./config/engines/` 内置官方未修改的 `yt-dlp.exe`、`gallery-dl.exe`、`ffmpeg.exe` 与第三方开源许可说明）。 |

> **Windows SmartScreen 提示说明**：开源社区构建未购买昂贵的商业 EV 代码签名证书，首次运行可能弹出“Windows 已保护你的电脑”蓝色提示。您可通过 `SHA256SUMS.txt` 核验文件 SHA-256 哈希或查看本仓库公开的 GitHub Actions 构建日志确认文件真实性。

---

## 🚀 3 分钟上手配置

1. **网络代理（自动跟随 / 可选手动）**：MediaDownload 自动读取 Windows 系统代理（如 Clash / v2rayN）；如需单独指定，在「设置 → 网络代理」填入（如 `socks5://127.0.0.1:7890`）并测试连通即可。
2. **初始化外部引擎（轻量版）**：首次进入点击顶部横幅「一键初始化全部缺失引擎」，自动下载并解压 `yt-dlp`、`gallery-dl`、`ffmpeg`。
3. **配置 X Cookie**：
   - 在「设置 → X / 网页登录与 Cookie 认证」中按需选择：**浏览器登录直读**（一键打开对应浏览器登录 X 并测试读取，Firefox 支持直读）、**导入 `cookies.txt`**（拖拽导入），或 **Token 快捷粘贴**（填入 `auth_token` + `ct0`，绕过 Chrome/Edge 127+ ABE 加密锁）。
4. **Telegram 下载**：
   - **免登录直用**：进入 Telegram 页即可直接粘贴公开频道/单条链接解析预览与下载，无需任何 API 凭证；失败时可一键跳转到免登录备选代理/解析网站。
   - **可选 MTProto 登录**（私有群 `/c/` 及 `2GB/4GB` 大文件）：前往 [my.telegram.org](https://my.telegram.org) 免费申请个人 `api_id` 与 `api_hash` 填入设置页，再扫码登录即可。

---

## 🛠 本地源码构建

```bash
# 1. 克隆仓库并安装前端依赖
git clone https://github.com/victorjiax/media-download.git
cd media-download
npm install

# 2. 测试并编译 Go Telegram MTProto Sidecar（Windows x64）
cd sidecars/tg-engine
go test -v ./...
go build -ldflags="-s -w" -o ../../src-tauri/binaries/tg-engine-x86_64-pc-windows-msvc.exe .
cd ../..

# 3. 运行 Rust 单元测试
cd src-tauri && cargo test && cd ..

# 4. 启动本地开发预览
npm run tauri dev

# 5. 构建 Windows NSIS 安装包
npm run tauri build -- --bundles nsis
```

---

## 📄 开源协议与免责

- 本项目源码采用 **[MIT License](./LICENSE)** 开源。
- 所有第三方依赖与外部命令行工具许可归属详见 **[THIRD_PARTY_LICENSES.md](./THIRD_PARTY_LICENSES.md)**。
- 合法归档范围与免责条款请查阅 **[DISCLAIMER.md](./DISCLAIMER.md)**。
