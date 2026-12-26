<div align="center">

<img src="design/brand/erika-icon-export/logo/erika-logo-icon-512.png" width="112" alt="Erika 图标">

<h1>
<picture>
<source media="(prefers-color-scheme: dark)" srcset="design/brand/erika-logo-dark.svg">
<img src="design/brand/erika-logo.svg" width="260" alt="Erika">
</picture>
</h1>

<p><b>liberika 的官方客户端，Rust 领域的 mpv。</b></p>

<p>一款纯粹、强大、模块化、轻量的 Rust 本地视频播放器。<br>
解码、超分、字幕与弹幕合成全部交给自研内核 <a href="https://github.com/AimesSoft/liberika">liberika</a>，界面由 <a href="https://github.com/AimesSoft/Bern">Bern</a> 编译成每个平台自己的原生控件。</p>

<p>
<img alt="Version 0.2.5" src="https://img.shields.io/badge/Erika-v0.2.5-213A6B?style=for-the-badge">
<img alt="Rust 1.100.1" src="https://img.shields.io/badge/Rust-1.100.1-CE422B?style=for-the-badge&logo=rust&logoColor=white">
<a href="https://github.com/AimesSoft/liberika"><img alt="Powered by liberika" src="https://img.shields.io/badge/Powered%20by-liberika-213A6B?style=for-the-badge"></a>
<a href="https://github.com/AimesSoft/Bern"><img alt="Built with Bern 0.7" src="https://img.shields.io/badge/Built%20with-Bern%200.7-222222?style=for-the-badge"></a>
</p>

<p>
<img alt="macOS · SwiftUI" src="https://img.shields.io/badge/macOS-SwiftUI-555555?style=flat-square&logo=apple&logoColor=white">
<img alt="Windows · WinUI 3" src="https://img.shields.io/badge/Windows-WinUI%203-555555?style=flat-square&logo=windows11&logoColor=white">
<img alt="Linux · GTK 4 & Qt 6" src="https://img.shields.io/badge/Linux-GTK%204%20%7C%20Qt%206-555555?style=flat-square&logo=linux&logoColor=white">
<img alt="iOS & tvOS · SwiftUI" src="https://img.shields.io/badge/iOS%20%26%20tvOS-SwiftUI-555555?style=flat-square&logo=apple&logoColor=white">
<img alt="Android · Compose" src="https://img.shields.io/badge/Android-Compose-555555?style=flat-square&logo=android&logoColor=white">
<img alt="Web · WebAssembly" src="https://img.shields.io/badge/Web-WebAssembly-555555?style=flat-square&logo=webassembly&logoColor=white">
<img alt="AI: Assistant & MCP" src="https://img.shields.io/badge/AI-Assistant%20%26%20MCP-555555?style=flat-square">
<a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-213A6B?style=flat-square"></a>
</p>

<p><b>简体中文</b> · <a href="README.en.md">English</a></p>

<p>
<a href="#多平台原生界面">截图预览</a> ·
<a href="#为什么是-erika">为什么是 Erika</a> ·
<a href="#rust-领域的-mpv">Rust 领域的 mpv</a> ·
<a href="#能做什么">能做什么</a> ·
<a href="#内置助手与外部-ai">AI 与自动化</a> ·
<a href="#下载与包体积">下载</a> ·
<a href="#从源码构建">从源码构建</a>
</p>

</div>

<p align="center">
<a href="docs/screenshots/macos-player.png"><img src="docs/screenshots/macos-player.png" alt="macOS 原生 SwiftUI 上的 Erika 正在播放 1080p HEVC-10bit 动画，居中呈现 ASS 中文字幕与原生液态玻璃播放控制栏"></a>
<br><sub>macOS（SwiftUI）：1080p HEVC 10-bit 硬件解码、内嵌 ASS 特效字幕与自动剧集识别</sub>
</p>

## 多平台原生界面

界面用 Bern 的声明式 Rust 写一次，编译成各平台自己的原生控件——没有 Electron，也没有跨端自绘壳。以下均为真机实拍画面：

