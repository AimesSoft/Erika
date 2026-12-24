//! The playback kernel: liberika where `liberika_kernel` is set (`build.rs`),
//! and its WebCodecs/Canvas adapter in browsers. Other targets and tests keep
//! the simulated preview clock.

#[cfg(liberika_kernel)]
mod liberika;

mod web;

use erika_protocol::erika::{
    DanmakuShadowStyle, DecodeBackend, HdrOutputMode, RendererBackend, SubtitleAlignment,
    SubtitleColor,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// One external sidecar subtitle passed into the kernel when opening media.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InitialExternalSubtitle {
    pub url: String,
    pub title: Option<String>,
    pub language: Option<String>,
    /// Explicitly chosen by the user for this video; takes precedence over
    /// language-ranked candidates on open.
    pub preferred: bool,
}

/// Engine-level playback/network/renderer configuration pushed to the kernel.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlaybackEngineConfig {
    pub hdr_output: HdrOutputMode,
    pub decode_backend: DecodeBackend,
    pub renderer_backend: RendererBackend,
    pub gpu_adapter_luid: u64,
    pub http_proxy: Option<String>,
    pub http_read_ahead_bytes: Option<u64>,
    pub http_back_buffer_bytes: Option<u64>,
    pub preferred_audio_languages: Vec<String>,
    pub preferred_subtitle_languages: Vec<String>,
    pub external_subtitles: Vec<InitialExternalSubtitle>,
}

/// Subtitle rendering style payload sent to the kernel.
#[derive(Clone, Debug, PartialEq)]
pub struct SubtitleStylePayload {
    pub color: SubtitleColor,
    pub outline_width: f64,
    pub shadow_depth: f64,
    pub alignment: SubtitleAlignment,
    pub margin_vertical: i64,
    pub bold: bool,
    pub font_family: String,
    pub font_file: String,
    pub override_ass: bool,
    pub font_bytes: Option<Vec<u8>>,
}

impl Default for SubtitleStylePayload {
    fn default() -> Self {
        Self {
            color: SubtitleColor::Default,
            outline_width: 2.0,
            shadow_depth: 0.0,
            alignment: SubtitleAlignment::Default,
            margin_vertical: 54,
            bold: false,
            font_family: String::new(),
            font_file: String::new(),
            override_ass: false,
            font_bytes: None,
        }
    }
}

/// A danmaku track snapshot reported by the active kernel.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KernelDanmakuTrack {
    pub id: i64,
    pub name: String,
    pub source: String,
    pub enabled: bool,
    pub offset_seconds: f64,
    pub count: i64,
}

/// One built-in upscaler mode discovered from the active playback kernel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KernelUpscalerDescriptor {
    pub id: String,
    pub group_id: String,
    pub group_name: String,
    pub name: String,
}

/// Upscaling and post-processing capabilities detected for this device.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KernelUpscalerCapabilities {
    pub modes: Vec<KernelUpscalerDescriptor>,
    pub supports_custom_network: bool,
    pub supports_post_process: bool,
}

/// Runtime execution state of an active upscaler or post-processing filter.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KernelShaderStatus {
    pub active: bool,
    pub building: bool,
    pub inactive: bool,
    pub engine: String,
    pub reason: String,
    pub gpu_ms: Option<f64>,
}

/// Concrete upscaler selection sent to the kernel.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum UpscalerTarget {
    #[default]
    Off,
    /// Built-in liberika mode identified by its stable label.
    Builtin(String),
    /// Runtime-loaded plugin network (`.esr` or supported mpv CNN shader).
    Custom {
        id: String,
        name: String,
        bytes: Vec<u8>,
    },
}

/// Concrete RGB post-processing filter sent to the kernel.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum FilterTarget {
    #[default]
    Off,
    Shader {
        id: String,
        name: String,
        bytes: Vec<u8>,
    },
}

/// The application player Erika plays in: `Players::video` of the
/// interface, the name every entry addresses it by.
#[cfg(liberika_kernel)]
pub const PLAYER: &str = "video";

