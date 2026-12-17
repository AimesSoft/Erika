//! liberika as Bern's media kernel. A thread of its own owns one
//! `PresenterRuntime` per player: it performs the hub's requests and the
//! engine's own settings, draws into the surface of the video view that
//! shows the player (its Metal layer on macOS; on Windows a swap chain for
//! composition, which it gives the view's SwapChainPanel; on Linux pictures
//! of the view's size, which it hands the view's frame sink) on each of
//! that view's display frames, keeps the audio going while no view shows
//! it, and reports what it sees to the hub and to the engine.

use super::{
    Chapter, DanmakuConfig, FilterTarget, Kernel, KernelShaderStatus, KernelUpscalerCapabilities,
    KernelUpscalerDescriptor, Operation, OperationResult, PLAYER, Playback, Track, UpscalerTarget,
};
use bern::media::kernel::{
    self as bern_kernel, ExecOp, ExecRequest, FrameTiming, KernelHub, MediaCapabilities,
    MediaCommand, MediaExecutor, MediaKernel, Observation, Phase, SurfaceHandle, SurfaceKind,
    SurfaceSize, VideoSurface,
};
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
use bern::media::kernel::{FrameSink, VideoFrame};
use bern::{CommandError, Value};
#[cfg(any(target_os = "macos", target_os = "ios", target_os = "tvos"))]
use liberika::MetalSurfaceHandle;
use liberika::core::LumaUpscalerBackendStatus;
use liberika::danmaku::{
    DanmakuColor, DanmakuItem, DanmakuLayoutConfig, DanmakuMode, DanmakuTimeline,
    DanmakuTrackSource,
};
use liberika::presenter::{PresenterConfig, PresenterRuntime};
use liberika::renderer::pipeline::{LumaUpscalerMode, UpscalerCapabilities};
use liberika::renderer::post_process::{PostProcessRuntimeInfo, PostProcessStatus};
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
use liberika::{FlutterTextureHandle, FlutterTextureKind};
use liberika::{
    MediaRequest, PlatformSurface, PlayerError, PlayerEvent, PlayerState, TrackInfo, TrackKind,
    TrackSelection,
};
#[cfg(target_os = "windows")]
use liberika::{SurfaceOutputCapabilities, WgpuSurfaceHandle, WgpuSurfaceKind};
#[cfg(target_os = "android")]
use liberika::{WgpuSurfaceHandle, WgpuSurfaceKind};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How often a player reports its position while nothing else changes.
const REPORT_EVERY: Duration = Duration::from_millis(100);
/// How often a player no view shows pumps its audio.
const AUDIO_EVERY: Duration = Duration::from_millis(10);
/// Display frames after which a paused player whose picture stopped
/// changing renders no more until something changes: a frame sink's every
/// picture is read back from the GPU. Two seconds at 60 Hz, which covers a
/// hardware decoder's preroll after a seek.
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
const SETTLED_AFTER: u32 = 120;