<table>
<tr>
<td width="50%" align="center">
<a href="docs/screenshots/macos-player-panel.png"><img src="docs/screenshots/macos-player-panel.png" alt="macOS 原生 SwiftUI 播放画面与超分辨率设置浮层，实时显示 Anime4K 与 Metal Simdgroup Matrix 耗时"></a>
<br><sub><b>macOS · SwiftUI</b> — 实时 Anime4K / ArtCNN / FSR 超分与 Metal 渲染</sub>
</td>
<td width="50%" align="center">
<a href="docs/screenshots/windows-player-panel.png"><img src="docs/screenshots/windows-player-panel.png" alt="Windows 11 原生 WinUI 3 播放画面，包含双语 ASS 字幕、弹幕、章节进度条与磨砂画质增强设置浮层"></a>
<br><sub><b>Windows 11 · WinUI 3</b> — 弹幕、双语 ASS 字幕与原生磨砂超分面板</sub>
</td>
</tr>
<tr>
<td width="50%" align="center">
<a href="docs/screenshots/linux-gtk-player-panel.png"><img src="docs/screenshots/linux-gtk-player-panel.png" alt="Linux GNOME 桌面上的 GTK 4 与 libadwaita 原生界面，正在播放动画并展开深色播放设置浮层"></a>
<br><sub><b>Linux · GTK 4 (libadwaita)</b> — wgpu 渲染、双语字幕与原生深色浮层</sub>
</td>
<td width="50%" align="center">
<a href="docs/screenshots/linux-qt-player-panel.png"><img src="docs/screenshots/linux-qt-player-panel.png" alt="Linux 桌面上的 Qt 6 原生界面，正在播放动画并完整展开右侧播放设置浮层"></a>
<br><sub><b>Linux · Qt 6 (Qt Quick)</b> — 同一份 Rust 源码编译出的 Qt 6 原生界面</sub>
</td>
</tr>
</table>

<table>
<tr>
<td width="56%" align="center">
<a href="docs/screenshots/macos-home-light.png"><picture>
<source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/macos-home-dark.png">
<img src="docs/screenshots/macos-home-light.png" alt="Erika 首页：常驻拖放打开视频横幅与今日更新番剧时间轴，随系统主题切换浅色与深色"></picture></a>
<br><sub><b>首页</b> — 常驻拖放播放横幅与今日更新时间轴（随 GitHub 主题自动切换浅/深色）</sub>
</td>
<td width="44%" align="center">
<a href="docs/screenshots/macos-features.png"><img src="docs/screenshots/macos-features.png" alt="设置里的可选功能页：按观看、内容、连接、扩展分组的 11 项独立开关，含内置助手与插件"></a>
<br><sub><b>可选功能</b> — 弹幕、超分、媒体库、助手、插件等全部独立开关</sub>
</td>
</tr>
</table>

<details>
<summary>展开查看 Windows、Linux GTK 4 与 Linux Qt 6 原生首页对比</summary>
<br>
<table>
<tr>
<td width="33%" align="center">
<a href="docs/screenshots/windows-home.png"><img src="docs/screenshots/windows-home.png" alt="Windows 11 WinUI 3 原生首页与今日更新时间轴"></a>
<br><sub><b>Windows · WinUI 3</b></sub>
</td>
<td width="33%" align="center">
<a href="docs/screenshots/linux-gtk-home.png"><img src="docs/screenshots/linux-gtk-home.png" alt="Linux GTK 4 与 libadwaita 原生首页与今日更新时间轴"></a>
<br><sub><b>Linux · GTK 4</b></sub>
</td>
<td width="33%" align="center">
<a href="docs/screenshots/linux-qt-home.png"><img src="docs/screenshots/linux-qt-home.png" alt="Linux Qt 6 原生首页与今日更新时间轴"></a>
<br><sub><b>Linux · Qt 6</b></sub>
</td>
</tr>
</table>
</details>

## 为什么是 Erika

