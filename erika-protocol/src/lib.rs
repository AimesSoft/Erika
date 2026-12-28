//! The protocol of Erika's shell: the look, and the player that sits above
//! every page. The interface, the command line and the MCP server all go
//! through these commands. Pages come from the modules.

#[bern::protocol(namespace = "erika", version = 1)]
pub mod erika {
    use bern::media::MediaSource;
    use bern::prelude::*;

    /// The four accent colors of the design.
    #[value]
    pub enum Accent {
        #[label(tr! { "zh-Hans" => "绯红", "en" => "Crimson" })]
        Crimson,
        #[label(tr! { "zh-Hans" => "群青", "en" => "Ultramarine" })]
        Ultramarine,
        #[label(tr! { "zh-Hans" => "荧绿", "en" => "Neon" })]
        Neon,
        /// The icon's hat, from the satin ribbon of Erika's headdress.
        #[label(tr! { "zh-Hans" => "缎带粉", "en" => "Ribbon Pink" })]
        Ribbon,
    }

    #[value]
    pub enum Appearance {
        #[label(tr! { "zh-Hans" => "跟随系统", "en" => "System" })]
        System,
        #[label(tr! { "zh-Hans" => "浅色", "en" => "Light" })]
        Light,
        #[label(tr! { "zh-Hans" => "深色", "en" => "Dark" })]
        Dark,
    }

    /// The icon the system shows for the app, chosen in Appearance:
    /// `Default` is `[app.icon]`, `Skin` is `[app.alternate_icons.skin]`.
    #[value]
    pub enum AppIcon {
        #[label(tr! { "zh-Hans" => "默认", "en" => "Default" })]
        Default,
        #[label(tr! { "zh-Hans" => "肤色", "en" => "Skin" })]
        Skin,
    }

    #[value]
    pub enum SettingsPage {
        #[label(tr! { "zh-Hans" => "通用", "en" => "General" })]
        General,
        #[label(tr! { "zh-Hans" => "账号", "en" => "Account" })]
        Account,
        #[label(tr! { "zh-Hans" => "外观", "en" => "Appearance" })]
        Appearance,
        #[label(tr! { "zh-Hans" => "播放", "en" => "Playback" })]
        Player,
        #[label(tr! { "zh-Hans" => "弹幕", "en" => "Danmaku" })]
        Danmaku,
        #[label(tr! { "zh-Hans" => "媒体库", "en" => "Library" })]
        Library,
        #[label(tr! { "zh-Hans" => "新番", "en" => "New Shows" })]
        Anime,
        #[label(tr! { "zh-Hans" => "账号同步", "en" => "Account Sync" })]
        Sync,
        #[label(tr! { "zh-Hans" => "网络媒体源", "en" => "Network Sources" })]
        Sources,
        #[label(tr! { "zh-Hans" => "局域网与远程", "en" => "LAN and Remote" })]
        Remote,
        #[label(tr! { "zh-Hans" => "下载", "en" => "Downloads" })]
        Downloads,
        #[label(tr! { "zh-Hans" => "画质增强", "en" => "Upscaling" })]
        Enhance,
        #[label(tr! { "zh-Hans" => "可选功能", "en" => "Optional Features" })]
        Optional,
        #[label(tr! { "zh-Hans" => "插件", "en" => "Plugins" })]
        Plugins,
        #[label(tr! { "zh-Hans" => "快捷键", "en" => "Keyboard Shortcuts" })]
        Keys,
        #[label(tr! { "zh-Hans" => "运行日志", "en" => "Runtime Logs" })]
        Logs,
        #[label(tr! { "zh-Hans" => "关于", "en" => "About" })]
        About,
    }

    #[value]
    pub enum StartupPage {
        #[label(tr! { "zh-Hans" => "首页", "en" => "Home" })]
        Home,
        #[label(tr! { "zh-Hans" => "媒体库", "en" => "Library" })]
        Library,
        #[label(tr! { "zh-Hans" => "播放器", "en" => "Player" })]
        Player,
    }

    #[value]
    pub enum PlaybackEnd {
        #[label(tr! { "zh-Hans" => "暂停", "en" => "Pause" })]
        Pause,
        #[label(tr! { "zh-Hans" => "退出播放", "en" => "Exit playback" })]
        Exit,
        #[label(tr! { "zh-Hans" => "自动连播下一集", "en" => "Auto-play next episode" })]
        Next,
    }

    #[value]
    pub enum PlayerBackAction {
        #[label(tr! { "zh-Hans" => "收起为小窗口", "en" => "Minimize to mini player" })]
        Minimize,
        #[label(tr! { "zh-Hans" => "退出播放", "en" => "Exit playback" })]
        Close,
    }

    #[value]
    pub enum InterfaceLanguage {
        #[label(tr! { "zh-Hans" => "跟随系统", "en" => "System" })]
        System,
        #[label(tr! { "zh-Hans" => "简体中文", "en" => "Simplified Chinese" })]
        Chinese,
        #[label(tr! { "zh-Hans" => "English", "en" => "English" })]
        English,
    }

    #[value]
    pub enum UpdateChannel {
        #[label(tr! { "zh-Hans" => "稳定版", "en" => "Stable" })]
        Stable,
        #[label(tr! { "zh-Hans" => "预览版", "en" => "Preview" })]
        Preview,
    }

    #[value]
    pub enum PlaybackSpeed {
        #[label(tr! { "zh-Hans" => "1.0×", "en" => "1.0×" })]
        Normal,
        #[label(tr! { "zh-Hans" => "0.5×", "en" => "0.5×" })]
        Half,
        #[label(tr! { "zh-Hans" => "0.75×", "en" => "0.75×" })]
        Slow,
        #[label(tr! { "zh-Hans" => "1.25×", "en" => "1.25×" })]
        Fast,
        #[label(tr! { "zh-Hans" => "1.5×", "en" => "1.5×" })]
        Faster,
        #[label(tr! { "zh-Hans" => "2.0×", "en" => "2.0×" })]
        Double,
    }

    /// A rate the speed menu offers: the six of the preference, or those a
    /// plugin adds.
    #[value]
    pub struct SpeedOption {
        pub id: String,
        pub rate: f64,
        #[content]
        pub label: String,
        pub selected: bool,
    }

    /// One of what a link's page offers, such as the episodes of a video,
    /// for the user to pick.
    #[value]
    pub struct LinkChoice {
        pub id: String,
        #[content]
        pub title: String,
        pub preferred: bool,
    }

    /// A folder a plugin suggests downloading into.
    #[value]
    pub struct FolderSuggestion {
        pub id: String,
        #[content]
        pub title: String,
        pub folder: MediaSource,
    }

    /// One search source exposed by an enabled resource-search plugin.
    #[value]
    pub struct ResourceSearchSource {
        pub id: String,
        #[content]
        pub name: String,
    }

    /// One torrent/magnet search result returned by a resource-search plugin.
    #[value]
    pub struct ResourceSearchItem {
        pub id: String,
        #[content]
        pub title: String,
        pub magnet: String,
        #[content]
        pub size: String,
        #[content]
        pub date: String,
        #[content]
        pub fansub: String,
        #[content]
        pub source: String,
        #[content]
        pub meta: String,
        pub first: bool,
    }

    /// State of the downloader's plugin resource search modal.
    #[value]
    pub struct ResourceSearchState {
        pub open: bool,
        #[content]
        pub query: String,
        pub source: String,
        pub searching: bool,
        #[content]
        pub error: String,
        pub items: Vec<ResourceSearchItem>,
        pub has_items: bool,
    }

    /// An inbound LAN peer assistant request awaiting local confirmation
    /// when `TokenAndApproval` mode is active.
    #[value]
    pub struct PeerAsking {
        pub id: i64,
        #[content]
        pub remote_addr: String,
        #[content]
        pub kind: String,
        #[content]
        pub summary: String,
    }

    #[value]
    pub enum DanmakuArea {
        #[label(tr! { "zh-Hans" => "半屏", "en" => "Half" })]
        Half,
        #[label(tr! { "zh-Hans" => "1/4", "en" => "1/4" })]
        Quarter,
        #[label(tr! { "zh-Hans" => "全屏", "en" => "Full" })]
        Full,
    }

    #[value]
    pub enum HdrOutputMode {
        #[label(tr! { "zh-Hans" => "自动（HDR 直通）", "en" => "Auto (HDR Passthrough)" })]
        Auto,
        #[label(tr! { "zh-Hans" => "SDR 色调映射", "en" => "SDR Tone Mapping" })]
        Sdr,
    }

    #[value]
    pub enum DecodeBackend {
        #[label(tr! { "zh-Hans" => "自动", "en" => "Auto" })]
        Auto,
        #[label(tr! { "zh-Hans" => "软件解码", "en" => "Software" })]
        Software,
        #[label(tr! { "zh-Hans" => "CUDA / NVDEC", "en" => "CUDA / NVDEC" })]
        Cuda,
        #[label(tr! { "zh-Hans" => "VA-API", "en" => "VA-API" })]
        Vaapi,
        #[label(tr! { "zh-Hans" => "MediaCodec（Surface 直通）", "en" => "MediaCodec (Surface)" })]
        MediaCodec,
        #[label(tr! { "zh-Hans" => "MediaCodec（ByteBuffer）", "en" => "MediaCodec (ByteBuffer)" })]
        MediaCodecByteBuffer,
    }

    #[value]
    pub enum RendererBackend {
        #[label(tr! { "zh-Hans" => "自动", "en" => "Auto" })]
        Auto,
        #[label(tr! { "zh-Hans" => "平台原生", "en" => "Platform Native" })]
        PlatformNative,
        #[label(tr! { "zh-Hans" => "wgpu", "en" => "wgpu" })]
        Wgpu,
    }

    #[value]
    pub enum DanmakuShadowStyle {
        #[label(tr! { "zh-Hans" => "无", "en" => "None" })]
        None,
        #[label(tr! { "zh-Hans" => "柔和", "en" => "Soft" })]
        Soft,
        #[label(tr! { "zh-Hans" => "中等", "en" => "Medium" })]
        Medium,
        #[label(tr! { "zh-Hans" => "强烈", "en" => "Strong" })]
        Strong,
    }

    #[value]
    pub enum SubtitleColor {
        #[label(tr! { "zh-Hans" => "默认", "en" => "Default" })]
        Default,
        #[label(tr! { "zh-Hans" => "白色", "en" => "White" })]
        White,
        #[label(tr! { "zh-Hans" => "黄色", "en" => "Yellow" })]
        Yellow,
        #[label(tr! { "zh-Hans" => "青色", "en" => "Cyan" })]
        Cyan,
        #[label(tr! { "zh-Hans" => "绿色", "en" => "Green" })]
        Green,
    }

    #[value]
    pub enum SubtitleAlignment {
        #[label(tr! { "zh-Hans" => "默认", "en" => "Default" })]
        Default,
        #[label(tr! { "zh-Hans" => "底部居中", "en" => "Bottom" })]
        Bottom,
        #[label(tr! { "zh-Hans" => "顶部居中", "en" => "Top" })]
        Top,
    }

    #[value]
    pub enum GifQuality {
        #[label(tr! { "zh-Hans" => "标准", "en" => "Normal" })]
        Normal,
        #[label(tr! { "zh-Hans" => "高质量", "en" => "High" })]
        High,
    }

    #[value]
    pub struct GpuAdapterOption {
        pub id: String,
        #[content]
        pub name: String,
    }

    #[value]
    pub struct DanmakuTrackItem {
        pub id: i64,
        #[content]
        pub name: String,
        #[content]
        pub source: String,
        pub enabled: bool,
        pub offset_seconds: f64,
        #[content]
        pub offset_text: String,
        pub count: i64,
    }

    #[value]
    pub struct SubtitleStyleSettings {
        pub color: SubtitleColor,
        pub outline_width: f64,
        pub shadow_depth: f64,
        pub alignment: SubtitleAlignment,
        pub margin_vertical: f64,
        pub bold: bool,
        #[content]
        pub font_family: String,
        #[content]
        pub font_file: String,
        pub override_ass: bool,
    }

    #[value]
    pub enum FeaturePreset {
        #[label(tr! { "zh-Hans" => "纯粹播放", "en" => "Pure playback" })]
        Pure,
        #[label(tr! { "zh-Hans" => "看番", "en" => "Anime" })]
        Anime,
        #[label(tr! { "zh-Hans" => "全都要", "en" => "Everything" })]
        All,
    }

    #[value]
    pub enum PluginCategory {
        #[label(tr! { "zh-Hans" => "全部", "en" => "All" })]
        All,
        #[label(tr! { "zh-Hans" => "弹幕", "en" => "Danmaku" })]
        Danmaku,
        #[label(tr! { "zh-Hans" => "画面", "en" => "Picture" })]
        Picture,
        #[label(tr! { "zh-Hans" => "工具", "en" => "Tools" })]
        Tools,
        #[label(tr! { "zh-Hans" => "外观", "en" => "Appearance" })]
        Appearance,
    }

