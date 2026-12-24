//! Browser adapter: no frame buffers cross the WASM or WebUI boundary.
//! Commands are copied by the JS extension before being deferred; snapshots
//! contain only playback metadata. liberika's worker owns all decoding/rendering.
use super::{
    Chapter, DanmakuConfig, FilterTarget, Kernel, KernelDanmakuTrack, KernelShaderStatus,
    KernelUpscalerCapabilities, KernelUpscalerDescriptor, Playback, PlaybackEngineConfig,
    SubtitleStylePayload, Track, UpscalerTarget,
};
use erika_protocol::erika::{DecodeBackend, RendererBackend};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

const MAX_FONT_BYTES: usize = 32 * 1024 * 1024;
const EXTERNAL_SUBTITLE_ID_BASE: i64 = 1_000_000;
const SUBTITLE_DELAY_LIMIT_SECONDS: f64 = 600.0;

#[cfg(target_arch = "wasm32")]
#[link(wasm_import_module = "erika_web")]
unsafe extern "C" {
    fn ready() -> i32;
    fn request(ptr: *const u8, len: usize);
    fn snapshot(out: *mut u8, capacity: usize) -> usize;
    fn result(out: *mut u8, capacity: usize) -> usize;
    fn operation_result(out: *mut u8, capacity: usize) -> usize;
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use erika_protocol::erika::Commands;
    #[test]
    fn native_engine_plays_browser_files_and_follows_real_observations() {
        let kernel = Web::install();
        let mut engine = crate::ErikaEngine::default();
        engine.kernel = Some(kernel.clone());
        engine
            .browser_file("page".into(), "blob:local".into(), "本地影片.mkv".into())
            .unwrap();
        engine
            .open_file(crate::MediaSource::new("blob:local"))
            .unwrap();
        assert!(engine.state.video);
        assert_eq!(engine.state.title, "本地影片.mkv");
        let commands: Value =
            serde_json::from_str(&kernel.browser_exchange("page", "{}").unwrap()).unwrap();
        assert!(
            commands["commands"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["message"]["op"] == "open")
        );
        let packet = json!({"generation":commands["generation"],"report":1,"snapshot":{
            "source":"blob:local","loaded":true,"playing":true,"position":2.0,"duration":12.0,
            "video":"H264 · 240p · WebCodecs","audioTracks":[{"id":1,"name":"AAC"}]
        }});
        kernel
            .browser_exchange("page", &packet.to_string())
            .unwrap();
        engine.player_tick().unwrap();
        assert_eq!(engine.state.elapsed, 2.0);
        assert_eq!(engine.state.duration, 12.0);
        assert_eq!(engine.state.player.audio_tracks.len(), 1);
        engine.toggle_pause().unwrap();
        let commands: Value =
            serde_json::from_str(&kernel.browser_exchange("page", "{}").unwrap()).unwrap();
        assert!(
            commands["commands"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["message"]["op"] == "pause")
        );
    }

    #[test]
    fn web_upscaler_capabilities_status_and_commands() {
        let kernel = Web::install();
        let snapshot = json!({
            "generation": 0,
            "report": 1,
            "snapshot": {
                "source": null,
                "muted": true,
                "debugHud": true,
                "container": "MATROSKA · 4.50 Mbps",
                "diagnosticsSummary": "WebCodecs · WebGPU · 已解码 120 / 渲染 120 / 丢帧 0",
                "danmakuTracks": [
                    {"id": 1, "name": "弹弹play", "source": "online", "enabled": true, "offsetSeconds": 0.5, "count": 42}
                ],
                "upscaler": {
                    "requestedMode": "anime4k_m",
                    "activeBackend": "compute",
                    "supported": true,
                    "halfFloat": true,
                    "fallbackCount": 0,
                    "upscaledFrames": 48,
                    "lastError": null,
                    "availableModes": [
                        "off",
                        "fsr1",
                        "artcnn_c4f16",
                        "anime4k_m",
                        "anime4k_denoise_m",
                        "custom"
                    ]
                }
            }
        });
        kernel
            .browser_exchange("page", &snapshot.to_string())
            .unwrap();

        let caps = kernel.upscaler_capabilities();
        assert!(caps.supports_custom_network);
        assert!(!caps.supports_post_process);
        let ids: Vec<&str> = caps.modes.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(
            ids,
            vec!["fsr1", "artcnn_c4f16", "anime4k_m", "anime4k_denoise_m"]
        );

        let playback = kernel.playback();
        assert!(playback.muted);
        assert!(playback.debug_hud);
        assert_eq!(playback.container, "MATROSKA · 4.50 Mbps");
        assert!(playback.diagnostics_summary.contains("WebGPU"));
        assert_eq!(playback.danmaku_tracks.len(), 1);
        assert_eq!(playback.danmaku_tracks[0].count, 42);
        assert!(playback.upscaler_status.active);
        assert!(!playback.upscaler_status.building);
        assert!(!playback.upscaler_status.inactive);
        assert_eq!(playback.upscaler_status.engine, "WebGPU FP16");
        assert_eq!(playback.capabilities, Some(caps));

        kernel.set_muted(true);
        kernel.set_subtitle_delay(1.25);
        kernel.set_enhancement(UpscalerTarget::Builtin("anime4k_l".into()));
        kernel.set_enhancement(UpscalerTarget::Custom {
            id: "plugin:test:sr".into(),
            name: "test.esr".into(),
            bytes: b"ESR!".to_vec(),
        });
        kernel.set_enhancement(UpscalerTarget::Off);
        kernel.set_subtitle_style(&SubtitleStylePayload {
            font_file: "custom.ttf".into(),
            font_bytes: Some(b"FONT".to_vec()),
            ..SubtitleStylePayload::default()
        });
        // Identical font bytes must be deduplicated.
        kernel.set_subtitle_style(&SubtitleStylePayload {
            font_file: "custom.ttf".into(),
            font_bytes: Some(b"FONT".to_vec()),
            ..SubtitleStylePayload::default()
        });
        kernel.clear_subtitle_fonts();
        assert!(kernel.remove_subtitle(1).is_err());
        assert!(kernel.remove_subtitle(EXTERNAL_SUBTITLE_ID_BASE).is_ok());

        let danmaku = DanmakuConfig {
            enabled: true,
            supersampling: true,
            opacity: 0.85,
            font_size: 28.0,
            area: 0.75,
            scroll_seconds: 8.0,
            delay: -0.5,
            merge: true,
            block_top: false,
            block_bottom: true,
            block_scroll: false,
            random_colors: true,
            outline_width: 1.5,
            shadow_style: erika_protocol::erika::DanmakuShadowStyle::Soft,
            shadow_offset: 1.0,
            track_gap_ratio: 0.1,
            font_family: String::new(),
            font_file: String::new(),
            allow_stacking: false,
            allow_scroll_overwrite: false,
            max_quantity: None,
            max_lines_per_mode: None,
            block_words: vec!["剧透".into(), "spoiler".into()],
        };
        kernel.set_danmaku(&danmaku);
        kernel.capture_with_danmaku(Path::new("shot.png"), None, false);
        let summary = kernel
            .export_diagnostics(PathBuf::from("diag.json"))
            .unwrap();
        assert!(summary.contains("WebGPU"));

        let exchange: Value =
            serde_json::from_str(&kernel.browser_exchange("page", "{}").unwrap()).unwrap();
        let commands = exchange["commands"].as_array().unwrap();
        assert!(
            commands
                .iter()
                .any(|c| c["message"]["op"] == "set_muted" && c["message"]["value"] == true)
        );
        assert!(
            commands
                .iter()
                .any(|c| c["message"]["op"] == "subtitleDelay" && c["message"]["value"] == 1.25)
        );
        assert!(
            commands
                .iter()
                .any(|c| c["message"]["op"] == "setUpscaler" && c["message"]["mode"] == "anime4k_l")
        );
        assert!(commands.iter().any(|c| {
            c["message"]["op"] == "setUpscaler"
                && c["message"]["mode"] == "custom"
                && c["message"]["name"] == "test.esr"
                && c["message"]["dataBase64"] == "RVNSIQ=="
        }));
        assert_eq!(
            commands
                .iter()
                .filter(|c| c["message"]["op"] == "addFont")
                .count(),
            1
        );
        assert!(
            commands
                .iter()
                .any(|c| c["message"]["op"] == "clearSubtitleFonts")
        );
        assert!(commands.iter().any(|c| {
            c["message"]["op"] == "removeSubtitle"
                && c["message"]["id"] == EXTERNAL_SUBTITLE_ID_BASE
        }));
        assert!(commands.iter().any(|c| {
            c["message"]["op"] == "danmakuOptions"
                && c["message"]["config"]["blockWords"] == json!(["剧透", "spoiler"])
        }));
        assert!(commands.iter().any(|c| {
            c["message"]["op"] == "capture" && c["message"]["withDanmaku"] == false
        }));
        assert!(commands.iter().any(|c| {
            c["message"]["op"] == "exportDiagnostics" && c["message"]["name"] == "diag.json"
        }));
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod remote;

#[derive(Default)]
pub struct Web {
    #[cfg(not(target_arch = "wasm32"))]
    transport: Mutex<remote::Transport>,
    sent_fonts: Mutex<BTreeMap<String, u64>>,
}
enum Read {
    Snapshot,
    Danmaku,
    Operation,
}

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325u64 ^ (bytes.len() as u64);
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn descriptor_for_web_mode(id: &str) -> Option<KernelUpscalerDescriptor> {
    let (group_id, group_name, name) = match id {
        "off" | "custom" => return None,
        "fsr1" => ("spatial", "Spatial", "AMD FSR 1.0"),
        "artcnn_c4f16" => ("artcnn", "ArtCNN", "ArtCNN C4F16"),
        "artcnn_c4f16_ds" => ("artcnn", "ArtCNN", "ArtCNN C4F16 DS"),
        "artcnn_c4f16_dn" => ("artcnn", "ArtCNN", "ArtCNN C4F16 DN"),
        "artcnn_c4f32" => ("artcnn", "ArtCNN", "ArtCNN C4F32"),
        "artcnn_c4f32_ds" => ("artcnn", "ArtCNN", "ArtCNN C4F32 DS"),
        "artcnn_c4f32_dn" => ("artcnn", "ArtCNN", "ArtCNN C4F32 DN"),
        "anime4k_s" => ("anime4k", "Anime4K", "Anime4K S"),
        "anime4k_m" => ("anime4k", "Anime4K", "Anime4K M"),
        "anime4k_l" => ("anime4k", "Anime4K", "Anime4K L"),
        "anime4k_vl" => ("anime4k", "Anime4K", "Anime4K VL"),
        "anime4k_ul" => ("anime4k", "Anime4K", "Anime4K UL"),
        "anime4k_denoise_s" => ("anime4k_denoise", "Anime4K Denoise", "Anime4K Denoise S"),
        "anime4k_denoise_m" => ("anime4k_denoise", "Anime4K Denoise", "Anime4K Denoise M"),
        "anime4k_denoise_l" => ("anime4k_denoise", "Anime4K Denoise", "Anime4K Denoise L"),
        "anime4k_denoise_vl" => ("anime4k_denoise", "Anime4K Denoise", "Anime4K Denoise VL"),
        "anime4k_denoise_ul" => ("anime4k_denoise", "Anime4K Denoise", "Anime4K Denoise UL"),
        other if other.starts_with("artcnn_") => ("artcnn", "ArtCNN", other),
        other if other.starts_with("anime4k_denoise_") => {
            ("anime4k_denoise", "Anime4K Denoise", other)
        }
        other if other.starts_with("anime4k_") => ("anime4k", "Anime4K", other),
        other => ("spatial", "Spatial", other),
    };
    Some(KernelUpscalerDescriptor {
        id: id.into(),
        group_id: group_id.into(),
        group_name: group_name.into(),
        name: name.into(),
    })
}

fn parse_upscaler_capabilities(upscaler: &Value) -> Option<KernelUpscalerCapabilities> {
    if !upscaler.is_object() {
        return None;
    }
    if !upscaler["supported"].as_bool().unwrap_or(false) {
        return Some(KernelUpscalerCapabilities::default());
    }
    let available = upscaler["availableModes"].as_array()?;
    let modes = available
        .iter()
        .filter_map(|entry| entry.as_str().and_then(descriptor_for_web_mode))
        .collect();
    let supports_custom_network = available
        .iter()
        .any(|entry| entry.as_str() == Some("custom"));
    Some(KernelUpscalerCapabilities {
        modes,
        supports_custom_network,
        supports_post_process: false,
    })
}

fn parse_upscaler_status(upscaler: &Value) -> KernelShaderStatus {
    if !upscaler.is_object() {
        return KernelShaderStatus::default();
    }
    let requested = upscaler["requestedMode"].as_str().unwrap_or("off");
    let backend = upscaler["activeBackend"].as_str().unwrap_or("off");
    let half_float = upscaler["halfFloat"].as_bool().unwrap_or(false);
    let last_error = upscaler["lastError"].as_str().unwrap_or("").trim();
    let active = backend == "compute";
    let building = backend == "building";
    let inactive = backend == "inactive" || (backend == "unsupported" && requested != "off");
    let engine = if active {
        if requested == "fsr1" {
            "WebGPU FSR 1.0".into()
        } else if half_float {
            "WebGPU FP16".into()
        } else {
            "WebGPU FP32".into()
        }
    } else {
        String::new()
    };
    let reason = if !last_error.is_empty() {
        last_error.to_owned()
    } else if backend == "unsupported" && requested != "off" {
        "当前浏览器未启用 WebGPU，无法使用超分".into()
    } else {
        String::new()
    };
    KernelShaderStatus {
        active,
        building,
        inactive,
        engine,
        reason,
        gpu_ms: None,
    }
}

impl Web {
    pub fn install() -> Arc<dyn Kernel> {
        Arc::new(Self::default())
    }
    fn send(&self, value: Value) {
        #[cfg(not(target_arch = "wasm32"))]
        self.transport.lock().unwrap().send(value);
        #[cfg(target_arch = "wasm32")]
        self.send_wasm(value);
    }
    #[cfg(target_arch = "wasm32")]
    fn send_wasm(&self, value: Value) {
        let bytes = value.to_string();
        // The extension copies the string during this call.
        unsafe { request(bytes.as_ptr(), bytes.len()) }
    }
    fn read(&self, kind: Read) -> Value {
        #[cfg(not(target_arch = "wasm32"))]
        return self.transport.lock().unwrap().read(kind);
        #[cfg(target_arch = "wasm32")]
        {
            self.read_wasm(match kind {
                Read::Snapshot => snapshot,
                Read::Danmaku => result,
                Read::Operation => operation_result,
            })
        }
    }
    #[cfg(target_arch = "wasm32")]
    fn read_wasm(&self, import: unsafe extern "C" fn(*mut u8, usize) -> usize) -> Value {
        // Both calls are synchronous on the same browser thread.
        let len = unsafe { import(std::ptr::null_mut(), 0) };
        if len > 4 * 1024 * 1024 {
            return Value::Null;
        }
        let mut bytes = vec![0; len];
        let written = unsafe { import(bytes.as_mut_ptr(), bytes.len()) };
        if written != len {
            return Value::Null;
        }
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    }
    fn send_font_bytes(&self, name: &str, bytes: &[u8]) -> Result<(), String> {
        if bytes.is_empty() {
            return Err("字体文件为空".into());
        }
        if bytes.len() > MAX_FONT_BYTES {
            return Err("字体文件超过 32 MiB 上限".into());
        }
        let font_name = if name.trim().is_empty() {
            "custom-font.ttf"
        } else {
            name.trim()
        };
        let sig = fnv1a64(bytes);
        let mut sent = self
            .sent_fonts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if sent.get(font_name) == Some(&sig) {
            return Ok(());
        }
        sent.insert(font_name.to_owned(), sig);
        drop(sent);
        self.send(json!({
            "op": "addFont",
            "name": font_name,
            "dataBase64": encode_base64(bytes),
        }));
        Ok(())
    }
    fn send_font_url(&self, name: &str, url: &str) {
        let trimmed = url.trim();
        if trimmed.is_empty() {
            return;
        }
        let font_name = if name.trim().is_empty() {
            trimmed
                .rsplit('/')
                .next()
                .filter(|segment| !segment.is_empty())
                .unwrap_or("custom-font.ttf")
        } else {
            name.trim()
        };
        let sig = fnv1a64(trimmed.as_bytes());
        let mut sent = self
            .sent_fonts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if sent.get(font_name) == Some(&sig) {
            return;
        }
        sent.insert(font_name.to_owned(), sig);
        drop(sent);
        self.send(json!({
            "op": "addFont",
            "name": font_name,
            "url": trimmed,
        }));
    }
    fn forward_font_reference(&self, reference: &str) {
        let trimmed = reference.trim();
        if trimmed.is_empty() {
            return;
        }
        if trimmed.starts_with("blob:")
            || trimmed.starts_with("http://")
            || trimmed.starts_with("https://")
        {
            self.send_font_url("", trimmed);
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let path = Path::new(trimmed);
            if path.is_file() {
                let _ = self.register_subtitle_font_file(path);
            }
        }
    }
}
impl Kernel for Web {
    fn is_browser(&self) -> bool {
        true
    }
    fn ready(&self) -> bool {
        #[cfg(target_arch = "wasm32")]
        return unsafe { ready() != 0 };
        #[cfg(not(target_arch = "wasm32"))]
        true
    }
    #[cfg(not(target_arch = "wasm32"))]
    fn file_name(&self, url: &str) -> Option<String> {
        self.transport.lock().unwrap().file_name(url)
    }
    #[cfg(not(target_arch = "wasm32"))]
    fn prepare_source(&self, url: &str) -> Result<(), String> {
        self.transport.lock().unwrap().prepare(url)
    }
    #[cfg(not(target_arch = "wasm32"))]
    fn browser_file(&self, client: &str, url: &str, name: &str) -> Result<(), String> {
        self.transport.lock().unwrap().register(client, url, name)
    }
    #[cfg(not(target_arch = "wasm32"))]
    fn browser_exchange(&self, client: &str, packet: &str) -> Result<String, String> {
        self.transport.lock().unwrap().exchange(client, packet)
    }
    fn open(&self, url: &str, start: f64) {
        self.send(json!({"op":"open", "url":url, "start":start}));
    }
    fn play(&self) {
        self.send(json!({"op":"play"}));
    }
    fn pause(&self) {
        self.send(json!({"op":"pause"}));
    }
    fn seek(&self, value: f64) {
        self.send(json!({"op":"seek", "value":value}));
    }
    fn set_volume(&self, value: f64) {
        self.send(json!({"op":"set_volume", "value":value}));
    }
    fn set_muted(&self, muted: bool) {
        self.send(json!({"op":"set_muted", "value":muted}));
    }
    fn set_rate(&self, value: f64) {
        self.send(json!({"op":"rate", "value":value}));
    }
    fn set_debug_hud(&self, enabled: bool) {
        self.send(json!({"op":"debugHud", "value":enabled}));
    }
    fn set_hardware_decode(&self, value: bool) {
        self.send(json!({"op":"hardware", "value":value}));
    }
    fn set_engine_config(&self, config: &PlaybackEngineConfig) {
        let renderer = match config.renderer_backend {
            RendererBackend::Wgpu => "webgpu",
            RendererBackend::Auto | RendererBackend::PlatformNative => "auto",
        };
        let force_software = config.decode_backend == DecodeBackend::Software;
        let external_subtitles: Vec<Value> = config
            .external_subtitles
            .iter()
            .map(|sub| {
                json!({
                    "url": sub.url,
                    "title": sub.title,
                    "language": sub.language,
                    "preferred": sub.preferred,
                })
            })
            .collect();
        self.send(json!({
            "op": "engineConfig",
            "renderer": renderer,
            "forceSoftwareDecode": force_software,
            "preferredAudioLanguages": config.preferred_audio_languages,
            "preferredSubtitleLanguages": config.preferred_subtitle_languages,
            "externalSubtitles": external_subtitles,
        }));
    }
    fn select_audio(&self, value: i64) {
        self.send(json!({"op":"audio", "value":value}));
    }
    fn select_subtitle(&self, value: Option<i64>) {
        self.send(json!({"op":"subtitle", "value":value}));
    }
    fn add_subtitle(&self, url: &str) {
        self.send(json!({"op":"addSubtitle", "url":url}));
    }
    fn remove_subtitle(&self, id: i64) -> Result<(), String> {
        if id < EXTERNAL_SUBTITLE_ID_BASE {
            return Err("内封字幕轨无法移除".into());
        }
        self.send(json!({"op":"removeSubtitle", "id":id}));
        Ok(())
    }
    fn set_subtitle_scale(&self, value: f64) {
        self.send(json!({"op":"subtitleOptions", "config":{"scale":value}}));
    }
    fn set_subtitle_supersampling(&self, value: bool) {
        self.send(json!({"op":"subtitleOptions", "config":{"supersampling":value}}));
    }
    fn set_subtitle_delay(&self, seconds: f64) {
        if !seconds.is_finite() {
            return;
        }
        let clamped = seconds.clamp(-SUBTITLE_DELAY_LIMIT_SECONDS, SUBTITLE_DELAY_LIMIT_SECONDS);
        self.send(json!({"op":"subtitleDelay", "value":clamped}));
    }
    fn set_subtitle_style(&self, style: &SubtitleStylePayload) {
        if let Some(bytes) = style.font_bytes.as_deref()
            && !bytes.is_empty()
        {
            let _ = self.send_font_bytes(&style.font_file, bytes);
        } else if !style.font_file.is_empty() {
            self.forward_font_reference(&style.font_file);
        }
    }
    fn register_subtitle_font_file(&self, path: &Path) -> Result<(), String> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let meta = std::fs::metadata(path).map_err(|e| format!("无法读取字体文件: {e}"))?;
            if meta.len() as usize > MAX_FONT_BYTES {
                return Err("字体文件超过 32 MiB 上限".into());
            }
            let bytes = std::fs::read(path).map_err(|e| format!("无法读取字体文件: {e}"))?;
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("custom-font.ttf");
            self.send_font_bytes(name, &bytes)
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = path;
            Err("unsupported".into())
        }
    }
    fn clear_subtitle_fonts(&self) {
        self.sent_fonts
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
        self.send(json!({"op":"clearSubtitleFonts"}));
    }
    fn upscaler_capabilities(&self) -> KernelUpscalerCapabilities {
        self.read(Read::Snapshot)
            .get("upscaler")
            .and_then(parse_upscaler_capabilities)
            .unwrap_or_default()
    }
    fn set_enhancement(&self, target: UpscalerTarget) {
        match target {
            UpscalerTarget::Off => {
                self.send(json!({"op":"setUpscaler", "mode":"off"}));
            }
            UpscalerTarget::Builtin(mode) => {
                self.send(json!({"op":"setUpscaler", "mode":mode}));
            }
            UpscalerTarget::Custom { id, name, bytes } => {
                self.send(json!({
                    "op": "setUpscaler",
                    "mode": "custom",
                    "id": id,
                    "name": name,
                    "dataBase64": encode_base64(&bytes),
                }));
            }
        }
    }
    fn set_filter(&self, _: FilterTarget) {} // erika_web does not expose RGB post-process filters yet.
    fn set_danmaku(&self, c: &DanmakuConfig) {
        self.send(json!({"op":"danmakuOptions", "config":{
            "enabled":c.enabled,
            "supersampling":c.supersampling,
            "opacity":c.opacity,
            "fontSize":c.font_size,
            "area":c.area,
            "duration":c.scroll_seconds,
            "delay":c.delay,
            "mergeDuplicates":c.merge,
            "blockTop":c.block_top,
            "blockBottom":c.block_bottom,
            "blockScroll":c.block_scroll,
            "blockWords":c.block_words,
            "randomColors":c.random_colors
        }}));
        if !c.font_file.is_empty() {
            self.forward_font_reference(&c.font_file);
        }
    }
    fn add_danmaku(&self, name: &str, contents: &str) -> Result<usize, String> {
        self.send(json!({"op":"addDanmaku", "name":name, "text":contents}));
        Ok(0) // Network matching already knows the count; parsing stays in the worker.
    }
    fn set_danmaku_track_enabled(&self, id: i64, enabled: bool) {
        self.send(json!({"op":"setDanmakuTrackEnabled", "id":id, "enabled":enabled}));
    }
    fn set_danmaku_track_offset(&self, id: i64, seconds: f64) {
        if seconds.is_finite() {
            self.send(json!({"op":"setDanmakuTrackOffset", "id":id, "value":seconds}));
        }
    }
    fn remove_danmaku_track(&self, id: i64) {
        self.send(json!({"op":"removeDanmakuTrack", "id":id}));
    }
    fn mount_danmaku_file(&self, url: &str, name: &str) -> bool {
        self.send(json!({"op":"addDanmaku", "name":name, "url":url, "notify":true}));
        true
    }
    fn take_danmaku_result(&self) -> Option<(String, Result<usize, String>)> {
        let v = self.read(Read::Danmaku);
        let name = v["name"].as_str()?.to_owned();
        Some((
            name,
            match v["error"].as_str() {
                Some(error) => Err(error.into()),
                None => Ok(v["count"].as_u64().unwrap_or(0) as usize),
            },
        ))
    }
    fn send_danmaku(&self, text: &str, rgb: u32) {
        self.send(json!({"op":"sendDanmaku", "text":text, "color":rgb}));
    }
    fn capture(&self, path: &Path, width: Option<u32>) {
        self.send(
            json!({"op":"capture", "name":path.file_name().map(|s|s.to_string_lossy()), "width":width}),
        );
    }
    fn capture_with_danmaku(&self, path: &Path, width: Option<u32>, with_danmaku: bool) {
        self.send(json!({
            "op": "capture",
            "name": path.file_name().map(|s| s.to_string_lossy()),
            "width": width,
            "withDanmaku": with_danmaku,
        }));
    }
    fn export_diagnostics(&self, output_path: PathBuf) -> Result<String, String> {
        let snapshot = self.read(Read::Snapshot);
        let name = output_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("erika-diagnostics.json");
        self.send(json!({"op":"exportDiagnostics", "name":name}));
        let summary = snapshot["diagnosticsSummary"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                let video = snapshot["video"].as_str().unwrap_or("");
                let container = snapshot["container"].as_str().unwrap_or("");
                match (video.is_empty(), container.is_empty()) {
                    (false, false) => format!("{video} · {container}"),
                    (false, true) => video.to_owned(),
                    (true, false) => container.to_owned(),
                    (true, true) => "WebCodecs".to_owned(),
                }
            });
        Ok(summary)
    }
    fn take_results(&self) -> Vec<super::OperationResult> {
        let mut results = Vec::new();
        loop {
            let v = self.read(Read::Operation);
            let Some(op) = v["op"].as_str() else {
                break;
            };
            results.push(super::OperationResult {
                source: v["source"].as_str().map(str::to_owned),
                operation: match op {
                    "subtitle" => {
                        super::Operation::Subtitle(v["url"].as_str().unwrap_or("").into())
                    }
                    "screenshot" => super::Operation::Screenshot(
                        v["name"].as_str().unwrap_or("Erika.png").into(),
                    ),
                    _ => super::Operation::Setting,
                },
                result: v["error"].as_str().map_or(Ok(()), |e| Err(e.into())),
            });
        }
        results
    }
    fn captured_source(&self) -> Option<String> {
        self.read(Read::Snapshot)["still"]
            .as_str()
            .map(str::to_owned)
    }
    fn close(&self) {
        self.send(json!({"op":"close"}));
    }
    fn playback(&self) -> Playback {
        let v = self.read(Read::Snapshot);
        let tracks = |key: &str| {
            v[key]
                .as_array()
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|t| {
                            Some(Track {
                                id: t["id"].as_i64()?,
                                name: t["name"].as_str()?.into(),
                                external: t["external"].as_bool().unwrap_or(false),
                                language: t["language"]
                                    .as_str()
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                    .map(str::to_string),
                                url: t["url"]
                                    .as_str()
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                    .map(str::to_string),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        let danmaku_tracks = v["danmakuTracks"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|t| {
                        Some(KernelDanmakuTrack {
                            id: t["id"].as_i64()?,
                            name: t["name"].as_str().unwrap_or("").into(),
                            source: t["source"].as_str().unwrap_or("").into(),
                            enabled: t["enabled"].as_bool().unwrap_or(true),
                            offset_seconds: t["offsetSeconds"].as_f64().unwrap_or(0.0),
                            count: t["count"].as_i64().unwrap_or(0),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let upscaler = v.get("upscaler");
        Playback {
            source: v["source"].as_str().map(str::to_owned),
            loaded: v["loaded"].as_bool().unwrap_or(false),
            playing: v["playing"].as_bool().unwrap_or(false),
            ended: v["ended"].as_bool().unwrap_or(false),
            picture: v["picture"].as_bool().unwrap_or(false),
            position: v["position"].as_f64().unwrap_or(0.0),
            duration: v["duration"].as_f64(),
            audio_tracks: tracks("audioTracks"),
            subtitle_tracks: tracks("subtitleTracks"),
            audio_track: v["audioTrack"].as_i64(),
            subtitle_track: v["subtitleTrack"].as_i64(),
            chapters: v["chapters"]
                .as_array()
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|c| {
                            Some(Chapter {
                                title: c["title"].as_str()?.into(),
                                start: c["start"].as_f64()?,
                                end: c["end"].as_f64(),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default(),
            video: v["video"].as_str().unwrap_or("").into(),
            muted: v["muted"].as_bool().unwrap_or(false),
            debug_hud: v["debugHud"].as_bool().unwrap_or(false),
            container: v["container"].as_str().unwrap_or("").into(),
            diagnostics_summary: v["diagnosticsSummary"].as_str().unwrap_or("").into(),
            danmaku_tracks,
            capabilities: upscaler.and_then(parse_upscaler_capabilities),
            upscaler_status: upscaler.map(parse_upscaler_status).unwrap_or_default(),
            error: v["error"].as_str().map(str::to_owned),
            ..Playback::default()
        }
    }
}