- **纯粹**：打开就能拖入视频直接播放，不需要账号，也不必先建媒体库。关掉的可选功能不会留痕迹——不进导航、不进菜单、不进设置。
- **强大**：[liberika](https://github.com/AimesSoft/liberika) 从解码到渲染一手包办：全平台硬件解码、HDR / 杜比视界色调映射、ArtCNN / Anime4K / FSR 1.0 / MetalFX / RTX Video / WebGPU 实时超分与着色器滤镜，ASS 特效字幕与弹幕直接合成在画面中。
- **模块化**：账号、弹幕、画质增强、媒体库、追番、同步、网络源、远程访问、BT 下载是 9 个独立模块，连同插件和内置助手都可在运行时随时开关，9 个模块还可在编译时彻底裁掉。
- **轻量**：没有内嵌浏览器，也没有自绘 UI 引擎。macOS 完整 `.dmg` 仅 **25.5 MiB**，Linux `.deb` 仅 **19.1 MiB**，包内已静态链接 FFmpeg、dav1d、libass（Linux 桌面版复用系统 FFmpeg 8）并附带 `erika` CLI 与 `erika-mcp`。

首次启动可选一套预设，之后随时在「设置 › 可选功能」里调整：

| 预设 | 默认开启 |
| --- | --- |
| **纯粹播放** | 无。只保留首页拖放播放与最近观看 |
| **看番** | 账号、弹幕、媒体库、新番 |
| **全都要** | 全部模块、插件与内置助手 |
| **自己挑** | 11 项功能逐个开关 |

## Rust 领域的 mpv

mpv 将内核 `libmpv` 与播放器结合，用 C 写成，成为无数播放器的基石。Erika 与 liberika 是同样的关系，只是换成 Rust：liberika 是任何应用都可以嵌入的媒体内核，Erika 是它的官方客户端和完整参考实现。

| | mpv | Erika |
| --- | --- | --- |
| **内核** | libmpv（C） | [liberika](https://github.com/AimesSoft/liberika)（Rust） |
| **解码** | FFmpeg | FFmpeg、dav1d |
| **字幕** | libass | libass（含内嵌字体、延迟微调与样式覆写） |
| **弹幕** | 依赖第三方脚本 | 内核原生合成，支持多轨独立偏移与屏蔽词 |
| **画质超分** | 外挂 GLSL 滤镜 | 内置 ArtCNN / Anime4K / FSR / MetalFX / RTX Video + 着色器插件 |
| **界面** | 屏幕控制器（OSC）或第三方前端 | 各平台系统原生控件（SwiftUI / WinUI 3 / GTK 4 / Qt 6 / Compose / Web） |
| **扩展** | Lua、JavaScript | 权限隔离的原生 JavaScript 插件（`.epk`）与验签市场 |
| **外部控制 & AI** | JSON IPC | 内置助手（API / 本地 Agent CLI / 局域网互联）+ `erika` CLI 与 `erika-mcp` |

定位相同，不代表照搬 mpv 的全部选项。Erika 的播放器坚持**只提供 liberika 内核真正支持的能力**，内核还没有的功能绝不在界面上放假入口（例如目前尚未提供音频延迟、画面比例强制拉伸与画中画）。

## 能做什么

### 播放与渲染

- **打开方式**：拖入首页或窗口、选择文件/文件夹、粘贴 `http(s)` 链接；文件夹内视频自动组织成播放列表。
- **硬件解码与多显卡**：macOS / iOS / tvOS 使用 VideoToolbox，Windows 使用 D3D11VA（支持多 GPU 适配器选择），Linux 使用 NVDEC / VA-API，Android 使用 MediaCodec；支持在设置中切换解码/渲染后端或回退软解。
- **色彩与 HDR**：Metal、Direct3D 11、wgpu（Vulkan）与 WebGL2/WebGPU 渲染管线；支持 HDR 输出模式切换（自动 / SDR）与杜比视界映射。
- **网络与缓冲**：支持显式 HTTP 代理配置、HTTP 预读与回退缓冲调节，以及复用请求头/代理配置的片头片尾跳过识别。
- **控制与诊断**：倍速播放（Web 端接入 SoundTouch 保音调）、音轨切换、章节跳转、上下集自动连播、独立静音（`M`）、实时调试 HUD（`I`）、可选是否含弹幕的 PNG 截图、后台离线 GIF 导出（3s / 5s / 8s）、迷你播放器、运行时诊断摘要与日志 JSON 导出，快捷键均可自定义并检测冲突。
- **接着看**：进度按文件指纹（前 16 MiB 的 MD5 与文件大小）记录，视频改名或移动目录后依然自动续播。

### 画质增强与着色器管线

自动探测当前设备与内核能力，在播放器内一键切换超分算法与强度：

- **内置算法**：**ArtCNN**（多档模型）、**Anime4K** 与 **Anime4K 降噪**、**AMD FSR 1.0**、**NVIDIA RTX Video**（Windows）、**MetalFX**（Apple），Web 端同步支持 **WebGPU 超分**。
- **自定义着色器插件**：支持扩展导入自定义 CNN 超分模型与 mpv 风格 `//!HOOK MAIN` GLSL / WGSL 后处理滤镜（如 CRT 滤镜）。

### 字幕（libass）

- 内嵌字幕轨与外挂字幕均由 libass 原生渲染，自动读取 MKV 内封字体，精准还原 ASS 定位、描边与卡拉 OK 特效。
- 支持**字幕时间偏移微调**（`±0.5s` / 归零）、**样式覆写**（字号、颜色、描边、阴影、对齐、垂直边距、粗体、是否覆盖原 ASS 样式）、**自定义字体名与 `.ttf/.otf/.ttc` 字体文件注册**、双倍采样、外挂字幕轨移除以及当前台词实时预览。

### 模块化功能

| 功能 | 标识 | 能力说明 |
| --- | --- | --- |
| **弹幕** | `danmaku` | 自动加载同名 `.xml` / `.json`，支持 B 站 XML 与弹弹play JSON；按文件指纹自动匹配与发送弹幕；支持**多弹幕轨独立开关、单轨时间偏移与移除**；精细控制描边、阴影、轨距、字号、透明度、速度、显示区域、自定义字体、防遮挡堆叠、行数上限与内置屏蔽词 |
| **画质增强** | `enhance` | ArtCNN、Anime4K、AMD FSR 1.0、MetalFX、NVIDIA RTX Video、WebGPU 超分与自定义着色器插件 |
| **媒体库** | `library` | 基于 TMDB 规范身份组织电影、剧集、季与分集；扫描本地文件夹自动刮削与手动匹配；挂载 NipaPlay 与弹弹play 共享媒体 |
| **追番** | `anime` | 首页今日更新时间轴与最近观看、新番周表、番剧详情页、Bangumi 与弹弹play 自动只读同步已看状态与评分短评 |
| **账号** | `account` | 登录弹弹play 与 Bangumi 账号 |
| **账号同步** | `sync` | 单文件 `.ebp` 全量备份恢复；WebDAV 三方合并增量同步；令牌与密码由同步口令本地加密 |
| **下载** | `downloads` | 内置 BT 下载（磁力链接与 `.torrent`），支持暂停、续传、边下边播、下载完自动触发媒体库刮削，并开放插件资源搜索弹窗槽位 |
| **局域网与远程** | `remote` | 一键开启端口 `1180` 远程服务：浏览器直接打开 WebUI、兼容 NipaPlay 局域网发现与串流/写回进度、跨设备遥控播放（需本机确认或信任设备） |
| **网络媒体源** | `sources` | 预留模块骨架，计划经由[插件来源契约](docs/plugin-sources.md)接入第三方媒体服务器，当前尚无内置源实现 |
| **插件** | `plugins` | 运行时可开关，详见下方「插件生态」 |
| **内置助手** | `assistant` | 运行时可开关，详见下方「内置助手与外部 AI」 |

模块间存在依赖（例如同步依赖账号，远程访问依赖媒体库），开关时会自动联动；用 `--exclude-module` 裁剪构建时若遗漏依赖会直接报错提示。

### 插件生态

不需要放进核心的功能全部作为原生 JavaScript 插件提供：

- 在「设置 › 插件」内置市场浏览并一键启用 [erika_plugins](https://github.com/AimesSoft/erika_plugins) 中的插件（如资源搜索、画质着色器、观影增强工具等），支持**镜像加速**与 **Ed25519 / SHA-256 验签**。
- 插件设置无缝融入原生设置页，支持图文与 GIF 画廊展示、下载器资源搜索弹窗（`extend.resourceSearch`）、着色器注入以及 AI 工具桥接（`extend.agentTools`）。
- 支持独立 `.epk` 包或目录导入，严格按声明权限运行（自 0.2.1 起已移除旧版 NipaPlay 单文件 `.js` 插件兼容）。

### 远程访问与无头版（NAS / 服务器）

开启「设置 › 局域网与远程」后，当前设备会在端口 `1180` 提供局域网服务（无需密码，默认关闭，请在受信任局域网中使用）：
- **浏览器 WebUI**：局域网内其他设备打开浏览器即可查看媒体库、设置并直接由浏览器解码播放，无需安装客户端。
- **NipaPlay 兼容**：兼容 NipaPlay 局域网发现、媒体库浏览、分片串流、字幕获取与进度写回。

每个桌面系统同时提供独立的 **`headless` 无头包**，不含 GUI 窗口，专为 NAS 与服务器设计。解压运行 `bin/erika-host`（Windows 为 `bin\erika-host.exe`）后将打印引擎编号与本机带 token 的 WebUI 地址，并默认开放端口 `1180`；可用命令行添加服务器上的媒体目录：

```sh
bin/erika --engine <引擎编号> library add-folder --folder '{"url":"file:///srv/anime/"}' --content Anime
bin/erika --engine <引擎编号> remote set-port --port 8080
```

`--content` 可选 `Anime`、`Series` 或 `Movie`。长期运行建议托管给 `systemd` 或 `launchd`；macOS 下载的未签名包请先执行 `xattr -dr com.apple.quarantine <解压目录>`。

## 内置助手与外部 AI

Erika 从协议层就面向人机协同设计，提供两条互补的 AI 路径：

1. **内置 Erika 助手（可选功能）**：
   - 支持配置任意 **OpenAI 兼容 API**，桌面端也支持直接调用本机 **Agent CLI**（自动探测 `agy`、`claude`、`codex`）。
   - 支持持久化多会话历史、按需自动记录笔记、思考过程折叠、敏感/危险操作确认审批、`see_screen` 视觉查看以及插件注册的 AI 工具（`extend.agentTools`）。
   - 支持**局域网跨设备助手免密直连与自动发现（LAN Peer）**，在「设置 › 局域网与远程」中管理互联设备。
2. **外部命令行与 MCP 驱动**：
   - 每次构建都会随应用一起生成 `erika` CLI 与 `erika-mcp` MCP 服务器，直接驱动正在运行的 Erika 实例；在「设置 › 关于」中可一键复制面向外部 AI 的提示词。

```sh
erika erika open-file --source file:///path/to/anime.mkv
erika media state --player-id video
erika ui inspect
```

AI 与你点击按钮走的是同一套协议和状态机：按钮不可用或目标不存在时会返回结构化错误，而不是盲点坐标。

## 架构简述

- **播放归 liberika**：Bern 的 `Video` 视图向 liberika 提供原生表面或帧接收器，解码、音画同步、超分、字幕与弹幕合成全在内核内完成，界面只发命令、读状态。
- **UI 一次编写，多端原生编译**：全部界面写在 `erika-ui` 与各模块 `ui` crate 的 Rust `ui!` 声明中，构建时由 Bern 生成 SwiftUI、WinUI 3、GTK 4、Qt 6、Jetpack Compose 与 Web 源码，桌面、手机和平板/电视共用同一份引擎与协议，仅按窗口尺寸自适应切换布局。
- **真正的编译期模块裁剪**：9 个可选模块各含 `protocol`、`core`、`ui`，通过 `--exclude-module` 可将其代码与依赖彻底移出生成工程：

```sh
# 只保留极简外壳与基础播放能力
bern build --target macos --release \
  --exclude-module account,danmaku,enhance,anime,library,sync,sources,remote,downloads
```

## 下载与包体积

所有平台的官方发行包与 `SHA256SUMS.txt` 均发布于 [GitHub Releases](https://github.com/AimesSoft/Erika/releases)，命名为 `Erika-<版本>-<系统>-<架构>[-headless].<扩展名>`。

下表为 **v0.2.1** 官方 Release 实测包体积：

| 系统 | 架构 | 客户端安装包 | 无头版（Headless） |
| --- | --- | --- | --- |
| **macOS** | `arm64` / `x64` | `.dmg`（25.5 MiB / 28.9 MiB） | `-headless.zip`（26.7 MiB / 28.2 MiB） |
| **Windows** | `x64` / `arm64` | `.msi`（28.0 MiB / 26.2 MiB）、`.zip`（33.7 MiB / 32.2 MiB） | `-headless.zip`（28.0 MiB / 26.3 MiB） |
| **Linux** | `x64` / `arm64` | `.deb`（19.1 MiB / 18.5 MiB）、`.tar.gz`（23.7 MiB / 22.9 MiB） | `-headless.tar.gz`（19.5 MiB / 18.9 MiB） |
| **Android（手机/平板/TV）** | `arm64` / `armv7` / `x64` | `.apk`（32.9 / 31.9 / 34.6 MiB） | — |
| **iOS & iPadOS** | `arm64` | `.ipa`（37.2 MiB，iOS 16 起） | — |
| **Apple TV** | `arm64` | `.ipa`（27.9 MiB） | — |

> **安装提示**：macOS、Windows、iOS 与 Apple TV 发行包当前无商业开发者签名；`.ipa` 需通过 AltStore、Sideloadly 等工具自签安装。Linux 官方发行包采用 GTK 4 并动态链接系统 FFmpeg 8，需 Ubuntu 26.04、Arch Linux 或同等较新发行版（旧发行版可从源码设置 `ERIKA_USE_SYSTEM_LIBS=0` 内置静态 FFmpeg 8 构建）。

## 支持平台

| 平台 | 原生界面后端 | 画面渲染 | 播放内核 |
| --- | --- | --- | --- |
| **macOS** | SwiftUI | Metal | liberika |
| **Windows** | WinUI 3（支持多 GPU 选择） | Direct3D 11 | liberika |
| **Linux** | GTK 4 + libadwaita（官方默认）；支持切换 Qt 6（`ui = "qt"`） | wgpu（Vulkan） | liberika |
| **Web** | DOM + WebAssembly | WebCodecs + WebGL2 / WebGPU | liberika 浏览器后端 |
| **iOS & iPadOS** | SwiftUI（兼容 iOS 16+） | Metal | liberika |
| **Apple TV** | SwiftUI | Metal | liberika |
| **Android & Android TV** | Jetpack Compose | Vulkan（wgpu） | liberika |

Web 提供两种部署形态：`web_app` 将 Rust 引擎编译进 WASM 纯静态运行；`web_ui` 通过 WebSocket 连接本地或远程的原生 `erika-host`。

## 从源码构建

1. 安装 [Rust](https://rustup.rs/)（仓库内 `rust-toolchain.toml` 已锁定 `1.100.1`，首次运行 Cargo 会自动安装）。
2. 安装与 Erika 匹配的 `bern` 构建工具（对应 Bern `0.7.4` + 最新 `master`）：

```sh
cargo install --locked --git https://github.com/AimesSoft/Bern --rev c47e284817412db43b3fbec96ca74eff04b7497a bern-cli
```

3. 克隆仓库并构建 liberika 原生依赖（FFmpeg、dav1d、libass 等，仅需准备一次）：

```sh
git clone https://github.com/AimesSoft/Erika.git
cd Erika

ERIKA_LIBERIKA_ROOT="$(python3 web/dependencies.py)"
cargo run --manifest-path "$ERIKA_LIBERIKA_ROOT/Cargo.toml" -p xtask -- \
  deps build --all --profile lgpl --target aarch64-apple-darwin
```

将 `--target` 替换为本机目标三元组（需要 `cmake`、`meson`、`ninja`、`nasm` 与 `pkg-config`）。Windows、Linux 及移动端依赖准备详见 [依赖说明](docs/dependencies.md#原生播放依赖) 与 [发版工作流](.github/workflows/release.yml)。

4. 构建并运行：

```sh
bern run                          # 构建并启动本机桌面版
bern build --target <目标> --release
bern package --target <目标>      # 生成对应平台安装包
bern doctor                       # 检查本机各平台构建依赖缺口
```

可用目标包括 `macos`、`windows`、`linux`、`web_app`、`web_ui`、`ios`、`tvos`、`android`。若希望在 Linux 上体验 **Qt 6 原生界面**，可将 `Bern.toml` 中 Linux 目标设为 `ui = "qt"`（建议使用包含 Qt 6 后端最新修复的 [Bern `master`](https://github.com/AimesSoft/Bern)）。

同时修改相邻的 Bern 或 liberika 源码时，将它们放在 Erika 同级目录，然后执行 `cp .cargo/config.local.example.toml .cargo/config.toml` 即可无缝本地联调。

## 现状

Erika 当前处于活跃开发期（`v0.2.5`）：

- **实机验证**：macOS、Windows 11、Linux（Ubuntu 25.04 GNOME Wayland 的 GTK 4 与 Qt 6 后端、SteamOS / Steam Deck）、Chrome / 现代浏览器；iOS、iPadOS、Apple TV 与 Android 均已跑通真实内核播放。
- **尚未补齐**：网络媒体源模块（`sources`）仍为占位骨架，计划通过外部插件来源契约提供；音频延迟、画面比例强制拉伸与画中画待内核支持后接入；部分桌面/移动包尚无商业代码签名。
- **识别服务**：电视剧与电影指纹元数据由内置识别网关提供，目前仍走明文 HTTP。

## 仓库结构

| 路径 | 说明 |
| --- | --- |
| `Bern.toml` | 应用清单：多语言、图标、模块与多平台构建目标 |
| `erika-protocol/` | 外壳协议定义：状态、事件与命令 |
| `erika-core/` | 外壳引擎：播放控制、画质增强、设置、账号、插件与内置助手 |
| `erika-ui/` | 外壳声明式界面：窗口、侧栏、首页、播放器、设置与引导 |
| `erika-store/` | 本地 SQLite 三层存储（媒体、指纹与观看进度） |
| `erika-catalog/` | 基于 TMDB 的媒体规范身份模型与插件源契约 |
| `erika-dandanplay/` | 弹弹play、Bangumi 与识别网关客户端 |
| `erika-torrent/` | BT 下载封装（基于仓库内补丁版 `third_party/librqbit`） |
| `erika-gateway/` | 识别服务器前置指纹与元数据网关 |
| `modules/` | 九个可独立编译裁剪的功能模块，各自包含 `protocol` / `core` / `ui` |
| `web/` | 浏览器端播放扩展（WebCodecs / WebGPU）与自动化测试 |
| `server/` | 新番时间表与评论的公开缓存服务 |
| `third_party/` | 仓库内维护的依赖补丁（`librqbit`、`librqbit-dht`） |
| `docs/` | [技术文档](docs/README.md)与多平台真机截图 |
| `design/` | 界面设计稿、原型与品牌视觉资产 |

## 开源协议与致谢

Erika 的源代码采用 [MIT 协议](LICENSE)开源。`design/assets/` 中的示例海报与第三方图标，以及 README 截图中出现的动画画面均归其各自权利人所有，不适用 MIT 协议。Erika 仅作为本地与网络视频播放器，不提供任何视频内容。

- [liberika](https://github.com/AimesSoft/liberika)：Rust 播放内核（MPL-2.0）
- [Bern](https://github.com/AimesSoft/Bern)：多平台原生界面框架（MIT）
- [FFmpeg](https://ffmpeg.org/)（LGPL 构建）、[dav1d](https://code.videolan.org/videolan/dav1d)、[libass](https://github.com/libass/libass)：解码与字幕渲染
- [ArtCNN](https://github.com/Artoriuz/ArtCNN)、[Anime4K](https://github.com/bloc97/Anime4K)、AMD FSR 1.0：实时画质超分辨率
- [librqbit](https://github.com/ikatson/rqbit)：BitTorrent 引擎
- [弹弹play](https://www.dandanplay.com/)、[Bangumi](https://bgm.tv/)、[bangumi-data](https://github.com/bangumi-data/bangumi-data)、[TMDB](https://www.themoviedb.org/)：弹幕、番剧资料与放送时间表
- [Misaka 弹幕服务](https://github.com/l429609201/misaka_danmu_server)：剧集与电影识别
- [Boa](https://github.com/boa-dev/boa)：无系统 JS 引擎平台上的 JavaScript 插件运行时
- [NipaPlay](https://github.com/AimesSoft/NipaPlay-Reload)：扫描、下载、同步与远程访问协议的灵感与兼容来源
- [mpv](https://mpv.io/)：Erika 的精神榜样