    #[value]
    pub enum PluginTab {
        #[label(tr! { "zh-Hans" => "市场", "en" => "Market" })]
        Market,
        #[label(tr! { "zh-Hans" => "已安装", "en" => "Installed" })]
        Installed,
    }
    #[value]
    pub struct Preferences {
        pub auto_updates: bool,
        pub reduce_motion: bool,
        pub remember_position: bool,
        pub hardware_decode: bool,
        pub show_danmaku: bool,
        pub auto_match: bool,
        pub load_danmaku_before_play: bool,
        pub sync_storage: bool,
        pub merge_seasons: bool,
        pub library_sources_only: bool,
        pub startup: StartupPage,
        pub playback_end: PlaybackEnd,
        pub player_back: PlayerBackAction,
        pub language: InterfaceLanguage,
        pub update_channel: UpdateChannel,
        pub speed: PlaybackSpeed,
        pub danmaku_area: DanmakuArea,
        pub hdr_output: HdrOutputMode,
        pub decode_backend: DecodeBackend,
        pub renderer_backend: RendererBackend,
        pub screenshot_with_danmaku: bool,
        /// `"0"` for the system default adapter, or a decimal LUID.
        #[content]
        pub gpu_adapter: String,
        pub gpu_adapters: Vec<GpuAdapterOption>,
        pub has_gpu_adapters: bool,
        #[content]
        pub http_proxy: String,
        /// `0` uses the engine default (2 MiB).
        pub http_read_ahead_mb: i64,
        /// `0` uses the engine default (16 MiB).
        pub http_back_buffer_mb: i64,
        pub is_windows: bool,
        pub is_linux: bool,
        pub is_android: bool,
        pub is_web: bool,
    }
    #[value]
    pub struct FeatureSelection {
        pub account: bool,
        pub danmaku: bool,
        pub enhance: bool,
        pub library: bool,
        /// The New Shows feature; runtime `modules.anime` also serves library details.
        pub anime: bool,
        pub sync: bool,
        pub sources: bool,
        pub remote: bool,
        pub downloads: bool,
        /// Plugins run; they are Erika's own, not a module.
        pub plugins: bool,
        /// Built-in assistant; Erika runs it itself, not a module.
        pub assistant: bool,
    }
    /// The individual setting shown in search, localized by the interface.
    #[value]
    pub enum SettingItem {
        #[label(tr! { "zh-Hans" => "弹弹play 账号登录", "en" => "Dandanplay Account" })]
        Account,
        #[label(tr! { "zh-Hans" => "启动时打开", "en" => "Open at Startup" })]
        Startup,
        #[label(tr! { "zh-Hans" => "界面语言", "en" => "Interface Language" })]
        Language,
        #[label(tr! { "zh-Hans" => "自动检查更新", "en" => "Automatically Check for Updates" })]
        AutoUpdates,
        #[label(tr! { "zh-Hans" => "更新通道", "en" => "Update Channel" })]
        UpdateChannel,
        #[label(tr! { "zh-Hans" => "主题色", "en" => "Accent Color" })]
        Accent,
        #[label(tr! { "zh-Hans" => "明暗", "en" => "Appearance" })]
        Appearance,
        #[label(tr! { "zh-Hans" => "减少动态效果", "en" => "Reduce Motion" })]
        ReduceMotion,
        #[label(tr! { "zh-Hans" => "默认倍速", "en" => "Default Speed" })]
        Speed,
        #[label(tr! { "zh-Hans" => "片头／片尾跳过提示", "en" => "Opening / Ending Skip Hint" })]
        SkipIntro,
        #[label(tr! { "zh-Hans" => "记住播放位置", "en" => "Remember Playback Position" })]
        RememberPosition,
        #[label(tr! { "zh-Hans" => "播完后操作", "en" => "After Playback" })]
        PlaybackEnd,
        #[label(tr! { "zh-Hans" => "播放时返回", "en" => "Back While Playing" })]
        PlayerBack,
        #[label(tr! { "zh-Hans" => "画框圆角", "en" => "Frame Corners" })]
        FrameCorners,
        #[label(tr! { "zh-Hans" => "硬件解码", "en" => "Hardware Decoding" })]
        HardwareDecode,
        #[label(tr! { "zh-Hans" => "HDR 输出", "en" => "HDR Output" })]
        HdrOutput,
        #[label(tr! { "zh-Hans" => "解码后端", "en" => "Decode Backend" })]
        DecodeBackend,
        #[label(tr! { "zh-Hans" => "渲染后端", "en" => "Renderer Backend" })]
        RendererBackend,
        #[label(tr! { "zh-Hans" => "渲染显卡", "en" => "GPU Adapter" })]
        GpuAdapter,
        #[label(tr! { "zh-Hans" => "截图包含弹幕", "en" => "Include Danmaku in Screenshots" })]
        ScreenshotWithDanmaku,
        #[label(tr! { "zh-Hans" => "HTTP 代理", "en" => "HTTP Proxy" })]
        HttpProxy,
        #[label(tr! { "zh-Hans" => "网络缓冲", "en" => "HTTP Buffers" })]
        HttpBuffers,
        #[label(tr! { "zh-Hans" => "显示弹幕", "en" => "Show Danmaku" })]
        ShowDanmaku,
        #[label(tr! { "zh-Hans" => "弹幕不透明度", "en" => "Danmaku Opacity" })]
        DanmakuOpacity,
        #[label(tr! { "zh-Hans" => "弹幕字号", "en" => "Danmaku Font Size" })]
        DanmakuFontSize,
        #[label(tr! { "zh-Hans" => "弹幕显示区域", "en" => "Danmaku Display Area" })]
        DanmakuArea,
        #[label(tr! { "zh-Hans" => "弹幕描边与阴影", "en" => "Danmaku Outline and Shadow" })]
        DanmakuAppearance,
        #[label(tr! { "zh-Hans" => "弹幕数量与堆叠限制", "en" => "Danmaku Limits and Stacking" })]
        DanmakuDensityLimits,
        #[label(tr! { "zh-Hans" => "弹幕字体", "en" => "Danmaku Font" })]
        DanmakuFont,
        #[label(tr! { "zh-Hans" => "弹幕屏蔽词", "en" => "Danmaku Block Words" })]
        DanmakuBlockWords,
        #[label(tr! { "zh-Hans" => "弹弹play 自动匹配", "en" => "Automatically Match with Dandanplay" })]
        AutoMatch,
        #[label(tr! { "zh-Hans" => "播放前加载弹幕", "en" => "Load Danmaku Before Playback" })]
        LoadDanmakuBeforePlay,
        #[label(tr! { "zh-Hans" => "挂载本地弹幕", "en" => "Mount Local Danmaku" })]
        MountDanmaku,
        #[label(tr! { "zh-Hans" => "仅显示来源", "en" => "Sources Only" })]
        LibrarySourcesOnly,
        #[label(tr! { "zh-Hans" => "同步与存储", "en" => "Sync and Storage" })]
        SyncStorage,
        #[label(tr! { "zh-Hans" => "限制最大下载速度", "en" => "Limit Download Speed" })]
        DownloadSpeedLimit,
        #[label(tr! { "zh-Hans" => "新番数据源", "en" => "New Shows Source" })]
        SeasonSource,
        #[label(tr! { "zh-Hans" => "默认超分辨率", "en" => "Default Upscaling" })]
        DefaultEnhancement,
        #[label(tr! { "zh-Hans" => "默认画面滤镜", "en" => "Default Picture Filter" })]
        DefaultFilter,
        #[label(tr! { "zh-Hans" => "可选功能预设", "en" => "Optional Feature Presets" })]
        Presets,
        #[label(tr! { "zh-Hans" => "启用账号", "en" => "Enable Account" })]
        EnableAccount,
        #[label(tr! { "zh-Hans" => "启用弹幕", "en" => "Enable Danmaku" })]
        EnableDanmaku,
        #[label(tr! { "zh-Hans" => "启用画质增强", "en" => "Enable Upscaling" })]
        EnableEnhance,
        #[label(tr! { "zh-Hans" => "启用媒体库", "en" => "Enable Library" })]
        EnableLibrary,
        #[label(tr! { "zh-Hans" => "启用新番", "en" => "Enable New Shows" })]
        EnableAnime,
        #[label(tr! { "zh-Hans" => "启用账号同步", "en" => "Enable Account Sync" })]
        EnableSync,
        #[label(tr! { "zh-Hans" => "启用网络媒体源", "en" => "Enable Network Sources" })]
        EnableSources,
        #[label(tr! { "zh-Hans" => "启用局域网与远程", "en" => "Enable LAN and Remote" })]
        EnableRemote,
        #[label(tr! { "zh-Hans" => "启用下载", "en" => "Enable Downloads" })]
        EnableDownloads,
        #[label(tr! { "zh-Hans" => "启用插件", "en" => "Enable Plugins" })]
        EnablePlugins,
        #[label(tr! { "zh-Hans" => "启用助手", "en" => "Enable Assistant" })]
        EnableAssistant,
        #[label(tr! { "zh-Hans" => "插件市场与已安装插件", "en" => "Plugin Marketplace and Installed Plugins" })]
        Plugins,
        #[label(tr! { "zh-Hans" => "快捷键", "en" => "Keyboard Shortcuts" })]
        Keys,
        #[label(tr! { "zh-Hans" => "运行日志", "en" => "Runtime Logs" })]
        Logs,
        #[label(tr! { "zh-Hans" => "开源地址", "en" => "Source Code" })]
        SourceCode,
    }

    /// A concrete setting and the section containing it.
    #[value]
    pub struct SettingResult {
        pub id: String,
        pub page: SettingsPage,
        pub item: SettingItem,
    }
    /// What a plugin declares it may do.
    #[value]
    pub enum PluginPermission {
        #[label(tr! { "zh-Hans" => "链接解析", "en" => "Link resolution" })]
        UrlResolve,
        #[label(tr! { "zh-Hans" => "播放器控制", "en" => "Player control" })]
        PlayerControl,
        #[label(tr! { "zh-Hans" => "弹幕修改", "en" => "Modify danmaku" })]
        ModifyDanmaku,
        #[label(tr! { "zh-Hans" => "弹幕引擎", "en" => "Danmaku engine" })]
        DanmakuRenderer,
        #[label(tr! { "zh-Hans" => "媒体库读取", "en" => "Read library" })]
        LibraryRead,
        #[label(tr! { "zh-Hans" => "媒体库写入", "en" => "Modify library" })]
        LibraryWrite,
        #[label(tr! { "zh-Hans" => "导入媒体来源", "en" => "Import media sources" })]
        LibrarySources,
        #[label(tr! { "zh-Hans" => "弹窗显示", "en" => "Dialogs" })]
        Dialog,
        #[label(tr! { "zh-Hans" => "设置读取", "en" => "Read settings" })]
        SettingsRead,
        #[label(tr! { "zh-Hans" => "设置修改", "en" => "Modify settings" })]
        SettingsModify,
        #[label(tr! { "zh-Hans" => "数据存储", "en" => "Storage" })]
        Storage,
        #[label(tr! { "zh-Hans" => "系统覆盖", "en" => "System override" })]
        SystemOverride,
        #[label(tr! { "zh-Hans" => "网络", "en" => "Network" })]
        Network,
        /// Erika's own: a drawing over the picture, such as a progress
        /// line along its bottom.
        #[label(tr! { "zh-Hans" => "播放画面叠加", "en" => "Player overlay" })]
        PlayerOverlay,
        /// Change the player's on-screen HUD layout (for example, MPV style).
        #[label(tr! { "zh-Hans" => "播放界面布局", "en" => "Player layout" })]
        PlayerLayout,
        /// Allow dragging the player window from anywhere on the video area.
        #[label(tr! { "zh-Hans" => "画面拖动窗口", "en" => "Window drag" })]
        PlayerWindowDrag,
        /// In-process Bern CLI access (`bern.cli`), allowing a plugin to invoke
        /// Erika's commands and queries directly.
        #[label(tr! { "zh-Hans" => "应用命令", "en" => "Application commands" })]
        Cli,
        /// Bundled super-resolution models (`.esr` or supported mpv CNN shaders).
        #[label(tr! { "zh-Hans" => "超分模型", "en" => "Upscaler models" })]
        PictureUpscaler,
        /// Bundled RGB post-processing shaders (e.g. CRT filters).
        #[label(tr! { "zh-Hans" => "画面滤镜", "en" => "Picture filters" })]
        PictureFilter,
        /// LAN cross-device assistant interop: configure local peer server,
        /// access tokens, and paired remote Erika assistants.
        #[label(tr! { "zh-Hans" => "局域网助手互联", "en" => "LAN assistant interop" })]
        AgentPeers,
        /// Load SHA-256-verified external JavaScript bundles declared in `requires`.
        #[label(tr! { "zh-Hans" => "外部脚本", "en" => "External scripts" })]
        ExternalScript,
    }
    #[value]
    pub struct PluginTag {
        pub id: String,
        pub permission: PluginPermission,
    }

    /// A prerequisite plugin declared in `pluginDepends` and its current status.
    #[value]
    pub struct PluginDepend {
        pub id: String,
        #[content]
        pub name: String,
        pub installed: bool,
        pub enabled: bool,
    }

    /// The symbol a plugin without its own `icon.png` shows, by the name
    /// its `iconId` gives.
    #[value]
    pub enum PluginIcon {
        Puzzle,
        EyeSlash,
        Filter,
        Shield,
        Tv,
        Scissors,
        External,
        Music,
        Palette,
        Bubble,
        Speed,
        Link,
        Download,
        Check,
        Sparkles,
        Folder,
        Film,
        Star,
        Gear,
        Sliders,
        Back,
    }

    /// A plugin of the market or one installed, in the words of its author.
    #[value]
    pub struct Plugin {
        pub id: String,
        #[content]
        pub name: String,
        #[content]
        pub author: String,
        #[content]
        pub description: String,
        #[content]
        pub version: String,
        /// The permissions it declares.
        pub tags: Vec<PluginTag>,
        pub category: PluginCategory,
        pub icon: PluginIcon,
        /// Its `icon.png`, 256 × 256, when it has one.
        pub image: Option<MediaSource>,
        /// Its GitHub page, when known.
        pub github: String,
        pub installed: bool,
        pub enabled: bool,
        /// Running: its script loaded without an error.
        pub loaded: bool,
        /// The market has a newer version.
        pub update: bool,
        /// Being downloaded.
        pub busy: bool,
        /// What it needs that Erika cannot give; empty when everything
        /// works.
        #[content]
        pub unsupported: String,
        #[content]
        pub error: String,
        pub has_settings: bool,
        /// Prerequisite plugins declared in `pluginDepends`.
        pub depends: Vec<PluginDepend>,
        /// Missing (uninstalled) prerequisite plugin names; empty when satisfied.
        #[content]
        pub missing_depends: String,
        /// Installed-but-disabled prerequisite plugin names; empty when all are enabled.
        #[content]
        pub disabled_depends: String,
    }

    #[value]
    pub enum PluginEntryKind {
        Action,
        Switch,
        Text,
        /// One of the theme's colors, as `PluginColor` names them.
        Color,
    }

    /// A color a plugin draws in: one of the theme's, so it holds in light
    /// and dark appearance alike.
    #[value]
    pub enum PluginColor {
        #[label(tr! { "zh-Hans" => "强调色", "en" => "Accent" })]
        Accent,
        #[label(tr! { "zh-Hans" => "红", "en" => "Red" })]
        Red,
        #[label(tr! { "zh-Hans" => "橙", "en" => "Orange" })]
        Orange,
        #[label(tr! { "zh-Hans" => "绿", "en" => "Green" })]
        Green,
        #[label(tr! { "zh-Hans" => "白", "en" => "White" })]
        White,
    }

