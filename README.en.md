<div align="center">

<img src="design/brand/erika-icon-export/logo/erika-logo-icon-512.png" width="112" alt="Erika icon">

<h1>
<picture>
<source media="(prefers-color-scheme: dark)" srcset="design/brand/erika-logo-dark.svg">
<img src="design/brand/erika-logo.svg" width="260" alt="Erika">
</picture>
</h1>

<p><b>The official client of liberika. The mpv of the Rust world.</b></p>

<p>A pure, powerful, modular and lightweight local video player written in Rust.<br>
Decoding, super-resolution, subtitles and danmaku compositing belong to our own kernel, <a href="https://github.com/AimesSoft/liberika">liberika</a>; <a href="https://github.com/AimesSoft/Bern">Bern</a> compiles the interface into each platform's own native controls.</p>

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

<p><a href="README.md">简体中文</a> · <b>English</b></p>

<p>
<a href="#native-ui-across-platforms">Screenshots</a> ·
<a href="#why-erika">Why Erika</a> ·
<a href="#the-mpv-of-the-rust-world">The mpv of the Rust world</a> ·
<a href="#what-it-does">What it does</a> ·
<a href="#built-in-assistant-and-external-ai">AI & Automation</a> ·
<a href="#downloads-and-package-sizes">Downloads</a> ·
<a href="#build-from-source">Build from source</a>
</p>

</div>

<p align="center">
<a href="docs/screenshots/macos-player.png"><img src="docs/screenshots/macos-player.png" alt="Erika running natively on macOS SwiftUI, playing 1080p HEVC 10-bit anime with embedded ASS subtitles and Liquid Glass playback controls"></a>
<br><sub>macOS (SwiftUI): 1080p HEVC 10-bit hardware decoding, embedded ASS subtitles and automatic episode matching</sub>
</p>

## Native UI across platforms

Written once in Bern's declarative Rust and compiled into each operating system's own controls — no Electron, no custom-drawn UI canvas. All screenshots below are real captures on actual desktops:

<table>
<tr>
<td width="50%" align="center">
<a href="docs/screenshots/macos-player-panel.png"><img src="docs/screenshots/macos-player-panel.png" alt="Erika on macOS SwiftUI with the super-resolution popover open, showing live Anime4K and Metal Simdgroup Matrix timing"></a>
<br><sub><b>macOS · SwiftUI</b> — Live Anime4K / ArtCNN / FSR upscaling on Metal</sub>
</td>
<td width="50%" align="center">
<a href="docs/screenshots/windows-player-panel.png"><img src="docs/screenshots/windows-player-panel.png" alt="Erika on Windows 11 WinUI 3 playing anime with bilingual ASS subtitles, danmaku, chapter timeline and frosted acrylic upscaling settings"></a>
<br><sub><b>Windows 11 · WinUI 3</b> — Danmaku, bilingual ASS subtitles and acrylic upscaler panel</sub>
</td>
</tr>
<tr>
<td width="50%" align="center">
<a href="docs/screenshots/linux-gtk-player-panel.png"><img src="docs/screenshots/linux-gtk-player-panel.png" alt="Erika on Linux GNOME with GTK 4 and libadwaita playing anime with bilingual subtitles and the dark playback settings popover"></a>
<br><sub><b>Linux · GTK 4 (libadwaita)</b> — wgpu rendering, bilingual subtitles and native dark popover</sub>
</td>
<td width="50%" align="center">
<a href="docs/screenshots/linux-qt-player-panel.png"><img src="docs/screenshots/linux-qt-player-panel.png" alt="Erika on Linux with Qt 6 Quick playing anime with bilingual subtitles and the native playback settings popover"></a>
<br><sub><b>Linux · Qt 6 (Qt Quick)</b> — Native Qt 6 front end compiled from the same Rust UI</sub>
</td>
</tr>
</table>