type Hub = Arc<Mutex<Option<Arc<dyn KernelHub>>>>;

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "tvos"))]
unsafe extern "C" {
    fn objc_retain(object: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
    fn objc_release(object: *mut std::ffi::c_void);
}

#[cfg(target_os = "android")]
#[link(name = "android")]
unsafe extern "C" {
    fn ANativeWindow_acquire(window: *mut std::ffi::c_void);
    fn ANativeWindow_release(window: *mut std::ffi::c_void);
}

/// A reference to a view's native surface, for as long as the thread of the
/// presenters may reach it. That thread can be busy opening a stream past the
/// time a view waits for it to let go, and the view's own surface is gone by
/// the time it gets there.
struct Held(usize);

// SAFETY: both kinds of surface are reference counted across threads.
unsafe impl Send for Held {}

impl Held {
    fn of(surface: &VideoSurface) -> Option<Held> {
        match surface.handle {
            #[cfg(any(target_os = "macos", target_os = "ios", target_os = "tvos"))]
            SurfaceHandle::MetalLayer(layer) => {
                // SAFETY: the view keeps the layer alive during this call.
                unsafe { objc_retain(layer as *mut _) };
                Some(Held(layer as usize))
            }
            #[cfg(target_os = "android")]
            SurfaceHandle::NativeWindow(window) => {
                // SAFETY: the view keeps the window alive during this call.
                unsafe { ANativeWindow_acquire(window as *mut _) };
                Some(Held(window as usize))
            }
            #[allow(unreachable_patterns)]
            _ => None,
        }
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        // SAFETY: `of` took this reference.
        #[cfg(any(target_os = "macos", target_os = "ios", target_os = "tvos"))]
        unsafe {
            objc_release(self.0 as *mut _)
        };
        // SAFETY: `of` took this reference.
        #[cfg(target_os = "android")]
        unsafe {
            ANativeWindow_release(self.0 as *mut _)
        };
    }
}

pub struct Liberika {
    sender: Sender<Message>,
    hub: Hub,
    playback: Arc<Mutex<Playback>>,
    capabilities: Arc<Mutex<Option<KernelUpscalerCapabilities>>>,
    results: Arc<Mutex<Vec<OperationResult>>>,
    frames: Arc<Frames>,
    /// Single-use private open packets, addressed by random handles in the hub.
    opens: Mutex<HashMap<String, Opening>>,
}

#[cfg(test)]
#[path = "liberika_tests.rs"]
mod tests;

struct Opening {
    url: String,
    start: f64,
    headers: Vec<(String, String)>,
}
/// The latest display frame of each view, and whether the worker was told.
#[derive(Default)]
struct Frames {
    pending: AtomicBool,
    latest: Mutex<HashMap<String, (FrameTiming, Instant)>>,
}

enum Message {
    Request(ExecRequest, Option<Opening>),
    Attach {
        view: String,
        player: String,
        surface: VideoSurface,
        held: Option<Held>,
    },
    Resize {
        view: String,
        size: SurfaceSize,
    },
    Detach {
        view: String,
        done: Sender<()>,
    },
    Frame,
    Set(Setting),
    Close,
    Detached,
}

enum Setting {
    Rate(f64),
    HardwareDecode(bool),
    AudioTrack(i64),
    SubtitleTrack(Option<i64>),
    AddSubtitle(String),
    SubtitleScale(f64),
    SubtitleSupersampling(bool),
    Upscaler(UpscalerTarget),
    Filter(FilterTarget),
    Capture(PathBuf, Option<u32>, Option<Sender<bool>>),
    Danmaku(DanmakuConfig),
    AddDanmaku(String, DanmakuTimeline),
    SendDanmaku(String, u32),
}

impl Liberika {
    /// Start the kernel's thread and install the kernel in Bern.
    pub fn install() -> Arc<dyn Kernel> {
        // FFmpeg's MediaCodec decoder attaches its threads through the VM.
        #[cfg(target_os = "android")]
        // SAFETY: the runtime gives the live VM of this process.
        if let Err(error) = unsafe {
            liberika::ffmpeg::register_android_java_vm(ndk_context::android_context().vm())
        } {
            eprintln!("Software decoding only: {error}");
        }
        let (sender, receiver) = channel();
        let hub: Hub = Arc::default();
        let playback = Arc::new(Mutex::new(Playback::default()));
        let capabilities = Arc::new(Mutex::new(None));
        let results = Arc::new(Mutex::new(Vec::new()));
        let frames = Arc::new(Frames::default());
        let shared = (
            Arc::clone(&hub),
            Arc::clone(&playback),
            Arc::clone(&capabilities),
            Arc::clone(&frames),
            Arc::clone(&results),
        );
        // Presenters stay on the thread that creates them.
        std::thread::Builder::new()
            .name("liberika".into())
            .spawn(move || {
                let (hub, playback, capabilities, frames, results) = shared;
                Worker {
                    receiver,
                    hub,
                    playback,
                    capabilities,
                    results,
                    frames,
                    players: HashMap::new(),
                    views: Vec::new(),
                    settings: Settings::default(),
                }
                .run()
            })
            .expect("start the liberika thread");
        let kernel = Arc::new(Liberika {
            sender,
            hub,
            playback,
            capabilities,
            frames,
            results,
            opens: Mutex::default(),
        });
        bern_kernel::install(kernel.clone());
        kernel
    }

    fn send(&self, message: Message) {
        let _ = self.sender.send(message);
    }

    /// Send a standard media command through the hub, as every entry does,
    /// so it is validated, versioned and seen by all of them.
    fn dispatch(&self, command: MediaCommand, params: Vec<Value>) {
        let Some(hub) = self.hub.lock().expect("hub lock").clone() else {
            return;
        };
        hub.dispatch(
            command,
            params,
            Box::new(move |result| {
                if let Err(error) = result {
                    eprintln!("liberika: {} failed: {}", command.id(), error.code);
                }
            }),
        );
    }
}

fn player() -> Value {
    Value::Text(PLAYER.into())
}

impl Kernel for Liberika {
    fn ready(&self) -> bool {
        self.hub.lock().expect("hub lock").is_some()
    }

    fn open(&self, url: &str, start: f64) {
        let _ = self.open_with_headers(url, start, Vec::new());
    }

    fn open_with_headers(
        &self,
        url: &str,
        start: f64,
        headers: Vec<(String, String)>,
    ) -> Result<(), String> {
        let Some(hub) = self.hub.lock().expect("hub lock").clone() else {
            return Err("播放内核尚未就绪".into());
        };
        *self.playback.lock().expect("playback lock") = Playback::default();
        let handle = format!("erika-playback://{}", erika_catalog::MediaId::new().0);
        self.opens.lock().expect("opens lock").insert(
            handle.clone(),
            Opening {
                url: url.into(),
                start,
                headers,
            },
        );
        // Hub dispatch calls execute synchronously. Only that invocation can
        // consume this random handle; the worker receives the packet by value.
        hub.dispatch(
            MediaCommand::Open,
            vec![player(), Value::Record(vec![Value::Text(handle.clone())])],
            Box::new(|_| {}),
        );
        if self
            .opens
            .lock()
            .expect("opens lock")
            .remove(&handle)
            .is_some()
        {
            return Err("播放请求未被内核接收".into());
        }
        self.dispatch(MediaCommand::Play, vec![player()]);
        Ok(())
    }

    fn play(&self) {
        self.dispatch(MediaCommand::Play, vec![player()]);
    }

    fn pause(&self) {
        self.dispatch(MediaCommand::Pause, vec![player()]);
    }

    fn seek(&self, seconds: f64) {
        let Some(duration) = self.playback().duration else {
            return;
        };
        let position = (seconds.clamp(0.0, duration) * 1000.0) as i64;
        self.dispatch(MediaCommand::Seek, vec![player(), Value::Int(position)]);
    }

    fn set_volume(&self, volume: f64) {
        self.dispatch(
            MediaCommand::SetVolume,
            vec![player(), Value::Float(volume.clamp(0.0, 1.0))],
        );
    }

    fn set_rate(&self, rate: f64) {
        self.send(Message::Set(Setting::Rate(rate)));
    }

    fn set_hardware_decode(&self, enabled: bool) {
        self.send(Message::Set(Setting::HardwareDecode(enabled)));
    }

    fn select_audio(&self, id: i64) {
        self.send(Message::Set(Setting::AudioTrack(id)));
    }

    fn select_subtitle(&self, id: Option<i64>) {
        self.send(Message::Set(Setting::SubtitleTrack(id)));
    }

    fn add_subtitle(&self, url: &str) {
        self.send(Message::Set(Setting::AddSubtitle(url.into())));
    }

    fn set_subtitle_scale(&self, scale: f64) {
        self.send(Message::Set(Setting::SubtitleScale(scale)));
    }

    fn set_subtitle_supersampling(&self, enabled: bool) {
        self.send(Message::Set(Setting::SubtitleSupersampling(enabled)));
    }

    fn upscaler_capabilities(&self) -> KernelUpscalerCapabilities {
        if let Some(caps) = self.capabilities.lock().expect("capabilities lock").clone() {
            return caps;
        }
        let probed = convert_capabilities(::liberika::renderer::probe_default_upscalers());
        let mut guard = self.capabilities.lock().expect("capabilities lock");
        guard.get_or_insert(probed).clone()
    }

    fn set_enhancement(&self, target: UpscalerTarget) {
        self.send(Message::Set(Setting::Upscaler(target)));
    }

    fn set_filter(&self, target: FilterTarget) {
        self.send(Message::Set(Setting::Filter(target)));
    }

    fn set_danmaku(&self, config: &DanmakuConfig) {
        self.send(Message::Set(Setting::Danmaku(config.clone())));
    }

    fn add_danmaku(&self, name: &str, contents: &str) -> Result<usize, String> {
        let timeline = DanmakuTimeline::parse_auto(contents).map_err(|error| error.to_string())?;
        let count = timeline.len();
        self.send(Message::Set(Setting::AddDanmaku(name.into(), timeline)));
        Ok(count)
    }

    fn send_danmaku(&self, text: &str, rgb: u32) {
        self.send(Message::Set(Setting::SendDanmaku(text.into(), rgb)));
    }

    fn capture(&self, path: &Path, width: Option<u32>) {
        self.send(Message::Set(Setting::Capture(
            path.to_path_buf(),
            width,
            None,
        )));
    }

    fn capture_now(&self, path: &Path, width: Option<u32>, timeout: Duration) -> bool {
        let (done, ready) = channel();
        self.send(Message::Set(Setting::Capture(
            path.to_path_buf(),
            width,
            Some(done),
        )));
        ready.recv_timeout(timeout).unwrap_or(false)
    }

    fn close(&self) {
        self.send(Message::Close);
    }

    fn take_results(&self) -> Vec<OperationResult> {
        std::mem::take(&mut *self.results.lock().expect("result lock"))
    }

    fn playback(&self) -> Playback {
        self.playback.lock().expect("playback lock").clone()
    }
}

impl MediaExecutor for Liberika {
    fn execute(&self, mut request: ExecRequest) {
        let opening = if let ExecOp::Load { url } = &mut request.op {
            let opening = if request.player == PLAYER {
                self.opens.lock().expect("opens lock").remove(url)
            } else {
                None
            };
            if let Some(opening) = &opening {
                *url = opening.url.clone();
            } else if url.starts_with("erika-playback:") {
                let hub = self.hub.lock().expect("hub lock").clone();
                if let Some(hub) = hub {
                    hub.complete(
                        request.request,
                        Err(CommandError::new("expired_open", "播放请求已失效")),
                    );
                }
                return;
            }
            opening
        } else {
            None
        };
        self.send(Message::Request(request, opening));
    }
}

impl MediaKernel for Liberika {
    fn capabilities(&self) -> MediaCapabilities {
        MediaCapabilities {
            backend: "liberika".into(),
            backend_version: "0.2".into(),
            background_playback: true,
            multi_view: false,
        }
    }

    fn surfaces(&self) -> Vec<SurfaceKind> {
        #[cfg(any(target_os = "macos", target_os = "ios", target_os = "tvos"))]
        let kind = SurfaceKind::MetalLayer;
        #[cfg(target_os = "windows")]
        let kind = SurfaceKind::SwapChainPanel;
        #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
        let kind = SurfaceKind::FrameSink;
        #[cfg(target_os = "android")]
        let kind = SurfaceKind::NativeWindow;
        vec![kind]
    }

    fn attached(&self, hub: Arc<dyn KernelHub>) {
        *self.hub.lock().expect("hub lock") = Some(hub);
    }

    fn detached(&self) {
        *self.hub.lock().expect("hub lock") = None;
        self.send(Message::Detached);
    }

    fn attach_surface(&self, view: &str, player: &str, surface: VideoSurface) {
        self.send(Message::Attach {
            view: view.into(),
            player: player.into(),
            held: Held::of(&surface),
            surface,
        });
    }

    fn resize_surface(&self, view: &str, size: SurfaceSize) {
        self.send(Message::Resize {
            view: view.into(),
            size,
        });
    }

    fn detach_surface(&self, view: &str) {
        let (done, detached) = channel();
        self.send(Message::Detach {
            view: view.into(),
            done,
        });
        // The view frees its layer next; a frame in flight finishes first.
        let _ = detached.recv_timeout(Duration::from_secs(2));
    }

    fn frame(&self, view: &str, timing: FrameTiming) {
        self.frames
            .latest
            .lock()
            .expect("frames lock")
            .insert(view.to_string(), (timing, Instant::now()));
        if !self.frames.pending.swap(true, Ordering::AcqRel) {
            self.send(Message::Frame);
        }
    }
}

/// Erika's own settings of its player, kept for each media it opens.
#[derive(Default)]
struct Settings {
    rate: Option<f64>,
    hardware_decode: Option<bool>,
    subtitle_scale: Option<f64>,
    subtitle_supersampling: bool,
    upscaler: UpscalerTarget,
    filter: FilterTarget,
    danmaku: Option<DanmakuConfig>,
}

fn convert_capabilities(caps: UpscalerCapabilities) -> KernelUpscalerCapabilities {
    KernelUpscalerCapabilities {
        modes: caps
            .modes
            .into_iter()
            .map(|desc| KernelUpscalerDescriptor {
                id: desc.id.to_string(),
                group_id: desc.group_id.to_string(),
                group_name: desc.group_name.to_string(),
                name: desc.name,
            })
            .collect(),
        supports_custom_network: caps.supports_custom_network,
        supports_post_process: caps.supports_post_process,
    }
}

fn engine_display_name(backend: LumaUpscalerBackendStatus, engine: Option<&'static str>) -> String {
    match engine {
        Some("metal4_tensor_ops") => return "Metal Tensor Ops".into(),
        Some("simdgroup_matrix") => return "Simdgroup Matrix".into(),
        Some("cooperative_matrix") => return "Cooperative Matrix".into(),
        Some("linalg_matrix") => return "D3D12 Linalg".into(),
        Some("metalfx_spatial") => return "MetalFX".into(),
        Some("vt_low_latency_super_resolution") => return "VideoToolbox".into(),
        Some("nvidia_rtx_video") => return "NVIDIA RTX Video".into(),
        Some("intel_vsr") => return "Intel VSR".into(),
        Some("fsr1" | "wgpu_fsr1_fused") => return "FSR 1.0".into(),
        Some("wgpu_f16") => return "wgpu FP16".into(),
        Some("wgpu_f32") => return "wgpu FP32".into(),
        Some("scalar" | "scalar_compute") => return "Scalar Compute".into(),
        _ => {}
    }
    match backend {
        LumaUpscalerBackendStatus::Off | LumaUpscalerBackendStatus::Inactive => String::new(),
        LumaUpscalerBackendStatus::Building => String::new(),
        LumaUpscalerBackendStatus::Scalar => "Scalar Compute".into(),
        LumaUpscalerBackendStatus::SimdgroupMatrix => "Simdgroup Matrix".into(),
        LumaUpscalerBackendStatus::CooperativeMatrix => "Cooperative Matrix".into(),
        LumaUpscalerBackendStatus::LinalgMatrix => "D3D12 Linalg".into(),
        LumaUpscalerBackendStatus::VideoProcessor => "Video Processor".into(),
        LumaUpscalerBackendStatus::VideoToolbox => "VideoToolbox".into(),
        LumaUpscalerBackendStatus::MetalFx => "MetalFX".into(),
        LumaUpscalerBackendStatus::TensorOps => "Metal Tensor Ops".into(),
    }
}

fn upscaler_status_from_presenter(presenter: &PresenterRuntime) -> KernelShaderStatus {
    let stats = presenter.renderer_runtime_stats();
    let (reason, engine) = presenter.upscaler_status_detail();
    let backend = stats.upscaler_backend;
    let active = !matches!(
        backend,
        LumaUpscalerBackendStatus::Off
            | LumaUpscalerBackendStatus::Inactive
            | LumaUpscalerBackendStatus::Building
    );
    let gpu_ms = (active && !stats.last_gpu_duration.is_zero())
        .then(|| stats.last_gpu_duration.as_secs_f64() * 1000.0);
    KernelShaderStatus {
        active,
        building: backend == LumaUpscalerBackendStatus::Building,
        inactive: stats.upscaler_mode.is_enabled()
            && backend == LumaUpscalerBackendStatus::Inactive,
        engine: engine_display_name(backend, engine),
        reason: reason.unwrap_or_default(),
        gpu_ms,
    }
}

fn filter_status_from_info(info: PostProcessRuntimeInfo) -> KernelShaderStatus {
    let active = info.status == PostProcessStatus::Active;
    let gpu_ms = (active && !info.last_gpu_duration.is_zero())
        .then(|| info.last_gpu_duration.as_secs_f64() * 1000.0);
    KernelShaderStatus {
        active,
        building: info.status == PostProcessStatus::Building,
        inactive: info.status == PostProcessStatus::Inactive,
        engine: info.name.unwrap_or_default(),
        reason: info.reason.unwrap_or_default(),
        gpu_ms,
    }
}

fn apply_upscaler_target(
    presenter: &mut PresenterRuntime,
    target: &UpscalerTarget,
) -> Result<(), PlayerError> {
    match target {
        UpscalerTarget::Off => {
            presenter.set_luma_upscaler(LumaUpscalerMode::Off);
            presenter.clear_custom_upscaler_model();
            Ok(())
        }
        UpscalerTarget::Builtin(label) => {
            presenter.clear_custom_upscaler_model();
            let mode = LumaUpscalerMode::from_label(label).unwrap_or(LumaUpscalerMode::Off);
            presenter.set_luma_upscaler(mode);
            Ok(())
        }
        UpscalerTarget::Custom { name, bytes, .. } => {
            presenter.load_custom_upscaler_model(name, bytes)?;
            presenter.set_luma_upscaler(LumaUpscalerMode::Custom);
            Ok(())
        }
    }
}

fn apply_filter_target(
    presenter: &mut PresenterRuntime,
    target: &FilterTarget,
) -> Result<(), PlayerError> {
    match target {
        FilterTarget::Off => {
            presenter.clear_post_process_shader();
            Ok(())
        }
        FilterTarget::Shader { name, bytes, .. } => presenter.load_post_process_shader(name, bytes),
    }
}

/// liberika's layout configuration for Erika's danmaku settings.
fn danmaku_layout(config: &DanmakuConfig) -> DanmakuLayoutConfig {
    DanmakuLayoutConfig {
        enabled: config.enabled,
        supersampling: config.supersampling,
        opacity: config.opacity.clamp(0.0, 1.0) as f32,
        font_size: config.font_size as f32,
        display_area: config.area.clamp(0.1, 1.0) as f32,
        scroll_duration_seconds: config.scroll_seconds as f32,
        merge_duplicates: config.merge,
        block_top: config.block_top,
        block_bottom: config.block_bottom,
        block_scroll: config.block_scroll,
        random_colors: config.random_colors,
        ..DanmakuLayoutConfig::default()
    }
}

fn micros(seconds: f64) -> i64 {
    (seconds * 1_000_000.0).round() as i64
}

struct View {
    token: String,
    player: String,
    surface: VideoSurface,
    _held: Option<Held>,
}

struct Session {
    presenter: PresenterRuntime,
    hardware_decode: bool,
    events: crossbeam_channel::Receiver<PlayerEvent>,
    /// The hub's source version of what is open.
    version: u64,
    loaded: bool,
    source: Option<String>,
    chapters: Vec<Chapter>,
    /// The view the presenter draws into.
    view: Option<String>,
    /// The swap chain the view's panel was given last.
    #[cfg(target_os = "windows")]
    chain: usize,
    /// Whether the currently attached view has had a decoded video frame
    /// rendered into its swap chain since attaching or loading.
    #[cfg(target_os = "windows")]
    view_ready: bool,
    /// Whether the currently attached view requests GPU blended snapshots
    /// (`CompositionDrawingSurface`) while translucent.
    #[cfg(target_os = "windows")]
    blended_mode: bool,
    /// Generation of the last blended GPU snapshot pushed to the view.
    #[cfg(target_os = "windows")]
    blended_gen: u64,
    /// Where the view takes the pictures liberika renders for it.
    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    sink: Option<Arc<dyn FrameSink>>,
    /// Video frames decoded when the presenter rendered last, and the
    /// display frames since a new one or a message.
    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    decoded: u64,
    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    unchanged: u32,
    volume: f64,
    muted: bool,
    buffering: bool,
    error: Option<String>,
    tracks: Vec<TrackInfo>,
    selection: TrackSelection,
    /// Frames rendered when the media opened.
    rendered_at_open: u64,
    /// The picture captured last.
    still: Option<PathBuf>,
    /// The comments the user sent while this media played, and the track
    /// that shows them.
    own_danmaku: Vec<DanmakuItem>,
    own_track: Option<u64>,
    reported: Option<(Phase, Instant)>,
    audio_ticked: Instant,
}

impl Session {
    fn new(hardware_decode: bool) -> Result<Self, CommandError> {
        let mut config = PresenterConfig::default();
        // This thread draws, not the interface's: it can wait out the GPU
        // work of a hardware decoder's seek preroll before a frame changes.
        config.renderer.compositor_handoff_timeout = Duration::from_secs(2);
        if !hardware_decode {
            config.player.playback.video_decode =
                liberika::playback::VideoDecodePreference::Software;
        }
        let presenter = PresenterRuntime::new(config)
            .map_err(|error| CommandError::new("kernel_failed", error_message(&error)))?;
        let events = presenter.player().subscribe();
        Ok(Self {
            presenter,
            hardware_decode,
            events,
            version: 0,
            loaded: false,
            source: None,
            chapters: Vec::new(),
            view: None,
            #[cfg(target_os = "windows")]
            chain: 0,
            #[cfg(target_os = "windows")]
            view_ready: false,
            #[cfg(target_os = "windows")]
            blended_mode: false,
            #[cfg(target_os = "windows")]
            blended_gen: 0,
            #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
            sink: None,
            #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
            decoded: 0,
            #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
            unchanged: 0,
            volume: 1.0,
            muted: false,
            buffering: false,
            error: None,
            tracks: Vec::new(),
            selection: TrackSelection::default(),
            rendered_at_open: 0,
            still: None,
            own_danmaku: Vec::new(),
            own_track: None,
            reported: None,
            audio_ticked: Instant::now(),
        })
    }

    /// Playing with no view to draw in: only the audio moves the clock.
    fn needs_audio_ticks(&self) -> bool {
        self.loaded && self.view.is_none() && self.presenter.is_playing()
    }

    fn apply_volume(&mut self) {
        let volume = if self.muted { 0.0 } else { self.volume };
        self.presenter.set_volume(volume);
    }

    fn drain_events(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                PlayerEvent::TracksChanged(tracks) => self.tracks = tracks,
                PlayerEvent::TrackSelectionChanged(selection) => self.selection = selection,
                PlayerEvent::BufferingChanged(buffering) => self.buffering = buffering,
                PlayerEvent::Error(error) => self.error = Some(error_message(&error).into()),
                _ => {}
            }
        }
    }

    fn observation(&self) -> Observation {
        let player = self.presenter.player();
        let state = player.state();
        let duration = self.presenter.duration();
        let phase = if self.error.is_some() || state == PlayerState::Error {
            Phase::Failed
        } else if !self.loaded {
            if state == PlayerState::Opening {
                Phase::Loading
            } else {
                Phase::Idle
            }
        } else {
            match state {
                PlayerState::Opening => Phase::Loading,
                PlayerState::Ready => Phase::Ready,
                PlayerState::Playing if self.buffering => Phase::Buffering,
                PlayerState::Playing => Phase::Playing,
                PlayerState::Paused => Phase::Paused,
                PlayerState::Stopped if player.is_stopped_at_end() => Phase::Ended,
                PlayerState::Stopped => Phase::Paused,
                PlayerState::Idle | PlayerState::Closed => Phase::Idle,
                PlayerState::Error => Phase::Failed,
            }
        };
        Observation {
            phase,
            position_ms: self.presenter.media_time().as_millis() as i64,
            duration_ms: duration.map(|duration| duration.as_millis() as i64),
            seekable: self.loaded && duration.is_some(),
            volume: self.volume,
            muted: self.muted,
            error: self.error.clone(),
        }
    }

    fn playback(&self, observation: &Observation) -> Playback {
        let tracks = |kind: TrackKind| -> Vec<Track> {
            self.tracks
                .iter()
                .filter(|track| track.kind == kind)
                .enumerate()
                .map(|(index, track)| Track {
                    id: track.id,
                    name: track_name(track, index),
                })
                .collect()
        };
        let video = self
            .tracks
            .iter()
            .find(|track| track.kind == TrackKind::Video && Some(track.id) == self.selection.video)
            .or_else(|| {
                self.tracks
                    .iter()
                    .find(|track| track.kind == TrackKind::Video)
            })
            .map(|track| {
                let codec = track.codec.as_deref().unwrap_or_default().to_uppercase();
                match (codec.is_empty(), track.height) {
                    (false, 0) => codec,
                    (false, height) => format!("{codec} · {height}p"),
                    (true, height) => format!("{height}p"),
                }
            })
            .unwrap_or_default();
        Playback {
            source: self.source.clone(),
            loaded: self.loaded && observation.phase != Phase::Failed,
            playing: matches!(observation.phase, Phase::Playing | Phase::Buffering),
            ended: observation.phase == Phase::Ended,
            picture: self.presenter.stats().rendered_video_frames > self.rendered_at_open,
            position: observation.position_ms as f64 / 1000.0,
            duration: observation
                .duration_ms
                .map(|duration| duration as f64 / 1000.0),
            chapters: self.chapters.clone(),
            audio_tracks: tracks(TrackKind::Audio),
            subtitle_tracks: tracks(TrackKind::Subtitle),
            audio_track: self.selection.audio,
            subtitle_track: self.selection.subtitle,
            video,
            capabilities: Some(convert_capabilities(self.presenter.supported_upscalers())),
            upscaler_status: upscaler_status_from_presenter(&self.presenter),
            filter_status: filter_status_from_info(self.presenter.post_process_status()),
            still: self.still.clone(),
            error: observation.error.clone(),
        }
    }

    /// Show `text` as the user's comment now, in `rgb`: a moment ahead of
    /// the picture, before the danmaku delay moves it, on a track of the
    /// user's own comments, which liberika frames.
    fn send_danmaku(&mut self, text: String, rgb: u32, delay: f64) {
        let at = self.presenter.media_time().as_secs_f64() + 0.2 - delay;
        self.own_danmaku.push(DanmakuItem {
            id: self.own_danmaku.len() as u64 + 1,
            pts: Duration::from_secs_f64(at.max(0.0)),
            text,
            mode: DanmakuMode::Scroll,
            font_size: 25.0,
            color: DanmakuColor::rgb_u8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8),
            opacity: 1.0,
            is_self: true,
            special: None,
        });
        let Ok(timeline) = DanmakuTimeline::new(self.own_danmaku.clone()) else {
            return;
        };
        if let Some(track) = self.own_track.take() {
            self.presenter.remove_danmaku_track(track);
        }
        self.own_track =
            Some(
                self.presenter
                    .add_danmaku_track(timeline, "own", DanmakuTrackSource::Manual, 0),
            );
    }

    /// Save the picture with its subtitles, `width` wide or as wide as the
    /// video, as a PNG at `path`.
    fn capture(&mut self, path: &Path, width: Option<u32>) -> Result<(), String> {
        let (video_width, video_height) = self
            .tracks
            .iter()
            .find(|track| track.kind == TrackKind::Video && track.width > 0 && track.height > 0)
            .map(|track| (track.width, track.height))
            .unwrap_or((1920, 1080));
        let width = width.unwrap_or(video_width).clamp(1, 7680);
        let height = ((u64::from(width) * u64::from(video_height)) / u64::from(video_width))
            .clamp(1, 7680) as u32;
        let rgba = self
            .presenter
            .capture_frame_rgba(width, height)
            .map_err(|error| error_message(&error).to_owned())?
            .ok_or("no picture yet")?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
        }
        let partial = path.with_extension("partial");
        let file = std::fs::File::create(&partial).map_err(|error| error.to_string())?;
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .and_then(|mut writer| writer.write_image_data(&rgba))
            .map_err(|error| error.to_string())?;
        std::fs::rename(&partial, path).map_err(|error| error.to_string())?;
        self.still = Some(path.to_path_buf());
        Ok(())
    }
}

