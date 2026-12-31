<div align="center">

<img src="./docs/images/hero-banner.jpg" alt="MediaDownload 主视觉横幅" width="100%" />

# MediaDownload

**简洁、高效、现代化的 Windows 桌面端个人媒体归档与离线下载工具，一站式支持 X (Twitter)、Telegram 与全网流媒体/音频。**

[![CI](https://github.com/victorjiax/media-download/actions/workflows/ci.yml/badge.svg)](https://github.com/victorjiax/media-download/actions/workflows/ci.yml)
[![Release](https://github.com/victorjiax/media-download/actions/workflows/release.yml/badge.svg)](https://github.com/victorjiax/media-download/releases)
[![最新版本](https://img.shields.io/github/v/release/victorjiax/media-download?color=38bdf8&label=Latest)](https://github.com/victorjiax/media-download/releases/latest)
[![总下载量](https://img.shields.io/github/downloads/victorjiax/media-download/total?color=22c55e&label=Downloads)](https://github.com/victorjiax/media-download/releases)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](./LICENSE)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%2F11%20x64-0078D6.svg)](https://github.com/victorjiax/media-download/releases)

[English](./README.md) · [版本下载](https://github.com/victorjiax/media-download/releases) · [更新日志](./CHANGELOG.md) · [免责声明](./DISCLAIMER.md) · [第三方开源许可](./THIRD_PARTY_LICENSES.md) · [贡献指南](./CONTRIBUTING.md)

[界面预览](#-界面预览) · [功能对比矩阵](#-核心功能一览) · [Windows 下载](#-windows-安装包与便携版下载) · [快速上手](#-3-分钟快速上手) · [架构与自动更新流程](#-技术架构与自动更新流程) · [常见问题](#-常见问题-faq)

</div>

> **合规与免责提示**：MediaDownload 是一款独立的开源**个人媒体离线归档与备份工具**，与 X Corp.、Telegram FZ-LLC、YouTube / Bilibili 及任何内容平台无任何关联；本软件**严禁且不支持**任何 DRM 加密流解密或付费墙绕过。使用前请完整阅读 [DISCLAIMER.md](./DISCLAIMER.md)。

---

## 🖼️ 界面预览（真实应用实拍截图）

### 1. X 下载 — 历史博主侧栏、日期筛选与预览/列表双视图
<p align="center">
  <img src="./docs/images/ui-x-downloader.png" alt="MediaDownload X 下载界面实拍" width="96%" />
</p>

> 左侧**历史博主**自动沉淀已拉取账号（带高清头像、媒体数角标、快速筛选与一键切换）；支持按日期范围或媒体类型（图片 / 视频 / GIF）过滤、**预览视图 / 列表视图**自由切换、**大图灯箱预览**及 **`Shift + 点击`** 区间连选批量入队。

### 2. Telegram 下载 — 免登录直连预览与备选代理/解析网站
<p align="center">
  <img src="./docs/images/ui-telegram-guest.png" alt="MediaDownload Telegram 免登录模式实拍" width="96%" />
</p>

> **开箱免登录、无需申请 API**：直接粘贴公开频道单条链接（`t.me/频道/123`）、区间语法（`100-105`）或 `@公开频道`，即可在可视化卡片中勾选下载图片、多图相册与 `≤20MB` 预览视频；遇 `>20MB` 大视频或直连未命中时自动展示**免登录备选代理 / 解析网站**（点击自动复制链接并打开浏览器）。可选登录 **MTProto v2** 解锁私有群 `/c/` 与 `2GB/4GB` 大文件。

### 3. 设置中心 — 三标签页 Cookie 认证、便携版配置目录、引擎管理与自动更新
<p align="center">
  <img src="./docs/images/ui-settings-auth.png" alt="MediaDownload Cookie 认证与 Telegram 代理设置实拍" width="96%" />
</p>
<p align="center">
  <img src="./docs/images/ui-settings-updater.png" alt="MediaDownload 引擎管理与自动更新设置实拍" width="96%" />
</p>

> 清晰拆分的**三标签页 Cookie 认证**（浏览器登录直读支持一键拉起浏览器打开 X 登录页并测试读取、导入 `cookies.txt`、Token 快捷粘贴）、便携版 **`./config` 一键打开与安全迁移**、外部引擎一键安装，以及**每次启动自动检查更新**（GitHub 直连 → 内置 2 个加速代理站自动回退 → 校验替换旧程序并重启）。

---

## ✨ 核心功能一览

| 模块 | 核心能力 | 登录 / API 需求 |
| :--- | :--- | :--- |
| **𝕏 X 下载** | 按博主获取全部原图/高清 MP4/HLS 视频/GIF、单条推文解析、日期范围 + 深度搜索模式、历史博主侧栏、预览/列表双视图 + 灯箱、`Shift+点击` 连选、可选真 `.gif` 转换与 `.txt`/`.json` 元数据导出 | 可选 Cookie（三轨认证：Firefox 直读 / `cookies.txt` / `auth_token`+`ct0`） |
| **✈️ Telegram（免登录模式）** | 公开消息链接、`100-105` 区间语法、`@公开频道` 列表、图片/多图相册与 `≤20MB` 预览视频可视化勾选下载、**内置 3 个 + 自定义免登录代理/解析网站** | **无需登录、无需 API** |
| **✈️ Telegram（MTProto 完整模式）** | Go `gotd/td` 引擎、二维码扫码与手机号 + 2FA 登录、私有群 `/c/`、话题群、有合法权限访问的受保护频道、**2GB / 4GB** 大文件、512KB `.mvresume` 真分片断点续传、相册自动补全 | 需在 `my.telegram.org` 免费申请个人 `api_id` / `api_hash` |
| **🌐 网页流媒体 / 音频** | 覆盖 1000+ 非 DRM 站点（YouTube / Bilibili / TikTok / Instagram / Twitch 等）及 `.m3u8`/`.mpd`，支持音视频合并、**纯音频提取**（`M4A`/`MP3`/`FLAC`/`WAV`）、播放列表勾选、批量导入、解析可中断、直播流优雅封包 | 可选附带本地 Cookie 解锁高画质 |
| **⚙️ 桌面效率与自动化** | **启动自动检查更新**（GitHub 直连 → 代理镜像回退 → SHA-256 校验 → 删旧换新并重启）、便携版 `./config` + `./downloads`、自动跟随 Windows 系统代理（Clash/v2rayN）、订阅增量同步、本地归档库画廊、剪贴板自动识别、系统托盘、DPAPI 凭据加密 | 内置开箱即用 |

---

## 📦 Windows 安装包与便携版下载

前往 **[GitHub Releases 最新版本](https://github.com/victorjiax/media-download/releases/latest)** 下载 Windows x64 构建产物（全部由 GitHub Actions 公开透明编译，并附带 `SHA256SUMS.txt` 与 `latest.json`）：

| 分发版本 | 适用场景 | 配置与下载目录 | 外部引擎 |
| :--- | :--- | :--- | :--- |
| **`MediaDownload_x.y.z_x64-setup.exe`** | 标准 Windows 安装（开始菜单 + 卸载项） | `%APPDATA%\MediaDownload\` | 软件内一键下载（支持 GitHub 代理加速） |
| **`MediaDownload_x.y.z_x64_portable_light.zip`** | 绿色免安装 / U 盘随身携带 | 程序同级 `./config/` 与 `./downloads/` | 软件内一键下载（支持 GitHub 代理加速） |
| **`MediaDownload_x.y.z_x64_portable_full_offline.zip`** | 离线开箱即用、零额外下载 | 程序同级 `./config/` 与 `./downloads/` | **已预置** `yt-dlp.exe` / `gallery-dl.exe` / `ffmpeg.exe` |

> [!TIP]
> **Windows SmartScreen 首次运行提示**：本项目为个人免费开源软件，暂未购买商业 EV 代码签名证书。若首次运行 Windows 弹出「Windows 已保护你的电脑」，点击 **「更多信息 → 仍要运行」** 即可。全部构建产物均由 GitHub Actions 公开编译，可通过 PowerShell `Get-FileHash <安装包> -Algorithm SHA256` 与 `SHA256SUMS.txt` 一致性核验。

---

## 🚀 3 分钟快速上手

1. **网络代理（自动跟随系统）**：MediaDownload 自动读取并向所有子引擎透传 Windows 系统代理（Clash / v2rayN 无需重复填写）；如需单独指定，在「设置 → 网络代理」填写（如 `socks5://127.0.0.1:7890`）并测试连通。
2. **初始化外部引擎（轻量版）**：点击顶部横幅「一键初始化全部缺失引擎」，`yt-dlp`、`gallery-dl` 与 `ffmpeg` 均已支持直连 GitHub 失败时自动回退内置加速代理站。
3. **配置 X Cookie**：进入「设置 → X / 网页登录与 Cookie 认证」：
   - **浏览器一键拉取**：选择浏览器（推荐 Firefox）→ 点击「启动该浏览器打开 X 登录页」→「一键拉取并保存 Cookie」，软件会自动校验 `auth_token` 并通过 Windows DPAPI 加密持久化保存，后续抓图无需浏览器常驻。
   - **导入 `cookies.txt` / Token 快捷粘贴**：Windows Chrome / Edge 127+ 推荐使用，完美绕开 ABE v20 加密锁。
4. **Telegram 下载**：
   - **免登录直用**：打开 Telegram 页直接粘贴公开链接即可预览与下载，失败时一键跳转免登录备选代理/解析网站。
   - **可选 MTProto 登录**：需要下载私有群 `/c/` 或 `2GB/4GB` 大文件时，再前往 [my.telegram.org](https://my.telegram.org) 申请个人 `api_id` 与 `api_hash` 扫码登录。

---

## 🏗️ 技术架构与自动更新流程

### 整体架构
```mermaid
flowchart TB
    UI["React 19 + TypeScript + Tailwind v4\nWin11 Fluent 界面（中/英 · 亮/暗）"] <--> Rust["Tauri 2 核心层（Rust · MIT）\nSQLite · DPAPI · mvproxy · 调度器 · 自更新器 · 托盘"]
    Rust --> TG["tg-engine.exe（Go + gotd/td · Apache-2.0）\nMTProto v2 · 扫码/2FA · 512KB 分片断点续传"]
    Rust --> YTDLP["yt-dlp.exe（Unlicense）\n1000+ 全网流媒体 · 播放列表 · .m3u8/.mpd"]
    Rust --> GDL["gallery-dl.exe（GPL-2.0 外部工具）\nX 博主采集 · 视频预览封面 · 原图提取"]
    YTDLP --> FF["ffmpeg.exe（外部工具）\n音视频混流 · 无损音频提取 · GIF 调色板"]
    GDL --> FF
```

### 启动自动检查更新 & 代理回退自替换流程
```mermaid
flowchart LR
    Start["每次启动软件"] --> Direct["1. 优先直连 GitHub\n(latest.json / Releases API)"]
    Direct -- "连通" --> Compare{"有更新版本?"}
    Direct -- "直连失败/超时" --> Mirrors["2. 自动轮询加速代理站\n(ghfast.top → gh-proxy.com → 自定义)"]
    Mirrors --> Compare
    Compare -- "发现新版" --> Modal["弹窗提示更新日志"]
    Modal -- "点击立即更新" --> DL["优先使用命中通道下载\n+ SHA-256 完整性校验"]
    DL --> Replace["中止活跃任务与 tg-engine → 删除旧程序\n→ 替换为新版（保留 ./config）→ 自动重启"]
```

---

## 📁 仓库目录导览

```text
media-download/
├── src/                         # React 19 + TypeScript + Tailwind v4 前端界面
│   ├── i18n/                    # 中英双语词典（zh.ts / en.ts）
│   ├── lib/                     # Tauri IPC 调用封装与格式化工具
│   ├── pages/                   # X 下载、Telegram、网页流媒体、队列、归档库、设置页
│   └── types/                   # 与 Rust serde 对齐的 TypeScript 类型定义
├── src-tauri/                   # Tauri 2 Rust 后端核心（17 项单元测试）
│   ├── src/
│   │   ├── config.rs            # 便携版 ./config 解析、迁移保护与 Windows DPAPI 加密
│   │   ├── updater.rs           # 自动检查更新、GitHub 代理回退、SHA-256 与自替换脚本
│   │   ├── x_adapter.rs         # gallery-dl 解析、多视频封面精确绑定与浏览器 Cookie 探测
│   │   ├── tg_adapter.rs        # Telegram 免登录解析器、镜像回退与 Go Sidecar 通信桥
│   │   ├── web_adapter.rs       # 可中断的 yt-dlp 轨道/播放列表解析器
│   │   ├── scheduler.rs         # 流式 HTTP + yt-dlp + MTProto 并发下载调度器
│   │   ├── proxy_media.rs       # 系统代理 HTTP 客户端、SSRF 防护与 mvproxy 缩略图缓存
│   │   └── engines.rs           # 一键引擎安装管理器（自动复用 GitHub 加速代理回退）
│   └── tauri.conf.json          # 应用标识、窗口与 NSIS 打包配置
├── sidecars/tg-engine/          # Go MTProto v2 独立引擎（gotd/td，10 项测试）
├── docs/images/                 # README 主视觉横幅与界面预览图
└── .github/workflows/           # 自动化 CI（Ubuntu + Windows）与 Windows 多包发布流水线
```

---

## ❓ 常见问题 (FAQ)

<details>
<summary><b>1. Windows 首次运行提示「Windows 已保护你的电脑」（SmartScreen）？</b></summary>

社区开源版本未购买昂贵的商业 EV 代码签名证书，首次运行可能弹出 SmartScreen 提示。您可通过 Releases 页面的 `SHA256SUMS.txt` 核验文件 SHA-256 哈希，或查阅本仓库公开透明的 GitHub Actions 构建日志确认安全。
</details>

<details>
<summary><b>2. Chrome / Edge 直读 Cookie 失败（提示 App-Bound Encryption v20）？</b></summary>

Windows 新版 Chrome / Edge 127+ 启用了系统级 `v20` 加密锁阻止外部程序解密 Cookie 库。建议直接在设置页切换至**「导入 cookies.txt」**（配合 *Get cookies.txt LOCALLY* 插件）或**「Token 快捷粘贴」**填入 `auth_token` + `ct0`；如使用 Firefox 可直接读取。
</details>

<details>
<summary><b>3. 便携版自动更新或拷到另一台电脑时，配置和已下载文件会丢失吗？</b></summary>

不会。便携版通过同级 `portable.flag` 将所有数据库、加密凭据与引擎保存在 `./config/`，下载文件默认保存在 `./downloads/`。自动更新时脚本仅删除并替换可执行程序与许可文件，**绝不覆盖 `./config/`、`./downloads/` 与 `portable.flag`**。
</details>

<details>
<summary><b>4. 为什么 Telegram 免登录模式无法下载 500MB 视频或私有群 `/c/` 链接？</b></summary>

Telegram 官方公开网页预览限制视频直链约 `≤20MB`，且私有群 `/c/` 必须验证成员身份。遇到公开大视频或直连失败时，界面会自动给出**免登录备选代理/解析网站**；下载私有群或 `2GB/4GB` 原画大视频则只需在设置页填入个人 API 并扫码登录 MTProto。
</details>

---

## 🛠️ 本地源码构建

### 环境依赖
- **Node.js** 22+ · **Rust** stable (`rustup`) · **Go** 1.26+
- Windows 需安装 Microsoft C++ Build Tools（WebView2 在 Windows 10/11 已自带）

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

# 3. 运行 Rust 单元测试与前端编译检查
(cd src-tauri && cargo test)
npm run typecheck && npm run build

# 4. 启动本地开发模式或构建 Windows NSIS 安装包
npm run tauri dev
npm run tauri build -- --bundles nsis
```

---

## 📄 开源协议与免责

- 本项目源码采用 **[MIT License](./LICENSE)** 开源。
- 所有第三方依赖与外部命令行工具许可归属详见 **[THIRD_PARTY_LICENSES.md](./THIRD_PARTY_LICENSES.md)**。
- 合法归档范围与免责条款请查阅 **[DISCLAIMER.md](./DISCLAIMER.md)**。