<table>
<tr>
<td width="56%" align="center">
<a href="docs/screenshots/macos-home-light.png"><picture>
<source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/macos-home-dark.png">
<img src="docs/screenshots/macos-home-light.png" alt="Erika Home view with the always-ready drag-and-drop playback banner and today's anime airing timeline, adapting to light and dark themes"></picture></a>
<br><sub><b>Home</b> — Always-ready drop banner and today's airing timeline (adapts to light/dark mode)</sub>
</td>
<td width="44%" align="center">
<a href="docs/screenshots/macos-features.png"><img src="docs/screenshots/macos-features.png" alt="Optional Features settings page with 11 independent toggles grouped into Viewing, Content, Connection and Extensions, including Assistant and Plugins"></a>
<br><sub><b>Optional features</b> — Toggle danmaku, upscaling, library, assistant, plugins and more</sub>
</td>
</tr>
</table>

<details>
<summary>Show native Home views on Windows, Linux GTK 4 and Linux Qt 6</summary>
<br>
<table>
<tr>
<td width="33%" align="center">
<a href="docs/screenshots/windows-home.png"><img src="docs/screenshots/windows-home.png" alt="Windows 11 WinUI 3 native Home view and today's airing timeline"></a>
<br><sub><b>Windows · WinUI 3</b></sub>
</td>
<td width="33%" align="center">
<a href="docs/screenshots/linux-gtk-home.png"><img src="docs/screenshots/linux-gtk-home.png" alt="Linux GTK 4 and libadwaita native Home view and today's airing timeline"></a>
<br><sub><b>Linux · GTK 4</b></sub>
</td>
<td width="33%" align="center">
<a href="docs/screenshots/linux-qt-home.png"><img src="docs/screenshots/linux-qt-home.png" alt="Linux Qt 6 native Home view and today's airing timeline"></a>
<br><sub><b>Linux · Qt 6</b></sub>
</td>
</tr>
</table>
</details>

## Why Erika