/// A track as the file names it: its title, else its language, with its
/// codec, such as `简体中文 · ASS` or `JPN · OPUS`.
fn track_name(track: &TrackInfo, index: usize) -> String {
    let name = track
        .title
        .clone()
        .filter(|title| !title.trim().is_empty())
        .or_else(|| {
            track
                .language
                .clone()
                .filter(|language| !language.is_empty() && language != "und")
                .map(|language| language.to_uppercase())
        })
        .unwrap_or_else(|| format!("#{}", index + 1));
    match track.codec.as_deref() {
        Some(codec) if !codec.is_empty() => format!("{name} · {}", codec.to_uppercase()),
        _ => name,
    }
}

/// The kernel's free-form diagnostics can contain private stream URLs, headers
/// or server responses. Project only the typed category across the adapter
/// boundary, for synchronous replies, async events and logs alike. An exhaustive
/// match makes a new kernel error kind require an explicit disclosure decision.
fn error_message(error: &PlayerError) -> &'static str {
    match error {
        PlayerError::Closed => "播放内核已关闭",
        PlayerError::InvalidStateTransition { .. } => "当前播放状态不允许此操作",
        PlayerError::Renderer(_) => "画面渲染失败",
        PlayerError::RendererBackpressure(_) => "画面输出暂时繁忙",
        PlayerError::Source(_) => "无法读取媒体来源",
        PlayerError::Playback(_) => "媒体播放失败",
    }
}