/// What the engine asks of the kernel. Calls return at once; the kernel
/// works on its own thread and the engine reads the outcome from
/// [`Kernel::playback`] on its next tick.
pub trait Kernel: Send + Sync {
    fn is_browser(&self) -> bool {
        false
    }
    fn file_name(&self, _url: &str) -> Option<String> {
        None
    }
    fn prepare_source(&self, _url: &str) -> Result<(), String> {
        Ok(())
    }
    /// Preserve the initiating entry across asynchronous URL resolution.
    fn prepare_source_from(&self, url: &str, _entry: Option<bern::Entry>) -> Result<(), String> {
        self.prepare_source(url)
    }
    fn browser_file(&self, _client: &str, _url: &str, _name: &str) -> Result<(), String> {
        Err("This engine does not host browser playback".into())
    }
    fn browser_exchange(&self, _client: &str, _packet: &str) -> Result<String, String> {
        Err("This engine does not host browser playback".into())
    }
    /// The frontend hosts the kernel: video views draw through it.
    fn ready(&self) -> bool;
    /// Load `url` (a `file:` or `http(s):` address), seek to `start`
    /// seconds once it is open, and play.
    fn open(&self, url: &str, start: f64);
    /// Per-open private headers, never a process-global URL cache. Backends must
    /// reject unsupported authenticated requests rather than silently omit them.
    fn open_with_headers(
        &self,
        url: &str,
        start: f64,
        headers: Vec<(String, String)>,
    ) -> Result<(), String> {
        if !headers.is_empty() {
            return Err("此播放内核不支持自定义请求头，请使用签名播放地址".into());
        }
        self.open(url, start);
        Ok(())
    }
    fn play(&self);
    fn pause(&self);
    fn seek(&self, seconds: f64);
    fn set_volume(&self, volume: f64);
    fn set_muted(&self, _muted: bool) {}
    fn set_rate(&self, rate: f64);
    fn set_debug_hud(&self, _enabled: bool) {}
    /// Applied when opening the next media source.
    fn set_hardware_decode(&self, _enabled: bool) {}
    fn set_engine_config(&self, _config: &PlaybackEngineConfig) {}
    fn gpu_adapters(&self) -> Vec<(String, String)> {
        Vec::new()
    }
    fn select_audio(&self, id: i64);
    /// `None` turns subtitles off.
    fn select_subtitle(&self, id: Option<i64>);
    fn add_subtitle(&self, url: &str);
    fn remove_subtitle(&self, _id: i64) -> Result<(), String> {
        Err("unsupported".into())
    }
    /// 1 is the subtitles' own size.
    fn set_subtitle_scale(&self, scale: f64);
    fn set_subtitle_supersampling(&self, enabled: bool);
    fn set_subtitle_delay(&self, _seconds: f64) {}
    fn set_subtitle_style(&self, _style: &SubtitleStylePayload) {}
    fn register_subtitle_font_file(&self, _path: &Path) -> Result<(), String> {
        Err("unsupported".into())
    }
    fn clear_subtitle_fonts(&self) {}
    fn upscaler_capabilities(&self) -> KernelUpscalerCapabilities {
        KernelUpscalerCapabilities::default()
    }
    fn set_enhancement(&self, target: UpscalerTarget);
    fn set_filter(&self, _target: FilterTarget) {}
    /// How the comments over the video look and which show.
    fn set_danmaku(&self, config: &DanmakuConfig);
    /// Show the comments of a Bilibili xml or Dandanplay json file over
    /// what plays, as one more track; answers how many it holds.
    fn add_danmaku(&self, name: &str, contents: &str) -> Result<usize, String>;
    fn set_danmaku_track_enabled(&self, _id: i64, _enabled: bool) {}
    fn set_danmaku_track_offset(&self, _id: i64, _seconds: f64) {}
    fn remove_danmaku_track(&self, _id: i64) {}
    /// Show `text` now as the user's own comment, in `rgb` (`0xRRGGBB`),
    /// framed as theirs.
    fn send_danmaku(&self, text: &str, rgb: u32);
    /// Browser file I/O completes asynchronously on the player worker.
    fn mount_danmaku_file(&self, _url: &str, _name: &str) -> bool {
        false
    }
    fn take_danmaku_result(&self) -> Option<(String, Result<usize, String>)> {
        None
    }
    /// Browser captures are blob URLs, rather than filesystem paths.
    fn captured_source(&self) -> Option<String> {
        None
    }
    /// Save the picture on screen, with its subtitles, `width` pixels wide
    /// (the video's own width when `None`) as a PNG at `path`;
    /// [`Playback::still`] names it once it is written.
    fn capture(&self, path: &Path, width: Option<u32>);
    /// Save the picture on screen, optionally including rendered danmaku.
    fn capture_with_danmaku(&self, path: &Path, width: Option<u32>, _with_danmaku: bool) {
        self.capture(path, width);
    }
    /// Save the picture on screen like [`Kernel::capture`] and wait up to
    /// `timeout` for it to finish writing so an immediate transition can show
    /// the fresh still on its first frame. Returns `true` if `path` was
    /// written before `timeout`.
    fn capture_now(&self, path: &Path, width: Option<u32>, _timeout: Duration) -> bool {
        self.capture(path, width);
        false
    }
    fn export_gif(
        &self,
        _output_path: PathBuf,
        _start: f64,
        _end: f64,
        _high_quality: bool,
    ) -> Result<(), String> {
        Err("unsupported".into())
    }
    fn export_diagnostics(&self, _output_path: PathBuf) -> Result<String, String> {
        Err("unsupported".into())
    }
    /// Stop playing and let go of the media.
    fn close(&self);
    fn playback(&self) -> Playback;
    fn take_results(&self) -> Vec<OperationResult> {
        Vec::new()
    }
}