    /// A setting a running plugin puts in playback settings: its
    /// `pluginUIEntries` item with `placement: 'playerMenu'`.
    #[value]
    pub struct PluginMenuRow {
        /// `plugin/id`: what tells the rows apart.
        pub key: String,
        pub plugin: String,
        pub id: String,
        #[content]
        pub title: String,
        pub kind: PluginEntryKind,
        pub on: bool,
        pub color: PluginColor,
    }

    /// What a block of a Markdown document is.
    #[value]
    pub enum DocKind {
        /// `#`
        Title,
        /// `##`
        Heading,
        /// `###` and smaller.
        Subheading,
        Paragraph,
        /// An item of a list: `marker` is its bullet or number.
        Item,
        Quote,
        Code,
        Rule,
        /// `image` is the picture.
        Image,
        /// A row of a two-column table: `text` names what `detail` says.
        Term,
    }

    /// One block of a Markdown document, its words in inline Markdown
    /// (emphasis, code and links), as `Text(markdown: true)` shows them.
    #[value]
    pub struct DocBlock {
        pub id: i64,
        pub kind: DocKind,
        #[content]
        pub text: String,
        #[content]
        pub detail: String,
        #[content]
        pub marker: String,
        /// How deep a list item stands, 0 for the outermost.
        pub depth: i64,
        pub image: Option<MediaSource>,
    }

    /// A plugin's page: what the market or the plugin tells of it, and its
    /// `README.md`.
    #[value]
    pub struct PluginInfo {
        pub open: bool,
        pub plugin: Option<Plugin>,
        /// The README is being read.
        pub loading: bool,
        #[content]
        pub error: String,
        pub blocks: Vec<DocBlock>,
    }

    /// One selectable option of a plugin's `selectSetting`.
    #[value]
    pub struct PluginSettingOption {
        pub value: String,
        #[content]
        pub label: String,
    }

    /// The native control kind for one plugin setting injected into Settings.
    #[value]
    pub enum PluginSettingKind {
        Switch,
        Select,
        Text,
        Secret,
        Action,
    }

    /// One setting entry contributed by an enabled plugin into native Settings.
    #[value]
    pub struct PluginSettingEntry {
        pub plugin_id: String,
        pub id: String,
        /// Unique key `"{plugin_id}:{id}"`.
        pub key: String,
        #[content]
        pub label: String,
        #[content]
        pub prompt: String,
        pub kind: PluginSettingKind,
        pub checked: bool,
        #[content]
        pub value: String,
        pub options: Vec<PluginSettingOption>,
    }

    /// One plugin's grouped native `Section` inside a target `SettingsPage`.
    #[value]
    pub struct PluginSettingSection {
        /// Unique section key `"{plugin_id}:{page:?}"`.
        pub key: String,
        pub plugin_id: String,
        #[content]
        pub title: String,
        pub page: SettingsPage,
        pub entries: Vec<PluginSettingEntry>,
    }

    /// Message dialog shown when a plugin action returns text or calls `ui.showDialog`.
    #[value]
    pub struct PluginPanel {
        pub has_message: bool,
        #[content]
        pub message_title: String,
        #[content]
        pub message: String,
    }

    /// Inbound access policy for the native LAN assistant interop server.
    #[value]
    pub enum LanPeerAuthMode {
        #[label(tr! { "zh-Hans" => "免密直连", "en" => "Direct (No Token)" })]
        Open,
        #[label(tr! { "zh-Hans" => "密钥验证", "en" => "Token Only" })]
        TokenOnly,
        #[label(tr! { "zh-Hans" => "本机确认", "en" => "Host Approval" })]
        TokenAndApproval,
        #[label(tr! { "zh-Hans" => "仅只读", "en" => "Read Only" })]
        ReadOnly,
    }

    /// Permission bundle when pairing a remote LAN peer device.
    #[value]
    pub enum LanPeerPermissions {
        #[label(tr! { "zh-Hans" => "对话与命令", "en" => "Ask & CLI" })]
        Full,
        #[label(tr! { "zh-Hans" => "仅对话", "en" => "Ask Only" })]
        DelegateOnly,
        #[label(tr! { "zh-Hans" => "仅命令", "en" => "CLI Only" })]
        CliOnly,
    }

    #[value]
    pub struct LanPeerUrl {
        #[content]
        pub url: String,
    }

    #[value]
    pub struct LanDiscoveredPeer {
        pub peer_id: String,
        #[content]
        pub name: String,
        #[content]
        pub base_url: String,
        pub requires_token: bool,
        pub paired: bool,
    }

    #[value]
    pub struct LanConfiguredPeer {
        pub id: String,
        #[content]
        pub name: String,
        #[content]
        pub base_url: String,
        pub allow_delegate: bool,
        pub allow_cli: bool,
        #[content]
        pub status_text: String,
    }

    /// Native state for LAN cross-device assistant interop shown in Settings › LAN and Remote.
    #[value]
    pub struct LanPeersState {
        pub active: bool,
        pub server_enabled: bool,
        pub server_running: bool,
        pub discoverable: bool,
        #[content]
        pub device_name: String,
        pub port: i64,
        pub auth_mode: LanPeerAuthMode,
        pub has_token: bool,
        #[content]
        pub token_preview: String,
        pub lan_urls: Vec<LanPeerUrl>,
        pub discovered: Vec<LanDiscoveredPeer>,
        pub peers: Vec<LanConfiguredPeer>,
        pub scanning: bool,
        #[content]
        pub status: String,
        #[content]
        pub error: String,
        pub saved_revision: i64,
    }

    #[value]
    pub enum OnboardingPreset {
        #[label(tr! { "zh-Hans" => "纯粹播放", "en" => "Pure playback" })]
        Pure,
        #[label(tr! { "zh-Hans" => "看番", "en" => "Anime" })]
        Anime,
        #[label(tr! { "zh-Hans" => "全都要", "en" => "Everything" })]
        All,
        #[label(tr! { "zh-Hans" => "自己挑", "en" => "Custom" })]
        Custom,
    }
    /// The optional modules, by their names.
    #[value]
    pub enum FeatureModule {
        #[label(tr! { "zh-Hans" => "账号", "en" => "Account" })]
        Account,
        #[label(tr! { "zh-Hans" => "弹幕", "en" => "Danmaku" })]
        Danmaku,
        #[label(tr! { "zh-Hans" => "画质增强", "en" => "Upscaling" })]
        Enhance,
        #[label(tr! { "zh-Hans" => "媒体库", "en" => "Library" })]
        Library,
        #[label(tr! { "zh-Hans" => "新番", "en" => "New Shows" })]
        Anime,
        #[label(tr! { "zh-Hans" => "账号同步", "en" => "Account Sync" })]
        Sync,
        #[label(tr! { "zh-Hans" => "网络媒体源", "en" => "Network Sources" })]
        Sources,
        #[label(tr! { "zh-Hans" => "局域网与远程", "en" => "LAN and Remote" })]
        Remote,
        #[label(tr! { "zh-Hans" => "下载", "en" => "Downloads" })]
        Downloads,
        #[label(tr! { "zh-Hans" => "插件", "en" => "Plugins" })]
        Plugins,
        #[label(tr! { "zh-Hans" => "助手", "en" => "Assistant" })]
        Assistant,
    }
    #[value]
    pub struct OnboardingModule {
        pub id: String,
        pub module: FeatureModule,
        pub enabled: bool,
    }
    #[value]
    pub struct Onboarding {
        pub visible: bool,
        pub step: i64,
        pub preview_revision: i64,
        /// The preset the selection is exactly, or `Custom`.
        pub preset: OnboardingPreset,
        pub features: FeatureSelection,
        pub modules: Vec<OnboardingModule>,
        pub count: i64,
    }

    /// What the toast says. The interface's own notices come from its
    /// buttons; the others carry what they name.
    #[value]
    pub enum Notice {
        #[label(tr! { "zh-Hans" => "弹幕已发送", "en" => "Danmaku sent" })]
        DanmakuSent,
        #[label(tr! { "zh-Hans" => "操作失败：{reason}", "en" => "Failed: {reason}" })]
        OperationFailed {
            #[content]
            reason: String,
        },
        #[label(tr! { "zh-Hans" => "界面预览：弹幕匹配尚未接入", "en" => "Preview: danmaku matching isn't connected yet" })]
        DanmakuMatchPending,
        #[label(tr! { "zh-Hans" => "界面预览：可使用窗口绿色按钮进入全屏", "en" => "Preview: use the window's green button for full screen" })]
        FullScreenHint,
        #[label(tr! { "zh-Hans" => "界面预览：示例剧集没有画面可截", "en" => "Preview: sample episodes have no picture to save" })]
        ScreenshotPending,
        #[label(tr! { "zh-Hans" => "已登录弹弹play：{name}", "en" => "Signed in to dandanplay as {name}" })]
        SignedIn {
            #[content]
            name: String,
        },
        #[label(tr! { "zh-Hans" => "已退出弹弹play账号", "en" => "Signed out of dandanplay" })]
        SignedOut,
        #[label(tr! { "zh-Hans" => "这一集还没有本地文件，打开它的视频后就能从这里播放", "en" => "No file of this episode yet; open its video once and it plays from here" })]
        NoEpisodeFile,
        #[label(tr! { "zh-Hans" => "弹弹play 认出了：{title}", "en" => "dandanplay recognized it: {title}" })]
        Matched {
            #[content]
            title: String,
        },
        #[label(tr! { "zh-Hans" => "已保存截图：图片 › Erika › {file}", "en" => "Screenshot saved: Pictures › Erika › {file}" })]
        ScreenshotSaved {
            #[content]
            file: String,
        },
        #[label(tr! { "zh-Hans" => "已挂载弹幕：{file}，{count} 条", "en" => "Danmaku mounted: {file}, {count}" })]
        DanmakuMounted {
            #[content]
            file: String,
            count: i64,
        },
        #[label(tr! { "zh-Hans" => "无法读取弹幕：{file}", "en" => "Can't read danmaku: {file}" })]
        DanmakuUnreadable {
            #[content]
            file: String,
        },
        #[label(tr! { "zh-Hans" => "先打开一个视频，再挂载弹幕", "en" => "Open a video before mounting danmaku" })]
        DanmakuNeedsVideo,
        #[label(tr! { "zh-Hans" => "已同时开启：{module}", "en" => "Also turned on: {module}" })]
        AlsoOn { module: FeatureModule },
        #[label(tr! { "zh-Hans" => "已同时开启：{first}、{second}", "en" => "Also turned on: {first} and {second}" })]
        AlsoOnBoth {
            first: FeatureModule,
            second: FeatureModule,
        },
        #[label(tr! { "zh-Hans" => "已同时关闭：{module}", "en" => "Also turned off: {module}" })]
        AlsoOff { module: FeatureModule },
        #[label(tr! { "zh-Hans" => "已同时关闭：{first}、{second}", "en" => "Also turned off: {first} and {second}" })]
        AlsoOffBoth {
            first: FeatureModule,
            second: FeatureModule,
        },
        #[label(tr! { "zh-Hans" => "已安装 {name}", "en" => "Installed {name}" })]
        PluginAdded {
            #[content]
            name: String,
        },
        #[label(tr! { "zh-Hans" => "无法安装插件：{reason}", "en" => "Couldn't install the plugin: {reason}" })]
        PluginFailed {
            #[content]
            reason: String,
        },
        #[label(tr! { "zh-Hans" => "已同时停用依赖它的插件：{names}", "en" => "Also disabled dependent plugins: {names}" })]
        PluginDependentsDisabled {
            #[content]
            names: String,
        },
        /// What a plugin shows with `ui.showSnackBar`.
        #[label(tr! { "zh-Hans" => "{name}：{message}", "en" => "{name}: {message}" })]
        PluginSays {
            #[content]
            name: String,
            #[content]
            message: String,
        },
        #[label(tr! { "zh-Hans" => "已添加字幕：{file}", "en" => "Subtitles added: {file}" })]
        SubtitleChosen {
            #[content]
            file: String,
        },
        #[label(tr! { "zh-Hans" => "无法保存设置：{reason}", "en" => "Couldn't save settings: {reason}" })]
        SaveFailed {
            #[content]
            reason: String,
        },
        #[label(tr! { "zh-Hans" => "已开始下载截图：{file}", "en" => "Screenshot download started: {file}" })]
        ScreenshotDownload {
            #[content]
            file: String,
        },
        #[label(tr! { "zh-Hans" => "{keys} 已用于「{action}」，没有更改", "en" => "{keys} already does “{action}”; nothing changed" })]
        ShortcutTaken {
            #[content]
            keys: String,
            action: KeyAction,
        },
        #[label(tr! { "zh-Hans" => "快捷键已全部恢复默认", "en" => "Every shortcut is back to its default" })]
        ShortcutsReset,
        #[label(tr! { "zh-Hans" => "倍速 {label}", "en" => "Speed {label}" })]
        PlaybackSpeed {
            #[content]
            label: String,
        },
        #[label(tr! { "zh-Hans" => "正在导出 GIF 动图…", "en" => "Exporting GIF…" })]
        GifExportStarted,
        #[label(tr! { "zh-Hans" => "已导出 GIF：图片 › Erika › {file}", "en" => "GIF exported: Pictures › Erika › {file}" })]
        GifExported {
            #[content]
            file: String,
        },
        #[label(tr! { "zh-Hans" => "已导出播放诊断：{file}", "en" => "Diagnostics exported: {file}" })]
        DiagnosticsExported {
            #[content]
            file: String,
        },
        #[label(tr! { "zh-Hans" => "HTTP 代理已更新，将于下次打开网络视频时生效", "en" => "HTTP proxy updated; applies to the next network video" })]
        HttpProxyUpdated,
        #[label(tr! { "zh-Hans" => "已清除 HTTP 代理，将使用系统默认设置", "en" => "HTTP proxy cleared; using system defaults" })]
        HttpProxyCleared,
        #[label(tr! { "zh-Hans" => "已移除外挂字幕轨", "en" => "External subtitle track removed" })]
        SubtitleRemoved,
        #[label(tr! { "zh-Hans" => "已加载字幕字体：{file}", "en" => "Subtitle font loaded: {file}" })]
        SubtitleFontLoaded {
            #[content]
            file: String,
        },
        #[label(tr! { "zh-Hans" => "已清除自定义字幕字体", "en" => "Custom subtitle fonts cleared" })]
        SubtitleFontsCleared,
        #[label(tr! { "zh-Hans" => "已加载弹幕字体：{file}", "en" => "Danmaku font loaded: {file}" })]
        DanmakuFontLoaded {
            #[content]
            file: String,
        },
        #[label(tr! { "zh-Hans" => "已清除自定义弹幕字体", "en" => "Custom danmaku font cleared" })]
        DanmakuFontCleared,
        #[label(tr! { "zh-Hans" => "已复制地址", "en" => "Address copied" })]
        LanPeerUrlCopied,
        #[label(tr! { "zh-Hans" => "已复制访问密钥", "en" => "Access token copied" })]
        LanPeerTokenCopied,
        #[label(tr! { "zh-Hans" => "已重新生成访问密钥", "en" => "Access token regenerated" })]
        LanPeerTokenRegenerated,
        #[label(tr! { "zh-Hans" => "已复制外部 AI 提示词", "en" => "External AI prompt copied" })]
        ExternalAiPromptCopied,
        #[label(tr! { "zh-Hans" => "当前版本暂不支持对接外部 AI", "en" => "External AI handoff is unavailable in this build" })]
        ExternalAiUnavailable,
        #[label(tr! { "zh-Hans" => "已复制运行日志", "en" => "Runtime logs copied" })]
        RuntimeLogsCopied,
        #[label(tr! { "zh-Hans" => "已复制该条日志", "en" => "Log line copied" })]
        RuntimeLogLineCopied,
        #[label(tr! { "zh-Hans" => "已导出运行日志：{file}", "en" => "Runtime logs exported: {file}" })]
        RuntimeLogsExported {
            #[content]
            file: String,
        },
        #[label(tr! { "zh-Hans" => "已清空运行日志", "en" => "Runtime logs cleared" })]
        RuntimeLogsCleared,
        #[label(tr! { "zh-Hans" => "当前没有可复制的日志", "en" => "No logs to copy" })]
        RuntimeLogsEmpty,
    }