fn failed(error: PlayerError) -> CommandError {
    CommandError::new("media_error", error_message(&error))
}

fn platform_surface(surface: &VideoSurface) -> Result<PlatformSurface, CommandError> {
    let size = surface.size;
    match surface.handle {
        #[cfg(any(target_os = "macos", target_os = "ios", target_os = "tvos"))]
        SurfaceHandle::MetalLayer(layer) => Ok(PlatformSurface::Metal(MetalSurfaceHandle::new(
            layer,
            size.width,
            size.height,
            size.scale,
        ))),
        #[cfg(target_os = "android")]
        SurfaceHandle::NativeWindow(window) => Ok(PlatformSurface::Wgpu(WgpuSurfaceHandle::new(
            WgpuSurfaceKind::AndroidNativeWindow,
            window,
            0,
            size.width,
            size.height,
            size.scale,
        ))),
        // Direct3D 11 draws into a swap chain of its own, which `present`
        // gives the panel.
        #[cfg(target_os = "windows")]
        SurfaceHandle::SwapChainPanel(_) => Ok(PlatformSurface::Wgpu(
            WgpuSurfaceHandle::new(
                WgpuSurfaceKind::WindowsHwnd,
                0,
                0,
                size.width,
                size.height,
                size.scale,
            )
            .with_output_capabilities(SurfaceOutputCapabilities {
                direct_composition: true,
                ..SurfaceOutputCapabilities::default()
            }),
        )),
        // liberika renders pictures of the view's size, which `deliver`
        // hands the view.
        #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
        SurfaceHandle::FrameSink(_) => {
            Ok(PlatformSurface::FlutterTexture(FlutterTextureHandle::new(
                FlutterTextureKind::LinuxTextureRegistrar,
                0,
                size.width,
                size.height,
                size.scale,
            )))
        }
        other => Err(CommandError::new(
            "unsupported_surface",
            format!("liberika cannot draw into {:?}", other.kind()),
        )),
    }
}