- **Pure**: drop a video in and play right away. No account required, no library setup forced upfront. Disabled features leave zero trace — not in the sidebar, not in menus, not in settings.
- **Powerful**: [liberika](https://github.com/AimesSoft/liberika) handles the full pipeline from decoding to presentation: hardware decoding across platforms, HDR and Dolby Vision tone mapping, real-time super-resolution (ArtCNN, Anime4K, FSR 1.0, MetalFX, RTX Video, WebGPU) and shader filters, with ASS effect subtitles and danmaku composited straight into the picture.
- **Modular**: account, danmaku, enhancement, library, anime schedule, sync, network sources, remote access and BitTorrent downloads are 9 independent modules. Along with plugins and the built-in assistant, every piece can be toggled at runtime — and the 9 modules can also be compiled out completely.
- **Lightweight**: no embedded browser and no custom UI renderer. The full macOS `.dmg` is **25.5 MiB** and the Linux `.deb` is **19.1 MiB**, with FFmpeg, dav1d and libass linked in (Linux desktop packages use system FFmpeg 8) alongside the `erika` CLI and `erika-mcp`.

Choose a starting preset on first launch and adjust anytime under Settings › Optional Features:

| Preset | Enabled by default |
| --- | --- |
| **Pure playback** | None — only the Home drop banner and recent playback |
| **Anime** | Account, danmaku, library, anime schedule |
| **Everything** | All modules, plugins and built-in assistant |
| **Custom** | Toggle all 11 features individually |

## The mpv of the Rust world

mpv pairs `libmpv` with a lean player in C and underpins countless front ends. Erika and liberika follow the same relationship in Rust: liberika is a media kernel any application can embed, and Erika is its official client and full reference implementation.

| | mpv | Erika |
| --- | --- | --- |
| **Kernel** | libmpv (C) | [liberika](https://github.com/AimesSoft/liberika) (Rust) |
| **Decoding** | FFmpeg | FFmpeg, dav1d |
| **Subtitles** | libass | libass (embedded fonts, timing offset & style overrides) |
| **Danmaku** | Third-party scripts | Built into the kernel, multi-track offsets & blocklist |
| **Upscaling** | External GLSL hooks | Built-in ArtCNN / Anime4K / FSR / MetalFX / RTX Video + shader plugins |
| **Interface** | On-screen controller (OSC) or external front ends | Native controls per platform (SwiftUI / WinUI 3 / GTK 4 / Qt 6 / Compose / Web) |
| **Extensions** | Lua, JavaScript | Permission-scoped JavaScript plugins (`.epk`) with signed marketplace |
| **External control & AI** | JSON IPC | Built-in assistant (API / local Agent CLI / LAN peers) + `erika` CLI & `erika-mcp` |

Sharing a philosophy does not mean mirroring every mpv knob. Erika exposes **only what liberika genuinely implements** — unsupported features have no placeholder entries in the UI (for example, audio delay, forced aspect ratio overrides and picture-in-picture are not yet implemented in the kernel).

## What it does

### Playback and rendering

- **Open anything**: drag into the Home banner or window, pick a file or folder, or paste an `http(s)` URL; folders become playlists automatically.
- **Hardware decoding & multi-GPU**: VideoToolbox on Apple platforms, D3D11VA on Windows (with multi-GPU adapter selection), NVDEC / VA-API on Linux and MediaCodec on Android, with backend selection and software fallback in settings.
- **Color & HDR**: Metal, Direct3D 11, wgpu (Vulkan) and WebGL2/WebGPU renderers; selectable HDR output mode (Auto / SDR) and Dolby Vision mapping.
- **Networking & buffering**: explicit HTTP proxy support, configurable read-ahead and back-buffer sizes, and opening/ending skip detection reusing active headers and proxy settings.
- **Controls & diagnostics**: variable speed (with SoundTouch pitch preservation on Web), audio track switching, chapter markers, auto-next episode, independent mute (`M`), live debug HUD (`I`), PNG screenshots (with or without danmaku), background offline GIF export (3s / 5s / 8s), mini player, runtime diagnostics summary and JSON log export, plus customizable conflict-checked shortcuts.
- **Resume anywhere**: playback position is keyed to the file fingerprint (MD5 of the first 16 MiB plus file size), so renaming or moving a file keeps your spot.

### Super-resolution and shader pipeline

Erika probes GPU and kernel capabilities automatically so you can switch upscalers live during playback:

- **Built-in upscalers**: **ArtCNN** (multiple presets), **Anime4K** & **Anime4K Denoise**, **AMD FSR 1.0**, **NVIDIA RTX Video** (Windows), **MetalFX** (Apple), plus **WebGPU upscaling** in the browser.
- **Shader plugins**: load custom CNN upscaler models and mpv-style `//!HOOK MAIN` GLSL / WGSL post-processing shaders (such as CRT filters) via plugins.

### Subtitles (libass)

- Both embedded and external subtitle tracks render natively through libass, reading attached MKV fonts to preserve ASS positioning, outlines and karaoke effects.
- Supports **subtitle timing offset** (`±0.5s` / reset), **style overrides** (size, color, outline, shadow, alignment, vertical margin, bold, override ASS styles), **custom font families and `.ttf/.otf/.ttc` font file registration**, 2x supersampling, removing external subtitle tracks and live cue preview.

### Modular features

| Feature | ID | What it does |
| --- | --- | --- |
| **Danmaku** | `danmaku` | Auto-loads matching `.xml` / `.json`, supports Bilibili XML & DanDanPlay JSON; fingerprint matching and posting; **multi-track toggle, per-track offset & removal**; fine control over outline, shadow, line spacing, font, opacity, speed, region, anti-overlap stacking, row limits and blocklist |
| **Enhancement** | `enhance` | ArtCNN, Anime4K, AMD FSR 1.0, MetalFX, NVIDIA RTX Video, WebGPU upscaling and custom shader plugins |
| **Library** | `library` | Organizes movies, series, seasons and episodes around canonical TMDB identities; local folder scanning, auto-matching and manual match; mounts NipaPlay and DanDanPlay shared libraries |
| **Anime** | `anime` | Home airing timeline and recent watches, weekly schedule, details pages, automatic read-only watched-state sync and ratings/reviews with Bangumi and DanDanPlay |
| **Account** | `account` | Sign in to DanDanPlay and Bangumi |
| **Account sync** | `sync` | Single-file `.ebp` full backup/restore; WebDAV three-way incremental merge sync; tokens and passwords encrypted locally with your sync passphrase |
| **Downloads** | `downloads` | Built-in BitTorrent client (magnet links & `.torrent`) with pause, resume, stream-while-downloading, automatic post-download library scraping and plugin resource search modal |
| **LAN & remote** | `remote` | Serves port `1180` on your LAN: browser WebUI, NipaPlay-compatible LAN discovery / streaming / progress sync, and remote playback control (with device approval / trust) |
| **Network sources** | `sources` | Reserved placeholder module intended for external media server plugins via the [plugin source contract](docs/plugin-sources.md); no built-in sources yet |
| **Plugins** | `plugins` | Toggleable at runtime; see Plugin ecosystem below |
| **Assistant** | `assistant` | Toggleable at runtime; see Built-in assistant and external AI below |

Dependencies between modules are enforced automatically (for instance, sync requires account, remote access requires library). Excluding a required module at build time fails fast with a clear error.

### Plugin ecosystem

Features that do not belong in the core ship as native JavaScript plugins:

- Browse and enable plugins from [erika_plugins](https://github.com/AimesSoft/erika_plugins) inside Settings › Plugins, backed by **mirror acceleration** and **Ed25519 / SHA-256 signature verification**.
- Plugin settings blend natively into the Settings window, with image/GIF galleries, downloader resource search popups (`extend.resourceSearch`), shader injection and AI tool bridges (`extend.agentTools`).
- Distribute standalone `.epk` archives or directories with declared permission scopes (legacy NipaPlay single-file `.js` plugin compatibility was removed in 0.2.1).

### Remote access and headless builds (NAS / Server)

Turning on Settings › LAN and Remote exposes a local-network service on port `1180` (no password, disabled by default — use only on trusted networks):
- **Browser WebUI**: browse the same library and settings from any device on your LAN, with playback decoded directly in the browser.
- **NipaPlay compatibility**: supports NipaPlay LAN discovery, library browsing, range streaming, subtitles and watch-progress writeback.

Every desktop OS also ships a **`headless`** archive without a GUI window for NAS boxes and servers. Run `bin/erika-host` (`bin\erika-host.exe` on Windows) to get the engine ID and a local tokenized WebUI URL (LAN access on port `1180` is enabled on first start). Add server media folders via CLI:

```sh
bin/erika --engine <engine-id> library add-folder --folder '{"url":"file:///srv/anime/"}' --content Anime
bin/erika --engine <engine-id> remote set-port --port 8080
```

`--content` accepts `Anime`, `Series` or `Movie`. Use `systemd` or `launchd` for background operation; on macOS, remove quarantine from unsigned downloads with `xattr -dr com.apple.quarantine <extracted-dir>`.

## Built-in assistant and external AI

Erika is designed for AI collaboration from the protocol layer up, offering two complementary workflows:

1. **Built-in Erika Assistant (optional feature)**:
   - Connects to any **OpenAI-compatible API**, or runs directly through local **desktop Agent CLIs** (auto-detecting `agy`, `claude` and `codex`).
   - Persistent multi-session chat history, on-demand auto-notes, collapsible reasoning, explicit approval prompts for sensitive actions, `see_screen` visual inspection and plugin-provided AI tools (`extend.agentTools`).
   - **Zero-password LAN cross-device assistant peering & auto-discovery** (`LAN Peer`), managed in Settings › LAN and Remote.
2. **External CLI and MCP server**:
   - Every build emits the `erika` CLI and `erika-mcp` MCP server wired to the running instance, with a one-click external AI prompt copy button in Settings › About.

```sh
erika erika open-file --source file:///path/to/anime.mkv
erika media state --player-id video
erika ui inspect
```

AI commands go through the exact same protocol and state guards as UI clicks: disabled actions or missing targets return structured errors rather than blind coordinate clicks.

## Architecture overview

- **Playback belongs to liberika**: Bern's `Video` view supplies a native surface or frame sink; decoding, A/V sync, upscaling, subtitles and danmaku compositing stay inside the kernel while the UI sends commands and reads state.
- **One UI declaration, native builds everywhere**: the interface is declared in Rust `ui!` macros across `erika-ui` and the module `ui` crates, then compiled by Bern into SwiftUI, WinUI 3, GTK 4, Qt 6, Jetpack Compose and Web code. Desktop, mobile and TV share the same engine and protocol with adaptive layouts.
- **True compile-time module stripping**: each of the 9 optional modules owns its own `protocol`, `core` and `ui` crates and can be excluded completely from generated projects:

```sh
# Keep only the minimal shell and core playback
bern build --target macos --release \
  --exclude-module account,danmaku,enhance,anime,library,sync,sources,remote,downloads
```

## Downloads and package sizes

Official binaries and `SHA256SUMS.txt` are published on [GitHub Releases](https://github.com/AimesSoft/Erika/releases) as `Erika-<version>-<system>-<arch>[-headless].<ext>`.

Measured package sizes for **v0.2.1**:

| OS | Architecture | Desktop / Mobile package | Headless package |
| --- | --- | --- | --- |
| **macOS** | `arm64` / `x64` | `.dmg` (25.5 MiB / 28.9 MiB) | `-headless.zip` (26.7 MiB / 28.2 MiB) |
| **Windows** | `x64` / `arm64` | `.msi` (28.0 MiB / 26.2 MiB), `.zip` (33.7 MiB / 32.2 MiB) | `-headless.zip` (28.0 MiB / 26.3 MiB) |
| **Linux** | `x64` / `arm64` | `.deb` (19.1 MiB / 18.5 MiB), `.tar.gz` (23.7 MiB / 22.9 MiB) | `-headless.tar.gz` (19.5 MiB / 18.9 MiB) |
| **Android (Phone/Tablet/TV)** | `arm64` / `armv7` / `x64` | `.apk` (32.9 / 31.9 / 34.6 MiB) | — |
| **iOS & iPadOS** | `arm64` | `.ipa` (37.2 MiB, iOS 16+) | — |
| **Apple TV** | `arm64` | `.ipa` (27.9 MiB) | — |

> **Notes**: macOS, Windows, iOS and Apple TV releases are currently unsigned; sign `.ipa` packages with AltStore or Sideloadly using your Apple ID. Official Linux desktop packages use GTK 4 and link system FFmpeg 8 (requiring Ubuntu 26.04, Arch Linux or a similarly recent distro; older distros can build from source with `ERIKA_USE_SYSTEM_LIBS=0` to bundle static FFmpeg 8).

## Platforms

| Platform | Native UI backend | Video rendering | Playback kernel |
| --- | --- | --- | --- |
| **macOS** | SwiftUI | Metal | liberika |
| **Windows** | WinUI 3 (with multi-GPU selection) | Direct3D 11 | liberika |
| **Linux** | GTK 4 + libadwaita (default); optional Qt 6 (`ui = "qt"`) | wgpu (Vulkan) | liberika |
| **Web** | DOM + WebAssembly | WebCodecs + WebGL2 / WebGPU | liberika browser backend |
| **iOS & iPadOS** | SwiftUI (iOS 16+) | Metal | liberika |
| **Apple TV** | SwiftUI | Metal | liberika |
| **Android & Android TV** | Jetpack Compose | Vulkan (wgpu) | liberika |

Web comes in two modes: `web_app` compiles the Rust engine into WASM for pure static hosting; `web_ui` connects over WebSocket to a native `erika-host`.

## Build from source

1. Install [Rust](https://rustup.rs/) (`rust-toolchain.toml` pins `1.100.1` automatically).
2. Install the matching `bern` CLI (Bern `0.7.4` + latest `master`):

```sh
cargo install --locked --git https://github.com/AimesSoft/Bern --rev c47e284817412db43b3fbec96ca74eff04b7497a bern-cli
```

3. Clone Erika and build liberika's native dependencies once (FFmpeg, dav1d, libass, etc.):

```sh
git clone https://github.com/AimesSoft/Erika.git
cd Erika

ERIKA_LIBERIKA_ROOT="$(python3 web/dependencies.py)"
cargo run --manifest-path "$ERIKA_LIBERIKA_ROOT/Cargo.toml" -p xtask -- \
  deps build --all --profile lgpl --target aarch64-apple-darwin
```

Replace `--target` with your host triple (`cmake`, `meson`, `ninja`, `nasm` and `pkg-config` are required). See [dependencies](docs/dependencies.md#原生播放依赖) and [the release workflow](.github/workflows/release.yml) for Windows, Linux and mobile setup.

4. Build and run:

```sh
bern run                          # Build and launch for this machine
bern build --target <target> --release
bern package --target <target>    # Package an installer/archive
bern doctor                       # Check missing prerequisites per target
```

Supported targets: `macos`, `windows`, `linux`, `web_app`, `web_ui`, `ios`, `tvos`, `android`. To try the **Qt 6 native front end** on Linux, set `ui = "qt"` on the Linux target in `Bern.toml` (recommended with the latest Qt 6 fixes on [Bern `master`](https://github.com/AimesSoft/Bern)).

When hacking on adjacent Bern or liberika checkouts, place them beside Erika and run `cp .cargo/config.local.example.toml .cargo/config.toml`.

## Status

Erika is in active development (`v0.2.5`):

- **Tested on real devices**: macOS, Windows 11, Linux (GTK 4 and Qt 6 on Ubuntu 25.04 GNOME Wayland, plus SteamOS / Steam Deck) and Chrome / modern browsers; real-kernel playback is also verified on iOS, iPadOS, Apple TV and Android.
- **Not yet complete**: the network media sources module (`sources`) is still a placeholder planned for plugin-backed sources; audio delay, forced aspect ratio and picture-in-picture await kernel support; releases do not carry commercial code-signing certificates yet.
- **Recognition gateway**: TV series and movie fingerprint metadata is served by Erika's built-in gateway over plain HTTP for now.

## Repository layout

| Path | Contents |
| --- | --- |
| `Bern.toml` | Application manifest: languages, icons, modules and targets |
| `erika-protocol/` | Shell protocol: state, events and commands |
| `erika-core/` | Shell engine: playback, enhancement, settings, accounts, plugins and built-in assistant |
| `erika-ui/` | Declarative shell UI: windows, sidebar, Home, player, settings and onboarding |
| `erika-store/` | Local SQLite three-layer store (media, fingerprints and progress) |
| `erika-catalog/` | Canonical TMDB identity model and plugin source contract |
| `erika-dandanplay/` | DanDanPlay, Bangumi and recognition gateway client |
| `erika-torrent/` | BitTorrent integration over vendored `third_party/librqbit` |
| `erika-gateway/` | Fingerprint and metadata gateway service |
| `modules/` | Nine optional modules, each split into `protocol`, `core` and `ui` |
| `web/` | Browser playback extension (WebCodecs / WebGPU) and automated tests |
| `server/` | Public cache service for airing schedules and reviews |
| `third_party/` | Patched vendored crates (`librqbit`, `librqbit-dht`) |
| `docs/` | [Technical documentation](docs/README.md) and cross-platform screenshots |
| `design/` | Design specs, interactive prototypes and brand assets |

## License and acknowledgements

Erika's source code is licensed under the [MIT License](LICENSE). Sample posters and third-party icons under `design/assets/`, as well as anime frames shown in README screenshots, belong to their respective copyright holders and are excluded from the MIT license. Erika is a video player and provides no media content.

- [liberika](https://github.com/AimesSoft/liberika): Rust playback kernel (MPL-2.0)
- [Bern](https://github.com/AimesSoft/Bern): Multi-platform native UI framework (MIT)
- [FFmpeg](https://ffmpeg.org/) (LGPL build), [dav1d](https://code.videolan.org/videolan/dav1d), [libass](https://github.com/libass/libass): decoding and subtitle rendering
- [ArtCNN](https://github.com/Artoriuz/ArtCNN), [Anime4K](https://github.com/bloc97/Anime4K), AMD FSR 1.0: real-time super-resolution
- [librqbit](https://github.com/ikatson/rqbit): BitTorrent engine
- [DanDanPlay](https://www.dandanplay.com/), [Bangumi](https://bgm.tv/), [bangumi-data](https://github.com/bangumi-data/bangumi-data), [TMDB](https://www.themoviedb.org/): danmaku, anime metadata and airing schedules
- [Misaka Danmu Server](https://github.com/l429609201/misaka_danmu_server): TV series and movie recognition
- [Boa](https://github.com/boa-dev/boa): JavaScript engine for platforms without a system JS runtime
- [NipaPlay](https://github.com/AimesSoft/NipaPlay-Reload): inspiration and protocol compatibility for scanning, downloads, sync and remote access
- [mpv](https://mpv.io/): Erika's role model