/// What the kernel last saw of the player.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Playback {
    /// Identifies the loaded media, so a queued report cannot restore old chapters.
    pub source: Option<String>,
    /// A source is open and has not failed.
    pub loaded: bool,
    pub playing: bool,
    /// Playback stopped at the end of the media.
    pub ended: bool,
    /// A frame of the video is on screen.
    pub picture: bool,
    /// Seconds.
    pub position: f64,
    pub duration: Option<f64>,
    pub chapters: Vec<Chapter>,
    pub audio_tracks: Vec<Track>,
    pub subtitle_tracks: Vec<Track>,
    pub audio_track: Option<i64>,
    pub subtitle_track: Option<i64>,
    /// Codec and height of the video, such as `HEVC · 1080p`.
    pub video: String,
    pub muted: bool,
    pub debug_hud: bool,
    pub container: String,
    pub diagnostics_summary: String,
    pub subtitle_now: String,
    pub danmaku_tracks: Vec<KernelDanmakuTrack>,
    /// Latest upscaler and shader capabilities reported by the active renderer.
    pub capabilities: Option<KernelUpscalerCapabilities>,
    pub upscaler_status: KernelShaderStatus,
    pub filter_status: KernelShaderStatus,
    /// The picture captured last.
    pub still: Option<PathBuf>,
    pub error: Option<String>,
}

/// How liberika draws danmaku, in its own terms.
#[derive(Clone, Debug, PartialEq)]
pub struct DanmakuConfig {
    pub enabled: bool,
    pub supersampling: bool,
    /// 0 to 1.
    pub opacity: f64,
    /// Points; liberika's own default is 30.
    pub font_size: f64,
    /// The share of the picture's height comments use, from the top.
    pub area: f64,
    /// How long a scrolling comment takes to cross.
    pub scroll_seconds: f64,
    /// Seconds later than their own time; negative is earlier.
    pub delay: f64,
    pub merge: bool,
    pub block_top: bool,
    pub block_bottom: bool,
    pub block_scroll: bool,
    /// Stable colors from liberika's palette in place of the comments' own.
    pub random_colors: bool,
    pub outline_width: f64,
    pub shadow_style: DanmakuShadowStyle,
    pub shadow_offset: f64,
    pub track_gap_ratio: f64,
    pub font_family: String,
    pub font_file: String,
    pub allow_stacking: bool,
    pub allow_scroll_overwrite: bool,
    pub max_quantity: Option<u32>,
    pub max_lines_per_mode: Option<u32>,
    pub block_words: Vec<String>,
}

/// A track of the media, named as the file names it.
#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub id: i64,
    pub name: String,
    pub external: bool,
    pub language: Option<String>,
    pub url: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Chapter {
    pub title: String,
    pub start: f64,
    pub end: Option<f64>,
}

/// The font file a page of this device's WebUI draws missing text with: a
/// browser cannot read the fonts of the device that serves it. It is the font
/// liberika carries, so the page needs none of its own.
pub fn page_font() -> Option<PathBuf> {
    #[cfg(liberika_kernel)]
    {
        let font = ::liberika::font::embedded_fallback_font()?;
        let path = bern::storage::cache_dir()?.join("page-font.ttf");
        let current = std::fs::metadata(&path).is_ok_and(|file| file.len() == font.len() as u64);
        if !current {
            std::fs::write(&path, font).ok()?;
        }
        Some(path)
    }
    #[cfg(not(liberika_kernel))]
    None
}

pub fn start() -> Option<Arc<dyn Kernel>> {
    #[cfg(not(target_arch = "wasm32"))]
    if bern::resources::Resources::host().is_served() {
        return Some(web::Web::install());
    }
    #[cfg(liberika_kernel)]
    {
        // Primary native session always owns liberika directly. Each remote
        // WebUI session creates its own isolated browser kernel via
        // `start_web()`, so browser playback never hijacks or stops local
        // desktop playback.
        Some(liberika::Liberika::install())
    }
    #[cfg(target_arch = "wasm32")]
    {
        Some(web::Web::install())
    }
    #[cfg(not(any(liberika_kernel, target_arch = "wasm32")))]
    {
        None
    }
}

/// Start an isolated browser playback kernel for one connected WebUI session.
pub fn start_web() -> Arc<dyn Kernel> {
    web::Web::install()
}

#[derive(Debug)]
pub enum Operation {
    Screenshot(PathBuf),
    Subtitle(String),
    Setting,
}
#[derive(Debug)]
pub struct OperationResult {
    pub source: Option<String>,
    pub operation: Operation,
    pub result: Result<(), String>,
}