/// Give the panel of `session`'s view the swap chain liberika draws into,
/// when it made a new one.
#[cfg(target_os = "windows")]
fn present(session: &mut Session, views: &[View]) {
    let chain = session
        .presenter
        .composition_swapchain_ptr()
        .map_or(0, |chain| chain as usize);
    if chain == session.chain {
        return;
    }
    let Some(view) = session
        .view
        .as_deref()
        .and_then(|token| views.iter().find(|view| view.token == token))
    else {
        return;
    };
    // SAFETY: the view keeps its panel alive until `detach_surface`
    // returns, which waits for this thread.
    let result = unsafe { set_swap_chain(view.surface.handle, chain) };
    if result >= 0 {
        session.chain = chain;
    } else {
        eprintln!("liberika: the panel does not take the swap chain: {result:#x}");
    }
}

/// Take the swap chain and any blended snapshot back from the panel of
/// `session`'s view, which stays but no longer shows the player.
#[cfg(target_os = "windows")]
fn withdraw(session: &mut Session, views: &[View]) {
    let had_chain = std::mem::take(&mut session.chain) != 0;
    let had_blended = std::mem::take(&mut session.blended_gen) != 0;
    if !had_chain && !had_blended {
        return;
    }
    if let Some(view) = session
        .view
        .as_deref()
        .and_then(|token| views.iter().find(|view| view.token == token))
    {
        // SAFETY: as in `present`.
        if had_chain {
            unsafe { set_swap_chain(view.surface.handle, 0) };
        }
        if had_blended {
            unsafe { present_blended_texture(view.surface.handle, std::ptr::null_mut()) };
        }
    }
}

/// Sync whether `session`'s attached view currently needs alpha-blended GPU
/// snapshots (for `CompositionDrawingSurface` while `0 < Opacity < 1`).
#[cfg(target_os = "windows")]
fn sync_blended_mode(session: &mut Session, views: &[View]) {
    let want = session
        .view
        .as_deref()
        .and_then(|token| views.iter().find(|view| view.token == token))
        .is_some_and(|view| unsafe { get_needs_blended_frame(view.surface.handle) });
    if want != session.blended_mode {
        session.blended_mode = want;
        session.presenter.set_composition_blended(want);
        if !want {
            session.blended_gen = 0;
        }
    }
}

/// Push the latest GPU blended snapshot to the view's `IBernCompositionVideoTarget`
/// while translucent composition is active.
#[cfg(target_os = "windows")]
fn present_blended(session: &mut Session, views: &[View]) {
    if !session.blended_mode {
        return;
    }
    let Some((texture, generation)) = session.presenter.composition_blended_texture() else {
        return;
    };
    if generation == session.blended_gen {
        return;
    }
    let Some(view) = session
        .view
        .as_deref()
        .and_then(|token| views.iter().find(|view| view.token == token))
    else {
        return;
    };
    let result = unsafe { present_blended_texture(view.surface.handle, texture) };
    if result >= 0 {
        session.blended_gen = generation;
    } else {
        eprintln!("liberika: the panel does not take the blended texture: {result:#x}");
    }
}