    #[value]
    pub enum RuntimeLogLevel {
        #[label(tr! { "zh-Hans" => "Error", "en" => "Error" })]
        Error,
        #[label(tr! { "zh-Hans" => "Warn", "en" => "Warn" })]
        Warn,
        #[label(tr! { "zh-Hans" => "Info", "en" => "Info" })]
        Info,
        #[label(tr! { "zh-Hans" => "Debug", "en" => "Debug" })]
        Debug,
        #[label(tr! { "zh-Hans" => "Trace", "en" => "Trace" })]
        Trace,
    }

    #[value]
    pub struct RuntimeLogEntry {
        pub seq: i64,
        #[content]
        pub time: String,
        pub level: RuntimeLogLevel,
        #[content]
        pub level_label: String,
        #[content]
        pub source: String,
        #[content]
        pub target: String,
        #[content]
        pub message: String,
        #[content]
        pub raw_line: String,
    }

    #[value]
    pub struct RuntimeLogSnapshot {
        pub entries: Vec<RuntimeLogEntry>,
        pub latest_seq: i64,
        pub dropped: i64,
        pub total: i64,
        pub empty: bool,
    }

    /// The line under the title of what plays.
    #[value]
    pub enum PlayingNote {
        #[label(tr! { "zh-Hans" => "第 {episode} 集", "en" => "Episode {episode}" })]
        Episode { episode: i64 },
        #[label(tr! { "zh-Hans" => "第 {season} 季 · 第 {episode} 集", "en" => "Season {season} · Episode {episode}" })]
        SeasonEpisode { season: i64, episode: i64 },
        #[label(tr! { "zh-Hans" => "第 {season} 季 · 第 {episode} 集 · {title}", "en" => "Season {season} · Episode {episode} · {title}" })]
        SeasonEpisodeTitled {
            season: i64,
            episode: i64,
            #[content]
            title: String,
        },
        #[label(tr! { "zh-Hans" => "电影", "en" => "Movie" })]
        Movie,
        #[label(tr! { "zh-Hans" => "{label}", "en" => "{label}" })]
        Media {
            #[content]
            label: String,
        },
        #[label(tr! { "zh-Hans" => "本地文件", "en" => "Local file" })]
        LocalFile,
        #[label(tr! { "zh-Hans" => "已下载 · 本地文件", "en" => "Downloaded · Local file" })]
        Downloaded,
        #[label(tr! { "zh-Hans" => "下载中 · 边下边播", "en" => "Downloading · Streaming" })]
        Downloading,
        #[label(tr! { "zh-Hans" => "网络链接", "en" => "Link" })]
        Link,
    }

    /// A video played before (design 10.2, 「最近播放」): its file name,
    /// how far it got, what is left in seconds, its picture, and the media
    /// itself when it was a file or link the kernel played.
    #[value]
    pub struct RecentPlay {
        #[content]
        pub name: String,
        pub progress: f64,
        pub remaining: f64,
        pub still: MediaSource,
        pub source: Option<MediaSource>,
    }

    #[value]
    pub enum PlayerTab {
        #[label(tr! { "zh-Hans" => "弹幕", "en" => "Danmaku" })]
        Danmaku,
        #[label(tr! { "zh-Hans" => "字幕", "en" => "Subtitles" })]
        Subtitles,
        #[label(tr! { "zh-Hans" => "画面", "en" => "Picture" })]
        Picture,
        #[label(tr! { "zh-Hans" => "音频", "en" => "Audio" })]
        Audio,
        #[label(tr! { "zh-Hans" => "列表", "en" => "Queue" })]
        Playlist,
        #[label(tr! { "zh-Hans" => "播放", "en" => "Playback" })]
        Playback,
    }

    /// A subtitle or audio track of the media, as the file names it.
    #[value]
    pub struct MediaTrack {
        pub id: i64,
        #[content]
        pub name: String,
        pub external: bool,
    }

    /// One selectable upscaler or post-processing filter option discovered
    /// from liberika or provided by an enabled picture plugin.
    #[value]
    pub struct EnhancementOption {
        /// Stable identifier: `"off"`, a liberika mode label (`"artcnn_c4f16"`),
        /// or `"plugin:<plugin_id>:<entry_id>"`.
        #[content]
        pub id: String,
        /// Sub-page key matching `EnhancementGroup::page_key` (`"u:<group>"` / `"f:<group>"`).
        #[content]
        pub page_key: String,
        /// Sub-page group key (e.g. `"artcnn"`, `"anime4k"`, `"plugin:<plugin_id>"`).
        #[content]
        pub group_id: String,
        /// Short label shown inside a family sub-page.
        #[content]
        pub name: String,
        /// Qualified label shown in flat pickers (e.g. `"ArtCNN · C4F16（轻量）"`).
        #[content]
        pub picker_name: String,
        pub is_plugin: bool,
    }

    /// One top-level entry in the multi-level enhancement menu.
    ///
    /// Groups with a single mode expose `direct_id` so the user can toggle them
    /// directly without drilling down; multi-mode groups open their sub-page.
    #[value]
    pub struct EnhancementGroup {
        #[content]
        pub id: String,
        /// Unique sub-page identifier (`"u:<id>"` or `"f:<id>"`).
        #[content]
        pub page_key: String,
        #[content]
        pub name: String,
        #[content]
        pub direct_id: String,
        #[content]
        pub selected_name: String,
        pub selected: bool,
        pub is_plugin: bool,
    }

    /// Runtime execution status of the active upscaler or post-process filter.
    #[value]
    pub struct EnhancementStatus {
        pub active: bool,
        pub building: bool,
        pub inactive: bool,
        #[content]
        pub engine: String,
        #[content]
        pub reason: String,
        #[content]
        pub gpu_ms: String,
        /// Compact formatted telemetry (e.g. `"Metal Tensor Ops · 2.40 ms"`).
        #[content]
        pub telemetry: String,
    }

    /// How liberika draws danmaku: sliders from 0 to 1 (opacity, size,
    /// speed), the delay in seconds, and what it hides.
    #[value]
    pub struct DanmakuSettings {
        pub opacity: f64,
        pub opacity_percent: i64,
        pub supersampling: bool,
        pub font_size: f64,
        /// Display values in the same units as the playback kernel, rounded
        /// to one decimal place rather than exposing normalized slider values.
        #[content]
        pub font_points: String,
        pub speed: f64,
        #[content]
        pub scroll_seconds: String,
        pub delay: f64,
        /// Absolute seconds; the UI localizes the advance/delay direction.
        #[content]
        pub delay_seconds: String,
        pub merge: bool,
        pub block_top: bool,
        pub block_bottom: bool,
        pub block_scroll: bool,
        /// Ignore the comments' own colors and give each a stable one from
        /// the colorful sending palette, as NipaPlay's 随机染色 does.
        pub random_colors: bool,
        pub outline_width: f64,
        pub shadow_style: DanmakuShadowStyle,
        pub shadow_offset: f64,
        pub track_gap_ratio: f64,
        pub allow_stacking: bool,
        pub allow_scroll_overwrite: bool,
        /// `0` means unlimited.
        pub max_quantity: i64,
        /// `0` means unlimited.
        pub max_lines_per_mode: i64,
        #[content]
        pub font_family: String,
        #[content]
        pub font_file: String,
        pub block_words: Vec<DanmakuBlockWord>,
        pub has_block_words: bool,
    }

    /// One selectable danmaku engine: `""` is built-in liberika native, and
    /// `"{plugin_id}:{engine_id}"` is registered by a `danmaku.renderer` plugin.
    #[value]
    pub struct DanmakuEngineOption {
        pub id: String,
        #[content]
        pub name: String,
    }

    /// A built-in danmaku block word entry.
    #[value]
    pub struct DanmakuBlockWord {
        #[content]
        pub word: String,
    }

    /// A color the danmaku composer offers.
    #[value]
    pub struct DanmakuColorOption {
        /// `0xRRGGBB`, as dandanplay takes it.
        pub rgb: i64,
        /// What the composer's chip shows: a colored dot, or `#RRGGBB` for a
        /// color without one.
        #[content]
        pub label: String,
    }

    #[value]
    pub enum SkipKind {
        None,
        Opening,
        Ending,
    }

    #[value]
    pub struct MediaChapter {
        pub id: i64,
        #[content]
        pub title: String,
        /// Seconds on the video's timeline; zero end means not yet known.
        pub start: f64,
        pub end: f64,
        pub at: f64,
        pub end_at: f64,
        /// Space before the next chapter label on the desktop's 1074 pt rail.
        pub label_width: f64,
        pub kind: SkipKind,
    }

    #[value]
    pub enum MatchingTarget {
        #[label(tr! { "zh-Hans" => "媒体", "en" => "Media" })]
        Content,
        #[label(tr! { "zh-Hans" => "弹幕", "en" => "Danmaku" })]
        Danmaku,
    }

    #[value]
    pub struct MatchingItem {
        #[content]
        pub id: String,
        #[content]
        pub name: String,
    }

    /// IDs retain their provider and type; they are never arithmetic aliases.
    #[value]
    pub struct MatchingShow {
        #[content]
        pub id: String,
        #[content]
        pub name: String,
        pub poster: MediaSource,
        #[content]
        pub summary: String,
        #[content]
        pub kind: String,
        pub episode_count: i64,
        pub loading: bool,
    }

    #[value]
    pub struct PlayerMatching {
        pub open: bool,
        pub target: MatchingTarget,
        pub loading: bool,
        #[content]
        pub error: String,
        pub selected: Option<MatchingShow>,
        pub shows: Vec<MatchingShow>,
        pub seasons: Vec<MatchingItem>,
        #[content]
        pub season: String,
        pub episodes: Vec<MatchingItem>,
    }

    /// Current stage shown in the pre-playback danmaku loading modal.
    #[value]
    pub enum LoadingStage {
        #[label(tr! { "zh-Hans" => "正在识别视频信息…", "en" => "Recognizing video…" })]
        Recognizing,
        #[label(tr! { "zh-Hans" => "正在加载弹弹play 弹幕…", "en" => "Loading Dandanplay danmaku…" })]
        LoadingDanmaku,
    }

    #[value]
    pub struct PlayerLoading {
        pub active: bool,
        #[content]
        pub title: String,
        pub stage: LoadingStage,
    }

    /// Layout style of the player's on-screen controls (`extend.playerLayout`).
    #[value]
    pub enum PlayerHudLayout {
        #[label(tr! { "zh-Hans" => "默认", "en" => "Default" })]
        Default,
        #[label(tr! { "zh-Hans" => "MPV 风格", "en" => "MPV Style" })]
        Mpv,
    }

