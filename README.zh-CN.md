# MediaVault

<div align="center">

**简洁、高效、现代化的 Windows 桌面端个人媒体归档与离线下载工具，一站式支持 X (Twitter)、Telegram 与全网流媒体/音频。**

[![CI](https://github.com/victorjiax/media-download/actions/workflows/ci.yml/badge.svg)](https://github.com/victorjiax/media-download/actions/workflows/ci.yml)
[![Release](https://github.com/victorjiax/media-download/actions/workflows/release.yml/badge.svg)](https://github.com/victorjiax/media-download/releases)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](./LICENSE)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%2F11%20x64-0078D6.svg)](https://github.com/victorjiax/media-download/releases)

[English](./README.md) · [版本下载](https://github.com/victorjiax/media-download/releases) · [免责声明](./DISCLAIMER.md) · [第三方开源许可](./THIRD_PARTY_LICENSES.md) · [贡献指南](./CONTRIBUTING.md)

</div>

> **合规与免责提示**：MediaVault 是一款独立的开源**个人媒体离线归档与备份工具**，与 X Corp.、Telegram FZ-LLC、YouTube / Bilibili 及任何内容平台无任何关联；本软件**严禁且不支持**任何 DRM 加密流解密或付费墙绕过。使用前请完整阅读 [DISCLAIMER.md](./DISCLAIMER.md)。

---

## ✨ 核心功能亮点

### 1. X (Twitter) 博主采集与日期批量下载
- **可视化瀑布流与勾选下载**：按 `@用户名` 或主页链接获取博主全部原图（`?name=orig`）、高清视频与 GIF；支持视频时长角标、**大图灯箱预览（Lightbox）**与 **`Shift + 点击`** 区间连选。
- **历史博主侧栏**：自动记录采集过的博主，支持搜索筛选、按单个博主或「全部已拉取」一键切换视图、单条移除、两步防误触「清空历史」以及「清理当前预览列表」。
- **日期范围、单条推文与批量导入**：支持自定义日期范围与快捷周期（近30天/今年/全部）、开启**深度搜索模式**突破平台时间线游标上限、精准解析单条推文链接（`/status/<id>`），并支持**批量导入**多个博主/推文链接。
- **适配 Windows Chrome/Edge 127+ ABE 加密**：内置 `cookies.txt` 拖拽导入、免插件直填 `auth_token` + `ct0` 及 Firefox 直读三轨认证，全部敏感凭据经 **Windows DPAPI** 本地加密保管。
- **实用扩展**：支持 FFmpeg 将 X 动图转为真 `.gif`，以及可选同步导出推文正文与元数据（`.txt` + `.meta.json`）。

### 2. Telegram 群组 / 频道 / 链接高速下载（Go `gotd/td` MTProto v2）
- **免登录 / MTProto 双模式**：
  - **免登录轻量模式**：未登录时粘贴公开频道链接（`t.me/<channel>/<id>`）自动尝试网页预览小视频直提。
  - **MTProto 完整模式**：支持**真二维码扫码登录**或**手机号 + 验证码 + 两步验证（2FA）**，完整支持已加入的公开/私有群组、频道、话题群（Forum Topics）、**2GB / 4GB（Premium）大视频**及您有合法访问权限的受保护频道离线备份。
- **批量链接、区间与媒体组**：支持公开链接、私有群 `/c/` 链接、话题链接及 `100-150` 消息 ID 区间语法，自动补全同组媒体（Album）；支持全量分页索引（覆盖 200+ 对话与归档文件夹）。
- **真分片断点续传与防过期**：多 Worker 并行拉取 512KB 分片并持久化 `.mvresume` 位图（暂停恢复零重下），下载前自动刷新 `file_reference` 并内置 `FLOOD_WAIT` 智能退避。

### 3. 全网流媒体与音频提取（`yt-dlp` + `FFmpeg`）
- **覆盖 1000+ 非 DRM 网站与 `.m3u8` / `.mpd`**：支持 YouTube、Bilibili、TikTok、Instagram、Twitch、Vimeo 等主流站点及通用 HLS/DASH 流媒体地址，内置 YouTube 防 Bot 友好 Cookie 引导。
- **音视频自由组合与纯音频无损提取**：支持「视频 + 音频合并」（含 Muxed/HLS 自动回退）、「**仅提取音频**」（`M4A` / `MP3 320k` / `FLAC` / `WAV` + 嵌入封面与元数据）以及「同时保存视频与独立音频」，可选下载中/英 `.srt` 字幕。
- **播放列表、批量导入与直播录制**：自动展开播放列表/多 P 合集勾选下载、支持多链接**批量导入**、折叠面板支持自定义 `Referer` / `User-Agent`（防 `.m3u8` 403），直播流在 Windows 下通过 `CTRL_BREAK_EVENT` 优雅停止并完整封包 MP4。

### 4. Windows 现代化桌面体验
- **订阅与一键增量同步**：支持订阅 X 博主、Telegram 频道与网页播放列表，基于 SQLite 本地去重库实现零重复增量同步。
- **本地归档库画廊（Vault）**：在软件内按平台与关键词检索全部已下载文件，支持一键播放、在资源管理器定位或清理记录。
- **效率与系统集成**：后台剪贴板自动识别浮窗、单任务限速（`KB/s`）、动态并发调控、SQLite 3 秒节流落盘、代理穿透缩略图本地缓存（`http://mvproxy.localhost`）、关闭最小化到 Windows 系统托盘、单实例防冲突锁、完成系统通知与可选完成后自动休眠 / 60 秒关机。
- **开箱即用**：内置中/英双语切换、跟随 Windows 暗/亮色 Fluent 主题、三大外部引擎（`yt-dlp` / `gallery-dl` / `ffmpeg`）一键在线安装/热更新，以及自动脱敏的诊断日志导出。

---

## 📦 Windows 安装包与便携版下载

前往 [Releases 页面](https://github.com/victorjiax/media-download/releases) 下载最新 Windows x64 构建产物（全部由 GitHub Actions 公开透明构建并附带 `SHA256SUMS.txt`）：

| 分发版本 | 说明 |
| :--- | :--- |
| **`MediaVault_x.y.z_x64-setup.exe`** | 轻量级 Windows NSIS 安装包（支持中/英文安装向导），首次启动可通过内置「引擎管理器」一键在线拉取 `yt-dlp`、`gallery-dl` 与 `ffmpeg`。 |
| **`MediaVault_x.y.z_x64_portable_light.zip`** | 绿色免安装轻量便携版（内置 `portable.flag`，数据库、加密凭据、缓存与引擎均保存在程序同级 `./data/` 目录，不写注册表）。 |
| **`MediaVault_x.y.z_x64_portable_full_offline.zip`** | 全量离线开箱便携版（内置官方未修改的 `yt-dlp.exe`、`gallery-dl.exe`、`ffmpeg.exe` 与第三方开源许可说明）。 |

> **Windows SmartScreen 提示说明**：开源社区构建未购买昂贵的商业 EV 代码签名证书，首次运行可能弹出“Windows 已保护你的电脑”蓝色提示。您可通过 `SHA256SUMS.txt` 核验文件 SHA-256 哈希或查看本仓库公开的 GitHub Actions 构建日志确认文件真实性。

---

## 🚀 3 分钟上手配置

1. **配置网络代理（如需）**：在「设置 → 网络代理」填入本地代理（如 `socks5://127.0.0.1:7890`）并点击「测试连通性」。
2. **初始化外部引擎（轻量版）**：首次进入点击顶部横幅「一键初始化全部缺失引擎」，自动下载并解压 `yt-dlp`、`gallery-dl`、`ffmpeg`。
3. **配置 X Cookie**：
   - 推荐将浏览器插件（如 *Get cookies.txt LOCALLY*）导出的 `cookies.txt` 直接拖入设置页虚线框，或直接粘贴 `auth_token` + `ct0`（可完美绕开 Windows 新版 Chrome/Edge 127+ 的 App-Bound Encryption 加密锁）；如使用 Firefox 亦可直接选择直读。
4. **配置 Telegram MTProto**：
   - 前往 [my.telegram.org](https://my.telegram.org) 免费申请个人 `api_id` 与 `api_hash`（开源版绝不硬编码开发者密钥）。
   - 填入「设置 → Telegram MTProto API 凭证」并保存，随后在 Telegram 页点击「登录 Telegram」扫码即可。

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