/// Hand the view of `session` the picture liberika rendered for it, if it
/// rendered one this frame.
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
fn deliver(session: &mut Session) {
    let Some(picture) = session.presenter.take_flutter_frame() else {
        return;
    };
    if let Some(sink) = &session.sink {
        sink.present(VideoFrame {
            width: picture.width,
            height: picture.height,
            pixels: picture.rgba,
        });
    }
}

/// `ISwapChainPanelNative::SetSwapChain`, the method after `IUnknown`'s.
#[cfg(target_os = "windows")]
unsafe fn set_swap_chain(handle: SurfaceHandle, chain: usize) -> i32 {
    type SetSwapChain =
        unsafe extern "system" fn(*mut std::ffi::c_void, *mut std::ffi::c_void) -> i32;
    let SurfaceHandle::SwapChainPanel(panel) = handle else {
        return 0;
    };
    let panel = panel as *mut std::ffi::c_void;
    unsafe {
        let methods = *(panel as *const *const SetSwapChain);
        (*methods.add(3))(panel, chain as *mut std::ffi::c_void)
    }
}

#[cfg(target_os = "windows")]
#[repr(C)]
struct ComGuid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

/// `IBernCompositionVideoTarget` (`B3F4C1E2-8A7D-4C5E-9F1B-2E4D6A8C0F31`).
#[cfg(target_os = "windows")]
const IID_BERN_COMPOSITION_VIDEO_TARGET: ComGuid = ComGuid {
    data1: 0xB3F4_C1E2,
    data2: 0x8A7D,
    data3: 0x4C5E,
    data4: [0x9F, 0x1B, 0x2E, 0x4D, 0x6A, 0x8C, 0x0F, 0x31],
};

#[cfg(target_os = "windows")]
struct ComPtr(*mut std::ffi::c_void);

#[cfg(target_os = "windows")]
impl Drop for ComPtr {
    fn drop(&mut self) {
        type ReleaseFn = unsafe extern "system" fn(*mut std::ffi::c_void) -> u32;
        if !self.0.is_null() {
            unsafe {
                let vtbl = *(self.0 as *const *const ReleaseFn);
                (*vtbl.add(2))(self.0);
            }
        }
    }
}

#[cfg(target_os = "windows")]
unsafe fn query_composition_video_target(handle: SurfaceHandle) -> Option<ComPtr> {
    type QueryInterfaceFn = unsafe extern "system" fn(
        *mut std::ffi::c_void,
        *const ComGuid,
        *mut *mut std::ffi::c_void,
    ) -> i32;
    let SurfaceHandle::SwapChainPanel(panel) = handle else {
        return None;
    };
    let panel = panel as *mut std::ffi::c_void;
    if panel.is_null() {
        return None;
    }
    let mut target = std::ptr::null_mut();
    let hr = unsafe {
        let vtbl = *(panel as *const *const QueryInterfaceFn);
        (*vtbl.add(0))(panel, &IID_BERN_COMPOSITION_VIDEO_TARGET, &mut target)
    };
    if hr >= 0 && !target.is_null() {
        Some(ComPtr(target))
    } else {
        None
    }
}

#[cfg(target_os = "windows")]
unsafe fn get_needs_blended_frame(handle: SurfaceHandle) -> bool {
    type GetNeedsFn = unsafe extern "system" fn(*mut std::ffi::c_void, *mut i32) -> i32;
    let Some(target) = (unsafe { query_composition_video_target(handle) }) else {
        return false;
    };
    let mut needed: i32 = 0;
    let hr = unsafe {
        let vtbl = *(target.0 as *const *const GetNeedsFn);
        (*vtbl.add(3))(target.0, &mut needed)
    };
    hr >= 0 && needed != 0
}

#[cfg(target_os = "windows")]
unsafe fn present_blended_texture(handle: SurfaceHandle, texture: *mut std::ffi::c_void) -> i32 {
    type PresentBlendedFn =
        unsafe extern "system" fn(*mut std::ffi::c_void, *mut std::ffi::c_void) -> i32;
    let Some(target) = (unsafe { query_composition_video_target(handle) }) else {
        return 0;
    };
    unsafe {
        let vtbl = *(target.0 as *const *const PresentBlendedFn);
        (*vtbl.add(4))(target.0, texture)
    }
}

struct Worker {
    receiver: Receiver<Message>,
    hub: Hub,
    playback: Arc<Mutex<Playback>>,
    capabilities: Arc<Mutex<Option<KernelUpscalerCapabilities>>>,
    results: Arc<Mutex<Vec<OperationResult>>>,
    frames: Arc<Frames>,
    players: HashMap<String, Session>,
    /// Attached views, in the order they attached: a player shows in the
    /// last of its views.
    views: Vec<View>,
    settings: Settings,
}

impl Worker {
    fn run(&mut self) {
        loop {
            let wait = if self.players.values().any(Session::needs_audio_ticks) {
                AUDIO_EVERY
            } else {
                Duration::from_millis(250)
            };
            match self.receiver.recv_timeout(wait) {
                Ok(Message::Detached) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(message) => self.handle(message),
                Err(RecvTimeoutError::Timeout) => {}
            }
            self.pump_audio();
            self.report(false);
        }
        for (_, mut session) in self.players.drain() {
            let _ = session.presenter.close();
        }
    }

    fn hub(&self) -> Option<Arc<dyn KernelHub>> {
        self.hub.lock().expect("hub lock").clone()
    }

    fn handle(&mut self, message: Message) {
        // Any message may change a picture.
        #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
        if !matches!(message, Message::Frame) {
            for session in self.players.values_mut() {
                session.unchanged = 0;
            }
        }
        match message {
            Message::Request(request, opening) => {
                let result = self.perform(&request, opening);
                if let Err(error) = &result {
                    eprintln!("liberika: request failed: {}", error.code);
                }
                if let Some(hub) = self.hub() {
                    hub.complete(request.request, result);
                }
                self.report(true);
            }
            Message::Attach {
                view,
                player,
                surface,
                held,
            } => {
                self.views.retain(|existing| existing.token != view);
                self.views.push(View {
                    token: view,
                    player: player.clone(),
                    surface,
                    _held: held,
                });
                if let Err(error) = self.show(&player) {
                    eprintln!("liberika: cannot show `{player}`: {}", error.message);
                }
            }
            Message::Resize { view, size } => {
                if let Some(existing) = self
                    .views
                    .iter_mut()
                    .find(|existing| existing.token == view)
                {
                    existing.surface.size = size;
                }
                for session in self.players.values_mut() {
                    if session.view.as_deref() == Some(&view) {
                        let _ =
                            session
                                .presenter
                                .resize_surface(size.width, size.height, size.scale);
                    }
                }
            }
            Message::Detach { view, done } => {
                // Kept to the end of this arm: its surface outlives the
                // presenter's use of it.
                let removed = self
                    .views
                    .iter()
                    .position(|existing| existing.token == view)
                    .map(|index| self.views.remove(index));
                if let Some(removed) = &removed
                    && let Some(session) = self.players.get_mut(&removed.player)
                    && session.view.as_deref() == Some(&view)
                {
                    let _ = session.presenter.detach_surface();
                    session.view = None;
                    #[cfg(target_os = "windows")]
                    {
                        session.chain = 0;
                        session.view_ready = false;
                        session.blended_gen = 0;
                        if session.blended_mode {
                            session.blended_mode = false;
                            session.presenter.set_composition_blended(false);
                        }
                    }
                    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
                    {
                        session.sink = None;
                    }
                    // An earlier view of the player shows it again.
                    let _ = self.show(&removed.player);
                }
                let _ = done.send(());
            }
            Message::Frame => self.frame(),
            Message::Set(setting) => self.set(setting),
            Message::Close => {
                if let Some(mut session) = self.players.remove(PLAYER) {
                    #[cfg(target_os = "windows")]
                    withdraw(&mut session, &self.views);
                    let _ = session.presenter.close();
                    if let Some(hub) = self.hub() {
                        hub.observe(PLAYER, session.version, Observation::idle());
                    }
                }
                *self.playback.lock().expect("playback lock") = Playback::default();
            }
            Message::Detached => {}
        }
    }