    #[value]
    pub struct PlayerState {
        #[content]
        pub danmaku_text: String,
        pub sending_danmaku: bool,
        pub danmaku_sent_revision: i64,
        pub queue_index: i64,
        pub episode_list: Vec<MediaTrack>,
        pub has_previous: bool,
        pub has_next: bool,
        pub panel: bool,
        /// The frame flew in from the mini player or the home page's
        /// stage: the player comes in once the picture has landed. Kept
        /// while the player stays open.
        pub flies_in: bool,
        /// While the frame flies in, the page under it keeps the window's
        /// bars and the mini player's place, so it does not move.
        pub arriving: bool,
        pub tab: PlayerTab,
        pub episode: i64,
        pub episodes: bool,
        /// The media's tracks and the selected one's id; no subtitle track
        /// is selected when subtitles are off (`subtitle_track` < 0).
        pub subtitle_tracks: Vec<MediaTrack>,
        pub subtitle_track: i64,
        pub audio_tracks: Vec<MediaTrack>,
        pub audio_track: i64,
        /// The selected tracks' names, and the video's codec and height.
        #[content]
        pub subtitle_name: String,
        #[content]
        pub audio_name: String,
        #[content]
        pub video_info: String,
        /// Active upscaler id (`"off"`, liberika label, or `"plugin:<plugin>:<entry>"`).
        #[content]
        pub enhancement: String,
        #[content]
        pub enhancement_name: String,
        /// All selectable upscalers (`"off"`, built-in detected modes, and plugin models).
        pub enhancements: Vec<EnhancementOption>,
        /// Top-level rows for the multi-level upscaler menu.
        pub enhancement_groups: Vec<EnhancementGroup>,
        pub has_enhancements: bool,
        pub enhancement_status: EnhancementStatus,
        pub enhancement_supports_custom: bool,
        /// Concise summary of hardware-detected built-in upscaler families.
        #[content]
        pub enhancement_capabilities: String,
        /// Active RGB post-process filter id (`"off"` or `"plugin:<plugin>:<entry>"`).
        #[content]
        pub filter: String,
        #[content]
        pub filter_name: String,
        /// All selectable post-process filters (`"off"` and enabled plugin shaders).
        pub filters: Vec<EnhancementOption>,
        /// Top-level rows for the multi-level filter menu.
        pub filter_groups: Vec<EnhancementGroup>,
        pub has_filters: bool,
        pub filter_status: EnhancementStatus,
        pub filter_supports_custom: bool,
        /// Current drill-down page key (`""` = root, `"u:<group>"`, or `"f:<group>"`).
        pub enhancement_page: String,
        /// Display title for the currently open enhancement or filter sub-page.
        #[content]
        pub enhancement_page_title: String,
        /// Pre-filtered options for the currently open enhancement or filter sub-page.
        pub active_enhancements: Vec<EnhancementOption>,
        /// Whether `active_enhancements` represents post-process filters instead of upscalers.
        pub active_enhancement_is_filter: bool,
        /// Number of enabled plugins supplying upscaler models or filters.
        pub picture_plugin_count: i64,
        pub volume: f64,
        pub volume_percent: i64,
        pub subtitle_size: f64,
        pub subtitle_scale_percent: i64,
        /// Render text subtitles at twice the resolution when the budget allows.
        pub subtitle_supersampling: bool,
        pub skip_intro: bool,
        pub chapters: Vec<MediaChapter>,
        pub has_chapters: bool,
        pub current_chapter: i64,
        pub skip_kind: SkipKind,
        pub feedback: bool,
        /// The subtitle file the user attached last.
        #[content]
        pub subtitle_file: String,
        /// The danmaku files liberika shows, and how many comments they hold.
        #[content]
        pub danmaku_source: String,
        pub danmaku_count: i64,
        /// The colors the composer offers: white, black, yellow, green, red
        /// and blue, then any that plugins add.
        pub danmaku_colors: Vec<DanmakuColorOption>,
        /// The color the next comment is sent in, `0xRRGGBB`.
        pub danmaku_color: i64,
        /// A plugin turned on the composer's hexadecimal color field.
        pub danmaku_hex_input: bool,
        /// The settings plugins put in the playback settings panel.
        pub plugin_menu: Vec<PluginMenuRow>,
        pub plugin_menu_shown: bool,
        /// A line along the bottom of the picture as long as the part
        /// played, while a plugin shows it: steps of 1 up to the
        /// position and 0 after it, drawn as an area. Empty when none does.
        pub progress_strip: Vec<f64>,
        pub progress_strip_shown: bool,
        pub progress_strip_color: PluginColor,
        /// How many comments each stretch of the video holds, smoothed, while
        /// a plugin shows it along the bottom. Empty when none does, or the
        /// video has no comments.
        pub danmaku_density: Vec<f64>,
        pub danmaku_density_shown: bool,
        pub danmaku_density_color: PluginColor,
        /// Player HUD layout style contributed by a `player.layout` plugin.
        pub hud_layout: PlayerHudLayout,
        /// Whether a `player.window_drag` plugin enables dragging the window from anywhere on the picture.
        pub window_drag_anywhere: bool,
        /// Effective playback speed multiplier (e.g. `1.0`, `2.5`).
        pub rate: f64,
        /// Normalized position (`0.0..=1.0`) of `rate` along the `0.25×`–`4.0×` speed dial.
        pub rate_dial_position: f64,
        /// Formatted playback speed label for HUD dials (e.g. `1.0×`, `2.5×`).
        #[content]
        pub rate_label: String,
        /// Pre-playback loading overlay while recognition and danmaku load before play.
        pub loading: PlayerLoading,
        pub muted: bool,
        pub debug_hud: bool,
        pub subtitle_delay: f64,
        #[content]
        pub subtitle_delay_text: String,
        pub subtitle_style: SubtitleStyleSettings,
        #[content]
        pub subtitle_now: String,
        #[content]
        pub container_info: String,
        #[content]
        pub diagnostics_summary: String,
        pub danmaku_tracks: Vec<DanmakuTrackItem>,
        pub has_danmaku_tracks: bool,
        pub exporting_gif: bool,
        pub gif_duration_seconds: i64,
        pub gif_quality: GifQuality,
        /// True when playback runs inside a browser (WebApp or remote WebUI).
        pub browser: bool,
    }

    /// An action with a keyboard shortcut, as 「设置 › 快捷键」 lists it.
    /// The last four are the menu bar's own, which only the Mac shows.
    #[value]
    pub enum KeyAction {
        #[label(tr! { "zh-Hans" => "播放 / 暂停", "en" => "Play / Pause" })]
        PlayPause,
        #[label(tr! { "zh-Hans" => "快退 10 秒", "en" => "Back 10 Seconds" })]
        SeekBack,
        #[label(tr! { "zh-Hans" => "快进 10 秒", "en" => "Forward 10 Seconds" })]
        SeekForward,
        #[label(tr! { "zh-Hans" => "全屏", "en" => "Full Screen" })]
        Fullscreen,
        #[label(tr! { "zh-Hans" => "开关弹幕", "en" => "Show or Hide Danmaku" })]
        ToggleDanmaku,
        #[label(tr! { "zh-Hans" => "截图", "en" => "Screenshot" })]
        Screenshot,
        #[label(tr! { "zh-Hans" => "静音", "en" => "Mute" })]
        Mute,
        #[label(tr! { "zh-Hans" => "调试信息", "en" => "Debug HUD" })]
        ToggleDebugHud,
        #[label(tr! { "zh-Hans" => "减速", "en" => "Slower" })]
        SpeedDown,
        #[label(tr! { "zh-Hans" => "加速", "en" => "Faster" })]
        SpeedUp,
        #[label(tr! { "zh-Hans" => "恢复原速", "en" => "Reset Speed" })]
        SpeedReset,
        #[label(tr! { "zh-Hans" => "返回 / 关闭", "en" => "Back / Close" })]
        Back,
        #[label(tr! { "zh-Hans" => "确认", "en" => "Confirm" })]
        Confirm,
        #[label(tr! { "zh-Hans" => "打开文件", "en" => "Open File" })]
        OpenFile,
        #[label(tr! { "zh-Hans" => "搜索", "en" => "Search" })]
        Search,
        #[label(tr! { "zh-Hans" => "设置", "en" => "Settings" })]
        Settings,
        #[label(tr! { "zh-Hans" => "缩小海报", "en" => "Smaller Posters" })]
        SmallerPosters,
        #[label(tr! { "zh-Hans" => "放大海报", "en" => "Larger Posters" })]
        LargerPosters,
        #[label(tr! { "zh-Hans" => "打开文件夹", "en" => "Open Folder" })]
        OpenFolder,
        #[label(tr! { "zh-Hans" => "打开链接", "en" => "Open Link" })]
        OpenLink,
        #[label(tr! { "zh-Hans" => "上一集", "en" => "Previous Episode" })]
        PreviousEpisode,
        #[label(tr! { "zh-Hans" => "下一集", "en" => "Next Episode" })]
        NextEpisode,
    }

    /// Every action's keyboard shortcut, as Bern writes shortcuts
    /// (`cmd+o`, `space`); empty for none.
    #[value]
    pub struct KeyBindings {
        pub play_pause: String,
        pub seek_back: String,
        pub seek_forward: String,
        pub fullscreen: String,
        pub toggle_danmaku: String,
        pub screenshot: String,
        pub mute: String,
        pub toggle_debug_hud: String,
        pub speed_down: String,
        pub speed_up: String,
        pub speed_reset: String,
        pub back: String,
        pub confirm: String,
        pub open_file: String,
        pub search: String,
        pub settings: String,
        pub smaller_posters: String,
        pub larger_posters: String,
        pub open_folder: String,
        pub open_link: String,
        pub previous_episode: String,
        pub next_episode: String,
    }

    #[value]
    pub enum ChatRole {
        User,
        Assistant,
        Tool,
        Status,
        Error,
        Reasoning,
        Source,
    }
    #[value]
    pub struct ChatLine {
        pub id: i64,
        pub kind: ChatRole,
        pub blocks: Vec<DocBlock>,
        #[content]
        pub title: String,
        #[content]
        pub text: String,
    }
    #[value]
    pub enum ChatActivity {
        #[label(tr! { "zh-Hans" => "思考过程", "en" => "Thinking" })]
        Idle,
        #[label(tr! { "zh-Hans" => "思考中", "en" => "Thinking" })]
        Thinking,
        #[label(tr! { "zh-Hans" => "联网搜索中", "en" => "Searching the web" })]
        Searching,
        #[label(tr! { "zh-Hans" => "阅读网页中", "en" => "Reading a web page" })]
        Reading,
        #[label(tr! { "zh-Hans" => "页内查找中", "en" => "Searching the page" })]
        Finding,
        #[label(tr! { "zh-Hans" => "执行工具中", "en" => "Running a tool" })]
        Running,
    }
    /// One visible chat row. Consecutive reasoning and tool events share a disclosure.
    #[value]
    pub struct ChatGroup {
        pub id: i64,
        pub thinking: bool,
        pub expanded: bool,
        pub activity: ChatActivity,
        pub lines: Vec<ChatLine>,
    }
    #[value]
    pub struct ChatThread {
        pub id: String,
        #[content]
        pub title: String,
        pub updated: i64,
    }
    #[value]
    pub enum ChatDay {
        #[label(tr! { "zh-Hans" => "今天", "en" => "Today" })]
        Today,
        #[label(tr! { "zh-Hans" => "昨天", "en" => "Yesterday" })]
        Yesterday,
        #[label(tr! { "zh-Hans" => "{day, date, y年M月d日}", "en" => "{day, date, MMM d, y}" })]
        Date { day: CalendarDate },
    }
    #[value]
    pub struct ChatHistoryRow {
        pub id: String,
        #[content]
        pub title: String,
        pub day: ChatDay,
        pub starts_day: bool,
    }
    #[value]
    pub struct ChatHistory {
        pub rows: Vec<ChatHistoryRow>,
        pub empty: bool,
    }
    #[value]
    pub enum ChatProvider {
        #[label(tr! { "zh-Hans" => "API 接口", "en" => "API" })]
        Api,
        #[label(tr! { "zh-Hans" => "Antigravity (agy)", "en" => "Antigravity (agy)" })]
        Agy,
        #[label(tr! { "zh-Hans" => "Claude Code", "en" => "Claude Code" })]
        Claude,
        #[label(tr! { "zh-Hans" => "Codex CLI", "en" => "Codex CLI" })]
        Codex,
        #[label(tr! { "zh-Hans" => "自定义 CLI", "en" => "Custom CLI" })]
        CustomCli,
    }
    #[value]
    pub struct ChatState {
        pub threads: Vec<ChatThread>,
        pub thread_id: String,
        pub history_revision: i64,
        pub opened: i64,
        /// Whether this build includes the built-in assistant.
        pub available: bool,
        pub enabled: bool,
        pub provider: ChatProvider,
        pub cli_supported: bool,
        #[content]
        pub endpoint: String,
        #[content]
        pub model: String,
        #[content]
        pub cli_command: String,
        #[content]
        pub detected_agy: String,
        #[content]
        pub detected_claude: String,
        #[content]
        pub detected_codex: String,
        pub profile_rev: i64,
        pub has_key: bool,
        #[content]
        pub notice: String,
        pub busy: bool,
        pub chatting: bool,
        pub empty: bool,
        pub groups: Vec<ChatGroup>,
        pub last_id: i64,
        pub scroll_tick: i64,
        pub sent: i64,
        pub saved: i64,
        pub approval: bool,
        #[content]
        pub approval_text: String,
    }
    #[state]
    pub struct State {
        pub chat: ChatState,
        pub onboarding: Onboarding,
        pub preferences: Preferences,
        pub features: FeatureSelection,
        pub module_count: i64,
        pub feature_preview_revision: i64,
        /// The preset the enabled modules are exactly, or `Custom`.
        pub preset: OnboardingPreset,
        #[per_session]
        pub notice: Option<Notice>,
        #[per_session]
        pub has_notice: bool,
        #[per_session]
        pub notice_revision: i64,
        /// Target page requested when jumping into Settings from global search.
        #[per_session]
        pub settings_page: SettingsPage,
        #[per_session]
        pub settings_open_revision: i64,
        pub plugins: Vec<Plugin>,
        #[per_session]
        pub plugin_category: PluginCategory,
        #[per_session]
        pub plugin_tab: PluginTab,
        pub installed_count: i64,
        /// The market is being read, and why reading it failed.
        pub plugins_loading: bool,
        #[content]
        pub plugins_error: String,
        #[per_session]
        pub plugin_panel: PluginPanel,
        pub plugin_settings: Vec<PluginSettingSection>,
        pub plugin_settings_saved: i64,
        #[per_session]
        pub plugin_info: PluginInfo,
        /// A plugin turned the downloader on where Erika hides it.
        pub downloader_unlocked: bool,
        /// The downloader is hidden here (iOS) and no plugin turned it on.
        pub downloads_hidden: bool,
        /// Enabled plugins wait for the system's JavaScript host to start.
        pub plugins_starting: bool,
        /// A plugin resolving a link asks which of its items to play.
        #[per_session]
        pub link_choosing: bool,
        #[per_session]
        #[content]
        pub link_choice_title: String,
        #[per_session]
        pub link_choices: Vec<LinkChoice>,
        /// A plugin is resolving the link given.
        #[per_session]
        pub link_resolving: bool,
        /// The rates the speed menu offers.
        pub speeds: Vec<SpeedOption>,
        /// A plugin shows quick select where downloads are added, with the
        /// folders it suggests for the torrent read last.
        pub download_quick_select: bool,
        pub download_suggestions: Vec<FolderSuggestion>,
        pub has_download_suggestions: bool,
        /// A plugin registered resource search for the downloader's add-task modal.
        pub has_resource_search: bool,
        pub resource_search_sources: Vec<ResourceSearchSource>,
        #[per_session]
        pub resource_search: ResourceSearchState,
        /// An inbound LAN peer assistant request waiting for user approval.
        pub peer_asking: Option<PeerAsking>,
        /// Native settings projection for LAN cross-device assistant interop.
        pub lan_peers: LanPeersState,
        pub accent: Accent,
        pub appearance: Appearance,
        pub app_icon: AppIcon,
        /// The version the app is, as Bern.toml names it.
        #[content]
        pub version: String,
        /// Whether this build ships a local `SKILL.md` for external AI handoff.
        pub external_ai_available: bool,
        /// Whether something is playing. The player layer or the mini
        /// player shows it.
        #[per_session]
        pub player: PlayerState,
        #[per_session]
        pub matching: PlayerMatching,
        pub danmaku_settings: DanmakuSettings,
        pub danmaku_engines: Vec<DanmakuEngineOption>,
        pub has_danmaku_engines: bool,
        pub danmaku_engine: String,
        #[per_session]
        pub playing: bool,
        /// Whether the player fills the window; otherwise it has shrunk into
        /// the mini player at the foot of the sidebar.
        #[per_session]
        pub expanded: bool,
        #[per_session]
        pub paused: bool,
        /// What plays: its title, the episode or "local file", and the
        /// picture the frame shows until the kernel draws the video.
        #[per_session]
        #[content]
        pub title: String,
        #[per_session]
        pub subtitle: PlayingNote,
        #[per_session]
        pub still: MediaSource,
        /// liberika plays the media: the frame shows its video (the
        /// `video` player) over the still. Otherwise the player simulates
        /// time over the still, as for the library's sample episodes.
        #[per_session]
        pub video: bool,
        /// How far it has played, from 0 to 1, and as seconds.
        #[per_session]
        pub progress: f64,
        #[per_session]
        pub elapsed: f64,
        #[per_session]
        pub duration: f64,
        /// Remaining playback time in seconds (`(duration - elapsed).max(0.0)`),
        /// kept at top level alongside `elapsed` so 250 ms ticks do not dirty `player`.
        #[per_session]
        pub remaining: f64,
        /// What played before, the latest first, at most three: the empty
        /// frame lists them under it (design 10.2).
        pub recents: Vec<RecentPlay>,
        /// Whether anything played before, which 「继续上次」 needs.
        pub has_recents: bool,
        /// Whether 「打开链接…」 asks for a link, and whether the link given
        /// last was not one it can play.
        #[per_session]
        pub link_prompt: bool,
        #[per_session]
        pub link_invalid: bool,
        /// The keys that open a file, as this computer writes them: ⌘O on
        /// a Mac and Ctrl+O elsewhere by default, or those the user chose
        /// in 「设置 › 快捷键」.
        #[content]
        pub open_key: String,
        /// The account at the foot of the sidebar: its name, or 「本地用户」
        /// until one is signed in.
        #[content]
        pub user_name: String,
        /// The signed-in provider selected for the outer account identity.
        pub user_account: ProfileAccount,
        pub user_avatar: Option<MediaSource>,
        pub account_status: Account,
        pub bangumi: BangumiAccount,
        /// Whether the accounts open from the foot of the sidebar, to
        /// choose which one to sign in to.
        #[per_session]
        pub account_picker: bool,
        /// Whether 「关于 Erika」 and 「Erika 帮助」 are open over the main
        /// window, as the Mac's menu bar opens them.
        #[per_session]
        pub about_dialog: bool,
        #[per_session]
        pub help_dialog: bool,
        /// Every action's keyboard shortcut, and the one it has by
        /// default; whether any is not its default.
        pub keys: KeyBindings,
        pub default_keys: KeyBindings,
        pub keys_changed: bool,
        pub runtime_log_revision: i64,
        pub runtime_log_level: RuntimeLogLevel,
    }

