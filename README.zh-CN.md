# MediaVault

**简洁、高效、现代化的 Windows 桌面端个人媒体归档与离线下载工具，支持 X (Twitter)、Telegram 与全网流媒体/音频。**

[English](./README.md) | [免责声明与合规规范](./DISCLAIMER.md) | [第三方开源许可](./THIRD_PARTY_LICENSES.md)

> **合规提示**：MediaVault 是一款开源的个人媒体离线归档备份工具，与 X Corp.、Telegram FZ-LLC 及各视频平台无任何关联；**严禁且不支持**任何 DRM 加密流解密或付费墙绕过。使用前请务必阅读 [DISCLAIMER.md](./DISCLAIMER.md)。

## 核心能力

- **X (Twitter) 博主采集与日期批量下载**
  - 按 `@用户名` 或主页链接拉取全部图文、高清视频、GIF，支持可视化瀑布流勾选下载或按日期范围一键全量入队。
  - **历史博主面板**：自动记录拉取过的博主，支持按博主快速切换视角、搜索筛选、单条移除、清空历史及一键清理当前预览列表。
  - 支持时间线截断与深度搜索模式（应对平台游标上限），支持原图 `name=orig`、GIF 转真 `.gif` 及同步导出推文 `.txt`/`.json` 元数据。
  - **适配 Windows Chrome/Edge 127+ ABE 加密机制**：支持本地 DPAPI 加密导入 `cookies.txt`、免插件直填 `auth_token` + `ct0` 或直读 Firefox Cookie。
- **Telegram 群组 / 频道 / 链接下载（Go `gotd/td` MTProto v2）**
  - **双模式自动衔接**：未登录时支持尝试公开频道小视频网页预览直提；登录 MTProto（支持扫码或手机号+验证码+2FA）后完整支持公开/私有群组、频道、话题群、2GB/4GB 大视频断点续传及您有访问权限的受保护频道离线备份。
  - 支持批量粘贴链接（含私有群 `/c/`、`100-150` 消息 ID 区间语法）及同组媒体（Album）自动补全。
  - 多 Worker 分片并行下载，内置下载前自动刷新 `file_reference` 与 `FLOOD_WAIT` 智能退避。
- **全网流媒体与音频提取（`yt-dlp` + `FFmpeg`）**
  - 支持全球 1000+ 非 DRM 网站（YouTube、B站、TikTok、Instagram、Twitch 等）与直贴 `.m3u8` / `.mpd` 媒体流。
  - 支持播放列表 / 多 P 展开勾选、音视频自由组合、**纯音频提取**（M4A / MP3 / FLAC / WAV，支持嵌入封面与元数据）、同时保存视频与独立音频、自定义 `Referer`/`User-Agent`（防 403）以及直播流优雅停止封包。
- **Windows 现代化桌面体验**
  - 博主/频道订阅与一键增量同步（基于 SQLite 本地去重库）。
  - 剪贴板自动监听与快捷浮窗、系统托盘后台下载、单实例防冲突锁、代理穿透缩略图缓存（`mvproxy://`）。
  - 中/英双语切换 + 跟随系统暗/亮色主题 + 一键导出脱敏诊断日志。

## Windows 分发版本说明

每次 GitHub Release 均由 GitHub Actions 公开透明构建并附带 `SHA256SUMS.txt`：

1. **`MediaVault_x.y.z_x64-setup.exe`** — 轻量级 Windows 安装包（首次启动可在「引擎管理器」一键在线拉取 `yt-dlp` / `gallery-dl`）。
2. **`MediaVault_x.y.z_x64_portable_light.zip`** — 绿色免安装便携轻量版（通过 `portable.flag` 将数据库、凭据与引擎全部存放在同级 `./data/` 目录）。
3. **`MediaVault_x.y.z_x64_portable_full_offline.zip`** — 全量离线开箱便携版（内置官方 `yt-dlp`、`gallery-dl`、`ffmpeg` 及第三方开源许可说明）。

> 开源社区构建未购买商业 EV 代码签名证书，首次运行可能触发 Windows SmartScreen 提示。您可通过 `SHA256SUMS.txt` 核对文件哈希或查阅公开的 GitHub Actions 构建日志确认安全。

## 本地开发构建

```bash
# 1. 安装前端依赖
npm install

# 2. 编译 Go Telegram Sidecar（Windows 64位）
cd sidecars/tg-engine
go test ./...
go build -ldflags="-s -w" -o ../../src-tauri/binaries/tg-engine-x86_64-pc-windows-msvc.exe .

# 3. 启动桌面开发模式
cd ../..
npm run tauri dev
```