    /// The session of `player`, created on first use and drawing into the
    /// last view attached for it.
    fn session(&mut self, player: &str) -> Result<&mut Session, CommandError> {
        if !self.players.contains_key(player) {
            self.players.insert(
                player.to_string(),
                Session::new(self.settings.hardware_decode.unwrap_or(true))?,
            );
            self.show(player)?;
        }
        Ok(self.players.get_mut(player).expect("session exists"))
    }

    /// Draw `player` into its last attached view, if it is not already.
    fn show(&mut self, player: &str) -> Result<(), CommandError> {
        let Some(view) = self.views.iter().rev().find(|view| view.player == player) else {
            return Ok(());
        };
        let Some(session) = self.players.get_mut(player) else {
            return Ok(());
        };
        if session.view.as_deref() == Some(&view.token) {
            return Ok(());
        }
        if session.view.is_some() {
            #[cfg(target_os = "windows")]
            withdraw(session, &self.views);
            let _ = session.presenter.detach_surface();
        }
        session.view = None;
        #[cfg(target_os = "windows")]
        {
            session.view_ready = false;
            session.blended_gen = 0;
        }
        #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
        {
            session.sink = None;
        }
        session
            .presenter
            .attach_surface(platform_surface(&view.surface)?)
            .map_err(failed)?;
        session.view = Some(view.token.clone());
        #[cfg(target_os = "windows")]
        sync_blended_mode(session, &self.views);
        #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
        {
            session.sink = bern_kernel::frame_sink(view.surface.handle);
        }
        Ok(())
    }

    fn perform(
        &mut self,
        request: &ExecRequest,
        opening: Option<Opening>,
    ) -> Result<(), CommandError> {
        match &request.op {
            ExecOp::Load { url } => {
                let (start, headers) = opening.map(|o| (o.start, o.headers)).unwrap_or_default();
                let hardware = self.settings.hardware_decode.unwrap_or(true);
                if self
                    .players
                    .get(&request.player)
                    .is_some_and(|s| s.hardware_decode != hardware)
                {
                    let replacement = Session::new(hardware)?;
                    if let Some(mut old) = self.players.remove(&request.player) {
                        let _ = old.presenter.detach_surface();
                    }
                    self.players.insert(request.player.clone(), replacement);
                    self.show(&request.player)?;
                }
                let _ = self.session(&request.player)?;
                let session = self
                    .players
                    .get_mut(&request.player)
                    .expect("session exists");
                #[cfg(target_os = "windows")]
                {
                    withdraw(session, &self.views);
                    session.view_ready = false;
                }
                session.version = request.source_version;
                session.loaded = false;
                session.source = Some(url.clone());
                session.chapters.clear();
                session.error = None;
                session.buffering = false;
                session.tracks.clear();
                session.selection = TrackSelection::default();
                session.reported = None;
                session.still = None;
                session.own_danmaku.clear();
                session.own_track = None;
                session.presenter.clear_danmaku();
                session.rendered_at_open = session.presenter.stats().rendered_video_frames;
                let media = MediaRequest {
                    http_headers: headers,
                    ..MediaRequest::new(url.clone())
                };
                if let Err(error) = session.presenter.open(media) {
                    let message = error_message(&error);
                    session.error = Some(message.into());
                    return Err(CommandError::new("load_failed", message));
                }
                session.loaded = true;
                session.tracks = session.presenter.tracks();
                session.chapters = session
                    .presenter
                    .player()
                    .chapters()
                    .into_iter()
                    .map(|chapter| Chapter {
                        title: chapter.title,
                        start: chapter.start.as_secs_f64(),
                        end: chapter.end.map(|end| end.as_secs_f64()),
                    })
                    .collect();
                session.selection = session.presenter.track_selection();
                session.apply_volume();
                if request.player == PLAYER {
                    self.apply_settings();
                    if start > 0.0 {
                        let session = self.players.get_mut(PLAYER).expect("session exists");
                        let _ = session.presenter.seek(Duration::from_secs_f64(start));
                    }
                }
                Ok(())
            }
            ExecOp::Unload => {
                if let Some(session) = self.players.get_mut(&request.player) {
                    #[cfg(target_os = "windows")]
                    {
                        withdraw(session, &self.views);
                        session.view_ready = false;
                    }
                    session.version = request.source_version;
                    session.loaded = false;
                    session.presenter.stop().map_err(failed)?;
                }
                Ok(())
            }
            ExecOp::Release => {
                if let Some(mut session) = self.players.remove(&request.player) {
                    let _ = session.presenter.close();
                }
                Ok(())
            }
            op => {
                let session = self
                    .players
                    .get_mut(&request.player)
                    .ok_or_else(|| CommandError::new("no_source", "nothing is open"))?;
                if session.version != request.source_version {
                    return Err(CommandError::new(
                        "stale_source",
                        "a newer source is loaded",
                    ));
                }
                match op {
                    ExecOp::Play => {
                        if session.presenter.player().is_stopped_at_end() {
                            session.presenter.seek(Duration::ZERO).map_err(failed)?;
                        }
                        session.presenter.play().map_err(failed)
                    }
                    ExecOp::Pause => session.presenter.pause().map_err(failed),
                    ExecOp::Seek { position_ms } => session
                        .presenter
                        .seek(Duration::from_millis((*position_ms).max(0) as u64))
                        .map_err(failed),
                    ExecOp::SetVolume { volume } => {
                        session.volume = volume.clamp(0.0, 1.0);
                        session.apply_volume();
                        Ok(())
                    }
                    ExecOp::SetMuted { muted } => {
                        session.muted = *muted;
                        session.apply_volume();
                        Ok(())
                    }
                    ExecOp::Load { .. } | ExecOp::Unload | ExecOp::Release => unreachable!(),
                }
            }
        }
    }

    /// Erika's settings, on the media open in its player.
    fn apply_settings(&mut self) {
        let Some(session) = self.players.get_mut(PLAYER) else {
            return;
        };
        if let Some(rate) = self.settings.rate {
            let _ = session.presenter.set_playback_rate(rate);
        }
        if let Some(scale) = self.settings.subtitle_scale {
            session.presenter.set_subtitle_scale(scale);
        }
        let _ = apply_upscaler_target(&mut session.presenter, &self.settings.upscaler);
        let _ = apply_filter_target(&mut session.presenter, &self.settings.filter);
        session
            .presenter
            .set_subtitle_supersampling(self.settings.subtitle_supersampling);
        if let Some(danmaku) = &self.settings.danmaku {
            session
                .presenter
                .set_danmaku_config(danmaku_layout(danmaku));
            session
                .presenter
                .set_danmaku_global_offset(micros(danmaku.delay));
        }
    }