    #[value]
    pub enum ProfileAccount {
        #[label(tr! { "zh-Hans" => "未登录", "en" => "Not signed in" })]
        Local,
        #[label(tr! { "zh-Hans" => "弹弹play 已登录", "en" => "Signed in to dandanplay" })]
        Dandanplay,
        #[label(tr! { "zh-Hans" => "Bangumi 已登录", "en" => "Signed in to Bangumi" })]
        Bangumi,
    }

    /// The dandanplay account, which the season's anime, the details of a
    /// show and matching danmaku need.
    #[value]
    pub struct Account {
        pub signed_in: bool,
        pub prompt: bool,
        pub settings_window: bool,
        /// The name others see, and the one signed in with.
        #[content]
        pub name: String,
        #[content]
        pub user: String,
        /// The QQ avatar when signed in with a numeric QQ email address.
        pub avatar: Option<MediaSource>,
        /// Signing in is under way.
        pub busy: bool,
        /// Why signing in failed last; empty when it did not.
        #[content]
        pub error: String,
    }

    /// Website session. Passwords and cookies never enter observable state.
    #[value]
    pub struct BangumiAccount {
        pub signed_in: bool,
        #[content]
        pub name: String,
        /// Stable website ID, used internally to associate the session.
        #[content]
        pub user: String,
        /// The email used to sign in, shown in the shared account profile.
        #[content]
        pub email: String,
        pub avatar: Option<MediaSource>,
        pub busy: bool,
        #[content]
        pub error: String,
        pub prompt: bool,
        pub settings_window: bool,
        pub expired: bool,
        pub captcha: Option<MediaSource>,
    }

    #[commands]
    pub trait Commands {
        fn chat_save(
            &mut self,
            provider: ChatProvider,
            endpoint: String,
            model: String,
            cli_command: String,
            key: String,
        ) -> Result<(), CommandError>;
        fn chat_test(
            &mut self,
            provider: ChatProvider,
            endpoint: String,
            model: String,
            cli_command: String,
            key: String,
        ) -> Result<(), CommandError>;
        fn chat_clear_key(&mut self) -> Result<(), CommandError>;
        fn chat_ask(&mut self, prompt: String, context: String) -> Result<(), CommandError>;
        fn chat_cancel(&mut self) -> Result<(), CommandError>;
        fn chat_approve(&mut self, allow: bool) -> Result<(), CommandError>;
        fn chat_new_chat(&mut self) -> Result<(), CommandError>;
        fn chat_open_thread(&mut self, id: String) -> Result<(), CommandError>;
        fn chat_rename_thread(&mut self, id: String, title: String) -> Result<(), CommandError>;
        fn chat_delete_thread(&mut self, id: String) -> Result<(), CommandError>;
        fn chat_set_reasoning_open(&mut self, id: i64, expanded: bool) -> Result<(), CommandError>;

        /// Browser executor metadata and observations; business state stays in the host.
        fn browser_file(
            &mut self,
            client: String,
            url: String,
            name: String,
        ) -> Result<(), CommandError>;
        fn browser_exchange(
            &mut self,
            client: String,
            packet: String,
        ) -> Result<String, CommandError>;
        fn open_onboarding(&mut self) -> Result<(), CommandError>;
        fn onboarding_next(&mut self) -> Result<(), CommandError>;
        fn onboarding_back(&mut self) -> Result<(), CommandError>;
        fn onboarding_skip(&mut self) -> Result<(), CommandError>;
        fn onboarding_preset(&mut self, preset: OnboardingPreset) -> Result<(), CommandError>;
        fn onboarding_toggle(&mut self, id: String) -> Result<(), CommandError>;

        fn set_startup(&mut self, value: StartupPage) -> Result<(), CommandError>;
        fn set_playback_end(&mut self, value: PlaybackEnd) -> Result<(), CommandError>;
        fn set_player_back(&mut self, value: PlayerBackAction) -> Result<(), CommandError>;
        fn set_language(&mut self, value: InterfaceLanguage) -> Result<(), CommandError>;
        fn set_update_channel(&mut self, value: UpdateChannel) -> Result<(), CommandError>;
        fn set_speed(&mut self, value: PlaybackSpeed) -> Result<(), CommandError>;
        /// Play at `rate`, one of `speeds`.
        #[errors("invalid_rate")]
        fn set_rate(&mut self, rate: f64) -> Result<(), CommandError>;
        /// Continuously adjust the playback rate from an inline speed dial (`0.25`–`4.0`).
        fn set_dial_rate(&mut self, rate: f64) -> Result<(), CommandError>;
        /// Nudge the inline speed dial by `delta` (e.g. `0.1` / `-0.1`).
        fn step_dial_rate(&mut self, delta: f64) -> Result<(), CommandError>;
        /// Step the playback rate up (`delta > 0`) or down (`delta < 0`) in `speeds`.
        fn step_speed(&mut self, delta: i64) -> Result<(), CommandError>;
        /// Reset the playback rate back to `1.0×`.
        fn reset_speed(&mut self) -> Result<(), CommandError>;
        fn set_danmaku_area(&mut self, value: DanmakuArea) -> Result<(), CommandError>;
        /// Select the active danmaku layout engine (`""` for built-in liberika native).
        #[errors("unknown_danmaku_engine")]
        fn set_danmaku_engine(&mut self, id: String) -> Result<(), CommandError>;
        fn set_hdr_output(&mut self, mode: HdrOutputMode) -> Result<(), CommandError>;
        fn set_decode_backend(&mut self, backend: DecodeBackend) -> Result<(), CommandError>;
        fn set_renderer_backend(&mut self, backend: RendererBackend) -> Result<(), CommandError>;
        fn set_gpu_adapter(&mut self, adapter_id: String) -> Result<(), CommandError>;
        #[errors("invalid_proxy")]
        fn set_http_proxy(&mut self, proxy: String) -> Result<(), CommandError>;
        fn set_http_buffers(
            &mut self,
            read_ahead_mb: i64,
            back_buffer_mb: i64,
        ) -> Result<(), CommandError>;
        fn set_preference(&mut self, key: String, value: bool) -> Result<(), CommandError>;
        fn set_module(&mut self, id: String, enabled: bool) -> Result<(), CommandError>;
        fn apply_preset(&mut self, preset: FeaturePreset) -> Result<(), CommandError>;
        fn set_plugin_category(&mut self, category: PluginCategory) -> Result<(), CommandError>;
        fn set_plugin_tab(&mut self, tab: PluginTab) -> Result<(), CommandError>;
        /// Download and install a plugin of the market, or its update.
        #[errors("unknown_plugin")]
        fn install_plugin(&mut self, id: String) -> Result<(), CommandError>;
        /// Install the plugin package (`.epk`) or plugin folder the user picked.
        fn import_plugin(&mut self, source: MediaSource) -> Result<(), CommandError>;
        #[errors("unknown_plugin")]
        fn uninstall_plugin(&mut self, id: String) -> Result<(), CommandError>;
        #[errors("unknown_plugin")]
        fn set_plugin_enabled(&mut self, id: String, enabled: bool) -> Result<(), CommandError>;
        /// Read the market again.
        fn refresh_plugins(&mut self) -> Result<(), CommandError>;
        /// Open a plugin's page, with its `README.md`.
        #[errors("unknown_plugin")]
        fn open_plugin_info(&mut self, id: String) -> Result<(), CommandError>;
        fn close_plugin_info(&mut self) -> Result<(), CommandError>;
        /// Toggle a plugin switch injected into native Settings.
        #[errors("unknown_plugin")]
        fn plugin_setting_toggle(
            &mut self,
            plugin_id: String,
            entry: String,
            checked: bool,
        ) -> Result<(), CommandError>;
        /// Select an option of a plugin picker injected into native Settings.
        #[errors("unknown_plugin")]
        fn plugin_setting_select(
            &mut self,
            plugin_id: String,
            entry: String,
            value: String,
        ) -> Result<(), CommandError>;
        /// Save text or secret value of a plugin entry injected into native Settings.
        #[errors("unknown_plugin")]
        fn plugin_setting_text(
            &mut self,
            plugin_id: String,
            entry: String,
            value: String,
        ) -> Result<(), CommandError>;
        /// Run a plugin action button injected into native Settings.
        #[errors("unknown_plugin")]
        fn plugin_setting_action(
            &mut self,
            plugin_id: String,
            entry: String,
        ) -> Result<(), CommandError>;
        /// Turn a plugin's switch in the danmaku menu on or off.
        fn set_plugin_menu_switch(
            &mut self,
            plugin: String,
            entry: String,
            value: bool,
        ) -> Result<(), CommandError>;
        /// Choose the color of a plugin's color setting in the danmaku menu.
        fn set_plugin_menu_color(
            &mut self,
            plugin: String,
            entry: String,
            color: PluginColor,
        ) -> Result<(), CommandError>;
        fn dismiss_plugin_message(&mut self) -> Result<(), CommandError>;
        /// Open the downloader's plugin resource search modal.
        fn open_resource_search(&mut self) -> Result<(), CommandError>;
        /// Close the downloader's plugin resource search modal.
        fn close_resource_search(&mut self) -> Result<(), CommandError>;
        /// Select the active resource search source (`""` for all sources).
        fn set_resource_search_source(&mut self, source: String) -> Result<(), CommandError>;
        /// Query enabled resource-search plugins asynchronously.
        fn search_resources(&mut self, query: String, source: String) -> Result<(), CommandError>;
        /// Close resource search and preview the chosen magnet link in the downloader.
        fn preview_searched_resource(&mut self, magnet: String) -> Result<(), CommandError>;
        /// Close resource search and start downloading the chosen magnet link immediately.
        fn add_searched_resource(&mut self, magnet: String) -> Result<(), CommandError>;
        /// Invoke a tool declared by an enabled plugin via `extend.agentTools`.
        #[errors(
            "unknown_plugin",
            "unknown_tool",
            "invalid_arguments",
            "plugin_tool_failed",
            "plugin_tool_timeout"
        )]
        fn call_plugin_tool(
            &mut self,
            plugin_id: String,
            tool: String,
            args_json: String,
        ) -> Result<String, CommandError>;
        /// Enable or disable mounting the LAN peer registry on the assistant;
        /// disabling also stops any running LAN peer server.
        fn peer_set_enabled(&mut self, enabled: bool) -> Result<String, CommandError>;
        /// Return current LAN peer server status, local LAN URLs, and redacted peers as JSON.
        fn peer_status(&mut self) -> Result<String, CommandError>;
        /// Configure and start/update/stop the local LAN peer HTTP server and UDP beacon.
        fn peer_configure_server(
            &mut self,
            enabled: bool,
            port: i64,
            device_name: String,
            auth_token: String,
            auth_mode: String,
            discoverable: bool,
        ) -> Result<String, CommandError>;
        /// Reveal the current local LAN peer Bearer token for pairing another device.
        fn peer_reveal_token(&mut self) -> Result<String, CommandError>;
        /// Regenerate and persist a fresh local LAN peer Bearer token.
        fn peer_regenerate_token(&mut self) -> Result<String, CommandError>;
        /// Add or update a remote LAN peer device entry.
        fn peer_upsert(
            &mut self,
            id: String,
            name: String,
            base_url: String,
            token: String,
            enabled: bool,
            allow_delegate: bool,
            allow_cli: bool,
        ) -> Result<String, CommandError>;
        /// Remove a configured remote LAN peer device entry.
        fn peer_remove(&mut self, id: String) -> Result<String, CommandError>;
        /// Broadcast a UDP LAN discovery probe for nearby Erika peer devices.
        fn peer_discover(&mut self, timeout_ms: i64) -> Result<String, CommandError>;
        /// Probe a configured remote LAN peer to verify connectivity and authentication.
        fn peer_probe(&mut self, id: String) -> Result<String, CommandError>;
        /// Allow or deny the currently displayed inbound LAN peer request.
        fn peer_decide_inbound(&mut self, allow: bool) -> Result<(), CommandError>;
        /// Native UI controls for LAN cross-device assistant interop.
        fn lan_peer_set_enabled(&mut self, enabled: bool) -> Result<(), CommandError>;
        fn lan_peer_set_discoverable(&mut self, discoverable: bool) -> Result<(), CommandError>;
        fn lan_peer_set_auth_mode(&mut self, mode: LanPeerAuthMode) -> Result<(), CommandError>;
        fn lan_peer_set_device_name(&mut self, name: String) -> Result<(), CommandError>;
        fn lan_peer_set_port(&mut self, port: String) -> Result<(), CommandError>;
        fn lan_peer_set_custom_token(&mut self, token: String) -> Result<(), CommandError>;
        fn lan_peer_copy_url(&mut self, url: String) -> Result<(), CommandError>;
        fn lan_peer_copy_token(&mut self) -> Result<(), CommandError>;
        fn lan_peer_regenerate_token(&mut self) -> Result<(), CommandError>;
        fn lan_peer_scan(&mut self) -> Result<(), CommandError>;
        fn lan_peer_upsert(
            &mut self,
            name: String,
            base_url: String,
            token: String,
            permissions: LanPeerPermissions,
        ) -> Result<(), CommandError>;
        fn lan_peer_probe(&mut self, id: String) -> Result<(), CommandError>;
        fn lan_peer_remove(&mut self, id: String) -> Result<(), CommandError>;
        /// Start the plugins that wait; the interface's clock calls it.
        fn plugins_tick(&mut self) -> Result<(), CommandError>;
        fn show_notice(&mut self, notice: Notice) -> Result<(), CommandError>;
        /// Play a file the user opened, picked or dropped.
        fn open_file(&mut self, source: MediaSource) -> Result<(), CommandError>;

        /// Play the videos of a folder the user picked, the first first.
        fn open_folder(&mut self, source: MediaSource) -> Result<(), CommandError>;

        /// Ask for a link to play, or stop asking.
        fn show_link_prompt(&mut self, visible: bool) -> Result<(), CommandError>;

        /// Open or close 「关于 Erika」, the page 「设置 › 关于」 shows, and
        /// 「Erika 帮助」, what the features switched on do; either closes
        /// the other and the accounts.
        fn show_about(&mut self, open: bool) -> Result<(), CommandError>;
        fn show_help(&mut self, open: bool) -> Result<(), CommandError>;

        /// Play an http(s) or magnet link; any other keeps asking.
        fn open_link(&mut self, link: String) -> Result<(), CommandError>;

        /// Play the item of a resolved link the user picked.
        fn choose_link(&mut self, id: String) -> Result<(), CommandError>;
        /// Stop resolving a link.
        fn cancel_link(&mut self) -> Result<(), CommandError>;

        /// Play one of the recent videos again, from where it stopped.
        #[errors("no_such_recent")]
        fn play_recent(&mut self, name: String) -> Result<(), CommandError>;

        /// Play the latest recent video on (「继续上次」).
        #[errors("no_such_recent")]
        fn continue_last(&mut self) -> Result<(), CommandError>;

        /// The way back with no sidebar to shrink into (design 10.2): the
        /// picture goes back into the empty frame and the video heads the
        /// recent ones.
        fn return_to_frame(&mut self) -> Result<(), CommandError>;

        /// Canonical media or file-only resume at an absolute file timestamp.
        #[cfg_attr(feature = "bern-module-anime", on(anime::play_media))]
        fn play_media(
            &mut self,
            media: String,
            source: MediaSource,
            position: f64,
            from_stage: bool,
        ) -> Result<(), CommandError>;

        /// Play a watch-history entry (unbound local file, network link, or
        /// untimed collection) from its saved position.
        #[cfg_attr(feature = "bern-module-anime", on(anime::play_history))]
        fn play_history(
            &mut self,
            source: MediaSource,
            title: String,
            position: f64,
        ) -> Result<(), CommandError>;

        /// Sync the shell's recent-play list after watch-history entries were removed.
        #[cfg_attr(feature = "bern-module-anime", on(anime::history_removed))]
        fn history_removed(&mut self) -> Result<(), CommandError>;

        /// Play what a module asks for, such as the next episode;
        /// `from_stage` when the home page's stage asked, whose picture
        /// flies into the frame.
        #[cfg_attr(feature = "bern-module-anime", on(anime::play))]
        fn play(
            &mut self,
            title: String,
            episode: i64,
            still: MediaSource,
            progress: f64,
            source: MediaSource,
            from_stage: bool,
        ) -> Result<(), CommandError>;

        /// Play a download: its file once done, a stream of it while it
        /// downloads.
        #[cfg(feature = "bern-module-downloads")]
        #[on(downloads::play)]
        fn play_download(
            &mut self,
            title: String,
            source: MediaSource,
            downloading: bool,
        ) -> Result<(), CommandError>;

        /// A torrent was read: plugins suggest folders for it.
        #[cfg(feature = "bern-module-downloads")]
        #[on(downloads::read)]
        fn download_read(&mut self, name: String) -> Result<(), CommandError>;

        /// A download finished: its folder joins the library and is
        /// scanned.
        #[cfg(feature = "bern-module-downloads")]
        #[on(downloads::finished)]
        fn download_finished(&mut self, folder: MediaSource) -> Result<(), CommandError>;

        /// Play the current address selected in a library source, matched or not.
        #[cfg(feature = "bern-module-library")]
        #[on(library::play_source)]
        fn open_library_file(
            &mut self,
            source: MediaSource,
            title: String,
        ) -> Result<(), CommandError>;

        /// Open a library poster using the optional anime details page,
        /// over the home page when it was opened there.
        #[cfg(feature = "bern-module-library")]
        #[on(library::open_show)]
        fn open_library_show(&mut self, id: String, home: bool) -> Result<(), CommandError>;

        /// Prefetch metadata and primary artwork when hovering a library card.
        #[cfg(feature = "bern-module-library")]
        #[on(library::prefetch)]
        fn prefetch_library_show(&mut self, id: String) -> Result<(), CommandError>;

        /// Details saved metadata, a provider mapping or watch state. Let the
        /// optional library compare its own wall; do not send this back to anime.
        #[cfg(feature = "bern-module-anime")]
        #[on(anime::catalog_changed)]
        fn anime_catalog_changed(&mut self) -> Result<(), CommandError>;

        /// The library matched or removed videos: the anime pages show the
        /// files anew.
        #[cfg(feature = "bern-module-library")]
        #[on(library::files_changed)]
        fn library_files_changed(&mut self) -> Result<(), CommandError>;

        /// The account sync wrote data from another device or a file:
        /// settings, accounts, the library and what was watched are read
        /// anew, and the `sources` new here are scanned.
        #[cfg(feature = "bern-module-sync")]
        #[on(sync::restored)]
        fn sync_restored(
            &mut self,
            settings: bool,
            accounts: bool,
            library: bool,
            history: bool,
            sources: Vec<i64>,
        ) -> Result<(), CommandError>;

        /// Shrink the player into the mini player and keep playing.
        fn minimize(&mut self) -> Result<(), CommandError>;

        /// Grow the mini player back into the player.
        fn expand(&mut self) -> Result<(), CommandError>;

        /// The frame that flew in has landed under the player: the window
        /// takes on playback's bars and the mini player leaves.
        fn arrive(&mut self) -> Result<(), CommandError>;

        /// Stop playing.
        fn close_player(&mut self) -> Result<(), CommandError>;

        /// Pause, or play on.
        fn toggle_pause(&mut self) -> Result<(), CommandError>;
        fn toggle_mute(&mut self) -> Result<(), CommandError>;
        fn set_muted(&mut self, muted: bool) -> Result<(), CommandError>;
        fn set_debug_hud(&mut self, enabled: bool) -> Result<(), CommandError>;
        fn toggle_debug_hud(&mut self) -> Result<(), CommandError>;
        fn player_tick(&mut self) -> Result<(), CommandError>;
        /// A request of remote access: `state` or `command`, in JSON.
        #[cfg(feature = "bern-module-remote")]
        fn remote_control(&mut self, action: String, args: String) -> Result<String, CommandError>;
        fn seek(&mut self, progress: f64) -> Result<(), CommandError>;
        fn skip(&mut self, seconds: f64) -> Result<(), CommandError>;
        #[errors("no_such_chapter")]
        fn seek_chapter(&mut self, id: i64) -> Result<(), CommandError>;
        /// Skip only the recognized OP/ED containing the current position.
        fn skip_segment(&mut self) -> Result<(), CommandError>;
        fn select_episode(&mut self, episode: i64) -> Result<(), CommandError>;
        fn change_episode(&mut self, delta: i64) -> Result<(), CommandError>;
        fn player_panel(&mut self, visible: bool) -> Result<(), CommandError>;
        fn player_tab(&mut self, tab: PlayerTab) -> Result<(), CommandError>;
        /// Show subtitle track `id`, or none when it is negative.
        #[errors("no_such_track")]
        fn select_subtitle_track(&mut self, id: i64) -> Result<(), CommandError>;
        #[errors("no_such_track")]
        fn select_audio_track(&mut self, id: i64) -> Result<(), CommandError>;
        fn set_enhancement(&mut self, value: String) -> Result<(), CommandError>;
        fn set_filter(&mut self, value: String) -> Result<(), CommandError>;
        /// Open or exit an upscaler/filter drill-down sub-page (`""` = root).
        fn set_enhancement_page(&mut self, page: String) -> Result<(), CommandError>;
        /// Open Settings › Plugins filtered to the Picture category.
        fn open_picture_plugins(&mut self) -> Result<(), CommandError>;
        fn set_subtitle_supersampling(&mut self, enabled: bool) -> Result<(), CommandError>;
        fn set_player_number(&mut self, key: String, value: f64) -> Result<(), CommandError>;
        /// Preview volume without writing a preference for every gesture frame.
        fn preview_player_volume(&mut self, value: f64) -> Result<(), CommandError>;
        fn set_skip_intro(&mut self, value: bool) -> Result<(), CommandError>;
        /// Save the picture on screen, with its subtitles, at the video's
        /// size in Pictures › Erika.
        fn screenshot(&mut self) -> Result<(), CommandError>;
        fn set_gif_duration(&mut self, seconds: i64) -> Result<(), CommandError>;
        fn set_gif_quality(&mut self, quality: GifQuality) -> Result<(), CommandError>;
        fn export_gif(&mut self) -> Result<(), CommandError>;
        fn export_diagnostics(&mut self) -> Result<(), CommandError>;
        fn show_matching(&mut self, open: bool) -> Result<(), CommandError>;
        fn search_matching(&mut self, query: String) -> Result<(), CommandError>;
        fn set_matching_target(&mut self, target: MatchingTarget) -> Result<(), CommandError>;
        fn choose_match_show(&mut self, id: String) -> Result<(), CommandError>;
        fn choose_match_season(&mut self, id: String) -> Result<(), CommandError>;
        fn back_to_match_results(&mut self) -> Result<(), CommandError>;
        fn confirm_match_episode(&mut self, id: String) -> Result<(), CommandError>;
        fn block_media_match(&mut self) -> Result<(), CommandError>;
        /// Stop waiting for pre-playback danmaku loading and start playing immediately.
        fn skip_danmaku_preload(&mut self) -> Result<(), CommandError>;
        /// Cancel pre-playback danmaku loading and stay on the current screen.
        fn cancel_danmaku_preload(&mut self) -> Result<(), CommandError>;
        fn send_danmaku(&mut self, text: String) -> Result<(), CommandError>;
        /// Set a danmaku slider: `opacity`, `font_size`, `speed` (0 to 1),
        /// `delay` (seconds), `outline_width`, `shadow_offset` or `track_gap_ratio`.
        #[errors("unknown_danmaku_option")]
        fn set_danmaku_number(&mut self, key: String, value: f64) -> Result<(), CommandError>;
        /// Set `supersampling`, `merge`, `block_top`, `block_bottom`,
        /// `block_scroll`, `random_colors`, `allow_stacking` or `allow_scroll_overwrite`.
        #[errors("unknown_danmaku_option")]
        fn set_danmaku_switch(&mut self, key: String, value: bool) -> Result<(), CommandError>;
        fn set_danmaku_shadow_style(
            &mut self,
            style: DanmakuShadowStyle,
        ) -> Result<(), CommandError>;
        fn set_danmaku_limits(
            &mut self,
            max_quantity: i64,
            max_lines_per_mode: i64,
        ) -> Result<(), CommandError>;
        fn set_danmaku_font(&mut self, family: String) -> Result<(), CommandError>;
        fn attach_danmaku_font(&mut self, source: MediaSource) -> Result<(), CommandError>;
        fn clear_danmaku_font(&mut self) -> Result<(), CommandError>;
        fn add_danmaku_block_word(&mut self, word: String) -> Result<(), CommandError>;
        fn remove_danmaku_block_word(&mut self, word: String) -> Result<(), CommandError>;
        fn set_danmaku_track_enabled(&mut self, id: i64, enabled: bool)
        -> Result<(), CommandError>;
        fn shift_danmaku_track_offset(&mut self, id: i64, seconds: f64)
        -> Result<(), CommandError>;
        fn remove_danmaku_track(&mut self, id: i64) -> Result<(), CommandError>;
        /// Show the comments of a Bilibili xml or Dandanplay json file over
        /// what plays.
        fn mount_danmaku(&mut self, source: MediaSource) -> Result<(), CommandError>;
        /// Show danmaku `seconds` later than their own time (earlier when
        /// negative), within ten minutes either way; for the settings and
        /// plugins such as automatic danmaku offset.
        fn set_danmaku_offset(&mut self, seconds: f64) -> Result<(), CommandError>;
        /// Move the danmaku offset by `seconds`: the danmaku button's
        /// advance and delay by five seconds.
        fn shift_danmaku_offset(&mut self, seconds: f64) -> Result<(), CommandError>;
        /// Send the next comments in `rgb` (`0xRRGGBB`).
        #[errors("invalid_color")]
        fn set_danmaku_color(&mut self, rgb: i64) -> Result<(), CommandError>;
        /// Send the next comments in the color `#RRGGBB` (or `RRGGBB`) names.
        #[errors("invalid_color")]
        fn set_danmaku_color_hex(&mut self, hex: String) -> Result<(), CommandError>;
        fn attach_subtitle(&mut self, source: MediaSource) -> Result<(), CommandError>;
        fn set_subtitle_delay(&mut self, seconds: f64) -> Result<(), CommandError>;
        fn shift_subtitle_delay(&mut self, seconds: f64) -> Result<(), CommandError>;
        #[errors("no_such_track", "cannot_remove_track")]
        fn remove_subtitle_track(&mut self, id: i64) -> Result<(), CommandError>;
        fn set_subtitle_color(&mut self, color: SubtitleColor) -> Result<(), CommandError>;
        fn set_subtitle_alignment(
            &mut self,
            alignment: SubtitleAlignment,
        ) -> Result<(), CommandError>;
        #[errors("unknown_subtitle_option")]
        fn set_subtitle_style_number(
            &mut self,
            key: String,
            value: f64,
        ) -> Result<(), CommandError>;
        #[errors("unknown_subtitle_option")]
        fn set_subtitle_style_switch(
            &mut self,
            key: String,
            value: bool,
        ) -> Result<(), CommandError>;
        fn set_subtitle_font(&mut self, family: String) -> Result<(), CommandError>;
        fn attach_subtitle_font(&mut self, source: MediaSource) -> Result<(), CommandError>;
        fn clear_subtitle_font(&mut self) -> Result<(), CommandError>;

        fn set_accent(&mut self, accent: Accent) -> Result<(), CommandError>;

        /// Sign in to dandanplay; the account shows when the service
        /// answers.
        #[cfg(feature = "bern-module-account")]
        fn sign_in(&mut self, user: String, password: String) -> Result<(), CommandError>;
        #[cfg(feature = "bern-module-account")]
        fn sign_out(&mut self) -> Result<(), CommandError>;
        /// Opens or closes the accounts at the foot of the sidebar; signing
        /// in to one of them closes them.
        #[cfg(feature = "bern-module-account")]
        fn show_account_picker(&mut self, open: bool) -> Result<(), CommandError>;
        #[cfg(feature = "bern-module-account")]
        fn open_account_login(&mut self, settings_window: bool) -> Result<(), CommandError>;
        #[cfg(feature = "bern-module-account")]
        fn close_account_login(&mut self) -> Result<(), CommandError>;
        #[cfg(feature = "bern-module-account")]
        fn cancel_account_login(&mut self) -> Result<(), CommandError>;
        #[cfg(feature = "bern-module-account")]
        fn submit_account_login(
            &mut self,
            bangumi: bool,
            user: String,
            password: String,
            captcha: String,
        ) -> Result<(), CommandError>;

        #[cfg(feature = "bern-module-account")]
        fn open_bangumi_login(&mut self, settings_window: bool) -> Result<(), CommandError>;
        #[cfg(feature = "bern-module-account")]
        fn refresh_bangumi_captcha(&mut self) -> Result<(), CommandError>;
        #[cfg(feature = "bern-module-account")]
        fn close_bangumi_login(&mut self) -> Result<(), CommandError>;
        #[cfg(feature = "bern-module-account")]
        fn bangumi_sign_in(
            &mut self,
            email: String,
            password: String,
            captcha: String,
        ) -> Result<(), CommandError>;
        #[cfg(feature = "bern-module-account")]
        fn bangumi_sign_out(&mut self) -> Result<(), CommandError>;
        #[cfg(feature = "bern-module-account")]
        fn check_bangumi_session(&mut self) -> Result<(), CommandError>;
        #[cfg(feature = "bern-module-account")]
        fn dismiss_bangumi_expired(&mut self) -> Result<(), CommandError>;
        /// Directly update the signed-in user's Bangumi collection for `subject_id`
        /// without requiring a local library entry or TMDB mapping.
        /// `status`: `wish`, `do`, `collect`, `on_hold`, or `dropped` (omitted keeps current;
        /// defaults to `wish` when creating a new collection).
        /// `score`: 1 to 10 to rate, 0 to clear (omitted keeps current).
        /// `comment`, `tags`, `private`: omitted keeps the current Bangumi value.
        #[cfg(feature = "bern-module-account")]
        #[errors("bangumi_required", "invalid_arguments", "bangumi_failed")]
        fn bangumi_update_collection(
            &mut self,
            subject_id: i64,
            status: Option<String>,
            score: Option<i64>,
            comment: Option<String>,
            tags: Option<String>,
            private: Option<bool>,
        ) -> Result<BangumiCollectionResult, CommandError>;
        /// Directly mark one or more Bangumi episodes watched (`true`) or unwatched
        /// (`false`) for `subject_id` without requiring a local library entry.
        /// Pass Bangumi episode IDs from `erika.bangumi_subject` in `episode_ids`.
        #[cfg(feature = "bern-module-account")]
        #[errors("bangumi_required", "invalid_arguments", "bangumi_failed")]
        fn bangumi_mark_episodes(
            &mut self,
            subject_id: i64,
            episode_ids: Vec<i64>,
            watched: bool,
        ) -> Result<BangumiCollectionResult, CommandError>;

        fn set_appearance(&mut self, appearance: Appearance) -> Result<(), CommandError>;
        fn set_app_icon(&mut self, icon: AppIcon) -> Result<(), CommandError>;
        /// Clear `notice` once its display duration has elapsed so reopening
        /// settings or re-expanding the player does not replay stale notices.
        fn expire_notice(&mut self) -> Result<(), CommandError>;
        /// Open the settings window directly on `page`.
        fn open_settings_page(&mut self, page: SettingsPage) -> Result<(), CommandError>;
        /// Notify the engine that `page` is now visible in Settings so deferred
        /// work (such as plugin market refresh or GPU upscaler capability probe)
        /// starts lazily on first visit instead of during cold startup.
        fn visit_settings_page(&mut self, page: SettingsPage) -> Result<(), CommandError>;

        /// Open an http(s) address in the system's browser.
        #[errors("invalid_url", "platform_unavailable")]
        fn open_url(&mut self, url: String) -> Result<(), CommandError>;
        /// Copy the localized external-AI handoff prompt to the clipboard.
        fn copy_external_ai_prompt(&mut self) -> Result<(), CommandError>;

        /// Give `action` the shortcut `keys`, as Bern writes them
        /// (`cmd+o`, `space`); empty for none. Keys another action has stay
        /// that action's: a notice names it.
        #[errors("invalid_shortcut")]
        fn set_shortcut(&mut self, action: KeyAction, keys: String) -> Result<(), CommandError>;
        /// Give `action` its default shortcut again, unless another action
        /// has those keys now.
        fn reset_shortcut(&mut self, action: KeyAction) -> Result<(), CommandError>;
        /// Every shortcut as it is by default.
        fn reset_shortcuts(&mut self) -> Result<(), CommandError>;

        /// Adjust the minimum process-wide runtime log capture level.
        fn set_runtime_log_level(&mut self, level: RuntimeLogLevel) -> Result<(), CommandError>;
        /// Clear the in-memory runtime log ring buffer.
        fn clear_runtime_logs(&mut self) -> Result<(), CommandError>;
        /// Copy filtered runtime logs as plain text to the clipboard.
        fn copy_runtime_logs(
            &mut self,
            level: RuntimeLogLevel,
            keyword: String,
        ) -> Result<(), CommandError>;
        /// Copy a single formatted log line to the clipboard.
        fn copy_runtime_log_line(&mut self, line: String) -> Result<(), CommandError>;
        /// Export filtered runtime logs to a chosen file, SAF document, or browser download target.
        fn export_runtime_logs(
            &mut self,
            target: String,
            level: RuntimeLogLevel,
            keyword: String,
        ) -> Result<(), CommandError>;
    }
    #[value]
    pub struct BangumiSubject {
        pub id: i64,
        pub name: String,
        pub name_cn: String,
        pub date: String,
        pub rating: f64,
        pub summary: String,
    }
    #[value]
    pub struct BangumiEpisode {
        pub id: i64,
        pub number: f64,
        pub name: String,
        pub air_date: String,
        pub kind: String,
        pub watched: bool,
    }
    #[value]
    pub struct BangumiSubjectDetail {
        pub id: i64,
        pub name: String,
        pub name_cn: String,
        pub date: String,
        pub rating: f64,
        pub summary: String,
        pub signed_in: bool,
        pub status: String,
        pub score: i64,
        pub comment: String,
        pub tags: String,
        pub private: bool,
        pub episodes: Vec<BangumiEpisode>,
    }
    #[value]
    pub struct BangumiCollectionResult {
        pub subject_id: i64,
        pub status: String,
        pub score: i64,
        pub comment: String,
        pub tags: String,
        pub private: bool,
        pub watched_episodes: i64,
        pub total_episodes: i64,
    }
    #[value]
    pub struct SearchActions {
        pub theme: bool,
        pub danmaku: bool,
        pub skip_intro: bool,
        pub optional: bool,
        pub plugins: bool,
        pub keys: bool,
        pub open_file: bool,
        pub schedule: bool,
        pub dark: bool,
        pub has_settings: bool,
        pub has_operations: bool,
        pub empty: bool,
    }

    #[queries]
    pub trait Queries {
        fn chat_history(
            &self,
            text: String,
            recent: bool,
            revision: i64,
            answer: Answer<ChatHistory>,
        );
        #[reads(features)]
        fn search_actions(&self, text: String, answer: Answer<SearchActions>);
        #[reads(features)]
        fn find_settings(&self, text: String, answer: Answer<Vec<SettingResult>>);
        /// Search Bangumi anime subjects directly by title or keyword without
        /// requiring a local library entry or TMDB mapping. Use this (instead of
        /// `anime.search`) to look up a Bangumi `subject_id` before direct reads
        /// or updates via `erika.bangumi_subject` / `erika.bangumi_update_collection`.
        fn bangumi_search(&self, keyword: String, answer: Answer<Vec<BangumiSubject>>);
        /// Read a Bangumi subject's metadata, episode list (with Bangumi episode IDs),
        /// and — when signed in to Bangumi — the user's collection status, score,
        /// comment, tags, privacy, and per-episode watched state directly by
        /// `subject_id` without requiring a local library entry.
        fn bangumi_subject(&self, subject_id: i64, answer: Answer<BangumiSubjectDetail>);
        /// Return a JSON array of AI tools registered by enabled plugins via `extend.agentTools`.
        fn plugin_tools(&self, answer: Answer<String>);
        /// Read buffered runtime logs matching `level` and `keyword` without storing the list in global state.
        #[reads(runtime_log_revision, runtime_log_level)]
        fn runtime_logs(
            &self,
            level: RuntimeLogLevel,
            keyword: String,
            limit: i64,
            answer: Answer<RuntimeLogSnapshot>,
        );
    }
}