    fn set(&mut self, setting: Setting) {
        let visual_setting = matches!(&setting, Setting::Danmaku(_));
        match setting {
            Setting::Rate(rate) => self.settings.rate = Some(rate),
            Setting::HardwareDecode(enabled) => self.settings.hardware_decode = Some(enabled),
            Setting::SubtitleScale(scale) => self.settings.subtitle_scale = Some(scale),
            Setting::SubtitleSupersampling(enabled) => {
                self.settings.subtitle_supersampling = enabled
            }
            Setting::Upscaler(ref target) => self.settings.upscaler = target.clone(),
            Setting::Filter(ref target) => self.settings.filter = target.clone(),
            Setting::Danmaku(ref config) => self.settings.danmaku = Some(config.clone()),
            Setting::AudioTrack(_)
            | Setting::SubtitleTrack(_)
            | Setting::AddSubtitle(_)
            | Setting::Capture(..)
            | Setting::AddDanmaku(..)
            | Setting::SendDanmaku(..) => {}
        }
        let delay = self
            .settings
            .danmaku
            .as_ref()
            .map_or(0.0, |danmaku| danmaku.delay);
        let Some(session) = self
            .players
            .get_mut(PLAYER)
            .filter(|session| session.loaded)
        else {
            let operation = match setting {
                Setting::Capture(path, None, _) => Some(Operation::Screenshot(path)),
                Setting::AddSubtitle(url) => Some(Operation::Subtitle(url)),
                _ => None,
            };
            if let Some(operation) = operation {
                self.results.lock().unwrap().push(OperationResult {
                    source: None,
                    operation,
                    result: Err("视频尚未加载完成".into()),
                });
            }
            return;
        };
        let result = match setting {
            Setting::HardwareDecode(_) => Ok(()),
            Setting::Rate(rate) => session.presenter.set_playback_rate(rate),
            Setting::SubtitleScale(scale) => {
                session.presenter.set_subtitle_scale(scale);
                Ok(())
            }
            Setting::Upscaler(target) => {
                #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
                {
                    session.unchanged = 0;
                }
                apply_upscaler_target(&mut session.presenter, &target)
            }
            Setting::Filter(target) => {
                #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
                {
                    session.unchanged = 0;
                }
                apply_filter_target(&mut session.presenter, &target)
            }
            Setting::SubtitleSupersampling(enabled) => {
                session.presenter.set_subtitle_supersampling(enabled);
                Ok(())
            }
            Setting::AudioTrack(id) => session.presenter.select_audio_track(Some(id)),
            Setting::SubtitleTrack(id) => session.presenter.select_subtitle_track(id),
            Setting::AddSubtitle(url) => {
                let result = session
                    .presenter
                    .add_external_subtitle(url.clone())
                    .and_then(|track| session.presenter.select_subtitle_track(Some(track.id)))
                    .map_err(|error| error_message(&error).to_owned());
                self.results.lock().unwrap().push(OperationResult {
                    source: session.source.clone(),
                    operation: Operation::Subtitle(url),
                    result,
                });
                Ok(())
            }
            Setting::Capture(path, width, done) => {
                let result = session.capture(&path, width);
                let ok = result.is_ok();
                if width.is_none() {
                    self.results.lock().unwrap().push(OperationResult {
                        source: session.source.clone(),
                        operation: Operation::Screenshot(path),
                        result,
                    });
                }
                if let Some(done) = done {
                    let _ = done.send(ok);
                }
                Ok(())
            }
            Setting::Danmaku(config) => {
                session
                    .presenter
                    .set_danmaku_config(danmaku_layout(&config));
                session
                    .presenter
                    .set_danmaku_global_offset(micros(config.delay));
                Ok(())
            }
            Setting::AddDanmaku(name, timeline) => {
                for track in session
                    .presenter
                    .danmaku_tracks()
                    .into_iter()
                    .filter(|track| track.name == name)
                {
                    session.presenter.remove_danmaku_track(track.id);
                }
                let source = DanmakuTrackSource::File(PathBuf::from(&name));
                session
                    .presenter
                    .add_danmaku_track(timeline, name, source, 0);
                Ok(())
            }
            Setting::SendDanmaku(text, rgb) => {
                session.send_danmaku(text, rgb, delay);
                Ok(())
            }
        };
        if let Err(error) = result {
            self.results.lock().unwrap().push(OperationResult {
                source: session.source.clone(),
                operation: Operation::Setting,
                result: Err(error_message(&error).into()),
            });
        }
        // Visual settings do not change the player's tracks or observation.
        // A live slider must not query the media worker and publish a full
        // player snapshot for each pointer update.
        if !visual_setting {
            session.tracks = session.presenter.tracks();
            session.selection = session.presenter.track_selection();
            self.report(true);
        }
    }

    /// Draw the frame each view's display prepares, in the player it shows.
    fn frame(&mut self) {
        self.frames.pending.store(false, Ordering::Release);
        let latest = std::mem::take(&mut *self.frames.latest.lock().expect("frames lock"));
        for (view, (timing, fired)) in latest {
            let Some(session) = self
                .players
                .values_mut()
                .find(|session| session.view.as_deref() == Some(&view))
            else {
                continue;
            };
            if !session.loaded {
                continue;
            }
            // The display's target instant, on this thread's clock.
            let delay = (timing.target - timing.now).clamp(-0.25, 0.25);
            let at = if delay >= 0.0 {
                fired + Duration::from_secs_f64(delay)
            } else {
                fired
                    .checked_sub(Duration::from_secs_f64(-delay))
                    .unwrap_or(fired)
            };
            #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
            if !session.presenter.is_playing() && session.unchanged >= SETTLED_AFTER {
                continue;
            }
            #[cfg(target_os = "windows")]
            sync_blended_mode(session, &self.views);
            #[cfg(target_os = "windows")]
            let before_frames = session.presenter.stats().rendered_video_frames;
            match session.presenter.render_tick_at(timing.target, at) {
                #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
                Ok(stats) => {
                    if stats.decoded_video_frames == session.decoded {
                        session.unchanged = session.unchanged.saturating_add(1);
                    } else {
                        session.decoded = stats.decoded_video_frames;
                        session.unchanged = 0;
                    }
                }
                #[cfg(target_os = "windows")]
                Ok(stats) => {
                    if stats.rendered_video_frames > before_frames {
                        session.view_ready = true;
                    }
                }
                #[cfg(not(any(
                    target_os = "windows",
                    all(target_os = "linux", not(target_env = "ohos"))
                )))]
                Ok(_) => {}
                Err(error) => eprintln!("liberika: frame failed: {}", error_message(&error)),
            }
            #[cfg(target_os = "windows")]
            if session.view_ready {
                present(session, &self.views);
                present_blended(session, &self.views);
            }
            #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
            deliver(session);
        }
        self.report(false);
    }

    /// Keep the audio and the clock going for players no view shows.
    fn pump_audio(&mut self) {
        for session in self.players.values_mut() {
            if session.needs_audio_ticks() && session.audio_ticked.elapsed() >= AUDIO_EVERY {
                session.audio_ticked = Instant::now();
                let _ = session.presenter.audio_only_tick();
            }
        }
    }

    /// Tell the hub, and the engine for Erika's player, what each player
    /// does: at once when `now` or the phase changed, else every
    /// `REPORT_EVERY`.
    fn report(&mut self, now: bool) {
        let hub = self.hub();
        for (id, session) in self.players.iter_mut() {
            session.drain_events();
            let observation = session.observation();
            let due = now
                || match session.reported {
                    Some((phase, at)) => phase != observation.phase || at.elapsed() >= REPORT_EVERY,
                    None => true,
                };
            if !due {
                continue;
            }
            session.reported = Some((observation.phase, Instant::now()));
            if id == PLAYER {
                let snap = session.playback(&observation);
                if let Some(caps) = &snap.capabilities {
                    *self.capabilities.lock().expect("capabilities lock") = Some(caps.clone());
                }
                *self.playback.lock().expect("playback lock") = snap;
            }
            if let Some(hub) = &hub {
                hub.observe(id, session.version, observation);
            }
        }
    }
}