impl Default for erika::Account {
    fn default() -> Self {
        Self {
            signed_in: false,
            prompt: false,
            settings_window: false,
            name: String::new(),
            user: String::new(),
            avatar: None,
            busy: false,
            error: String::new(),
        }
    }
}

impl Default for erika::BangumiAccount {
    fn default() -> Self {
        Self {
            signed_in: false,
            name: String::new(),
            user: String::new(),
            email: String::new(),
            avatar: None,
            busy: false,
            error: String::new(),
            prompt: false,
            settings_window: false,
            expired: false,
            captcha: None,
        }
    }
}

impl Default for erika::ResourceSearchState {
    fn default() -> Self {
        Self {
            open: false,
            query: String::new(),
            source: String::new(),
            searching: false,
            error: String::new(),
            items: Vec::new(),
            has_items: false,
        }
    }
}

impl Default for erika::HdrOutputMode {
    fn default() -> Self {
        Self::Auto
    }
}

impl Default for erika::DecodeBackend {
    fn default() -> Self {
        Self::Auto
    }
}

impl Default for erika::RendererBackend {
    fn default() -> Self {
        Self::Auto
    }
}

impl Default for erika::DanmakuShadowStyle {
    fn default() -> Self {
        Self::Strong
    }
}

impl Default for erika::SubtitleColor {
    fn default() -> Self {
        Self::Default
    }
}

impl Default for erika::SubtitleAlignment {
    fn default() -> Self {
        Self::Default
    }
}

impl Default for erika::GifQuality {
    fn default() -> Self {
        Self::Normal
    }
}

impl Default for erika::PlayerHudLayout {
    fn default() -> Self {
        Self::Default
    }
}

impl Default for erika::SubtitleStyleSettings {
    fn default() -> Self {
        Self {
            color: erika::SubtitleColor::Default,
            outline_width: 2.0,
            shadow_depth: 0.0,
            alignment: erika::SubtitleAlignment::Default,
            margin_vertical: 54.0,
            bold: false,
            font_family: String::new(),
            font_file: String::new(),
            override_ass: false,
        }
    }
}

impl Default for erika::LanPeerAuthMode {
    fn default() -> Self {
        Self::Open
    }
}

impl Default for erika::LanPeerPermissions {
    fn default() -> Self {
        Self::Full
    }
}

impl Default for erika::RuntimeLogLevel {
    fn default() -> Self {
        Self::Info
    }
}

impl Default for erika::LanPeersState {
    fn default() -> Self {
        Self {
            active: false,
            server_enabled: true,
            server_running: false,
            discoverable: true,
            device_name: String::new(),
            port: 19840,
            auth_mode: erika::LanPeerAuthMode::Open,
            has_token: false,
            token_preview: String::new(),
            lan_urls: Vec::new(),
            discovered: Vec::new(),
            peers: Vec::new(),
            scanning: false,
            status: String::new(),
            error: String::new(),
            saved_revision: 0,
        }
    }
}
