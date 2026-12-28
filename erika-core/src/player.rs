//! Playback state. liberika plays the files and links the user opens (see
//! `kernel`), with their subtitles and danmaku; the library's sample
//! episodes, and any media where no kernel runs, play on a simulated clock
//! over their stills, without either.
use super::*;
use crate::kernel::{
    KernelDanmakuTrack, Playback, PlaybackEngineConfig, SubtitleStylePayload, Track,
};
use std::io::Read;

/// Maximum font file size read into memory for subtitle font fallback.
const MAX_SUBTITLE_FONT_BYTES: u64 = 64 << 20;
/// Maximum subtitle timing offset either way, in seconds.
const SUBTITLE_DELAY_LIMIT: f64 = 600.0;

pub(crate) enum ExportDone {
    Gif(String, Result<(), String>),
    Diagnostics(String, Result<String, String>),
}

/// Format a signed offset in seconds (`0.0s`, `+1.5s`, `-0.5s`).
pub(crate) fn format_signed_seconds(seconds: f64) -> String {
    let rounded = if seconds.is_finite() {
        (seconds * 10.0).round() / 10.0
    } else {
        0.0
    };
    if rounded.abs() < 0.05 {
        "0.0s".into()
    } else if rounded > 0.0 {
        format!("+{rounded:.1}s")
    } else {
        format!("{rounded:.1}s")
    }
}

fn push_unique_language(out: &mut Vec<String>, raw: &str) {
    let trimmed = raw
        .trim()
        .split(['.', '@'])
        .next()
        .unwrap_or("")
        .trim();
    if trimmed.is_empty()
        || trimmed.eq_ignore_ascii_case("c")
        || trimmed.eq_ignore_ascii_case("posix")
    {
        return;
    }
    let normalized = trimmed.replace('_', "-");
    if !out
        .iter()
        .any(|existing| existing.eq_ignore_ascii_case(&normalized))
    {
        out.push(normalized);
    }
}

#[cfg(target_os = "windows")]
fn collect_os_preferred_languages(out: &mut Vec<String>) {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserDefaultLocaleName(lp_locale_name: *mut u16, cch_locale_name: i32) -> i32;
    }
    let mut buf = [0u16; 85];
    let len = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
    if len > 1 {
        if let Ok(tag) = String::from_utf16(&buf[..(len as usize - 1)]) {
            push_unique_language(out, &tag);
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "ios", target_os = "tvos"))]
fn collect_os_preferred_languages(out: &mut Vec<String>) {
    use std::ffi::{CStr, c_char, c_void};

    const CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFLocaleCopyPreferredLanguages() -> *const c_void;
        fn CFArrayGetCount(the_array: *const c_void) -> isize;
        fn CFArrayGetValueAtIndex(the_array: *const c_void, idx: isize) -> *const c_void;
        fn CFStringGetCString(
            the_string: *const c_void,
            buffer: *mut c_char,
            buffer_size: isize,
            encoding: u32,
        ) -> u8;
        fn CFRelease(cf: *const c_void);
    }

    let array = unsafe { CFLocaleCopyPreferredLanguages() };
    if array.is_null() {
        return;
    }
    let count = unsafe { CFArrayGetCount(array) };
    for idx in 0..count.min(8) {
        let cf_str = unsafe { CFArrayGetValueAtIndex(array, idx) };
        if cf_str.is_null() {
            continue;
        }
        let mut buf = [0 as c_char; 64];
        let ok = unsafe {
            CFStringGetCString(
                cf_str,
                buf.as_mut_ptr(),
                buf.len() as isize,
                CF_STRING_ENCODING_UTF8,
            )
        };
        if ok != 0 {
            if let Ok(tag) = unsafe { CStr::from_ptr(buf.as_ptr()) }.to_str() {
                push_unique_language(out, tag);
            }
        }
    }
    unsafe { CFRelease(array) };
}

#[cfg(all(
    unix,
    not(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "tvos",
        target_os = "android"
    ))
))]
fn collect_os_preferred_languages(out: &mut Vec<String>) {
    for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(val) = std::env::var(key) {
            push_unique_language(out, &val);
        }
    }
}

#[cfg(any(target_arch = "wasm32", target_os = "android", target_env = "ohos"))]
fn collect_os_preferred_languages(_out: &mut Vec<String>) {}

/// Resolve ordered BCP-47 language preferences for automatic subtitle selection.
pub(crate) fn preferred_subtitle_languages(language: &InterfaceLanguage) -> Vec<String> {
    match language {
        InterfaceLanguage::Chinese => vec!["zh-Hans".into(), "zh".into()],
        InterfaceLanguage::English => vec!["en".into()],
        InterfaceLanguage::System => {
            let mut langs = Vec::new();
            collect_os_preferred_languages(&mut langs);
            let ui_lang = bern::platform::ui_language();
            if !ui_lang.trim().is_empty() {
                push_unique_language(&mut langs, &ui_lang);
            }
            langs
        }
    }
}

fn is_english_locale(ui_languages: &[String]) -> bool {
    ui_languages.first().is_some_and(|tag| {
        let lower = tag.trim().to_ascii_lowercase();
        lower == "en" || lower.starts_with("en-") || lower.starts_with("en_")
    })
}

/// Resolve ordered BCP-47 language preferences for automatic audio selection.
///
/// - Under non-English locales: cataloged works prefer their `original_language`
///   first (e.g. `ja` for Japanese anime), followed by UI languages; uncataloged
///   files append `ja` after UI languages so EN+JA dual-audio anime defaults to
///   Japanese while Chinese audio still beats Japanese.
/// - Under English locales: prefer English first, then `original_language`.
/// - Any per-work manual override is always prepended at highest priority.
pub(crate) fn preferred_audio_languages(
    language: &InterfaceLanguage,
    original_language: Option<&str>,
    manual_override: Option<&str>,
) -> Vec<String> {
    let ui_langs = preferred_subtitle_languages(language);
    let mut out = Vec::new();
    if let Some(manual) = manual_override {
        push_unique_language(&mut out, manual);
    }
    let orig = original_language
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if is_english_locale(&ui_langs) {
        for tag in &ui_langs {
            push_unique_language(&mut out, tag);
        }
        if let Some(orig) = orig {
            push_unique_language(&mut out, orig);
        }
    } else if let Some(orig) = orig {
        push_unique_language(&mut out, orig);
        for tag in &ui_langs {
            push_unique_language(&mut out, tag);
        }
    } else {
        for tag in &ui_langs {
            push_unique_language(&mut out, tag);
        }
        push_unique_language(&mut out, "ja");
    }
    out
}

pub(crate) fn preferred_subtitle_languages_with_override(
    language: &InterfaceLanguage,
    manual_override: Option<&str>,
) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(manual) = manual_override {
        push_unique_language(&mut out, manual);
    }
    for tag in preferred_subtitle_languages(language) {
        push_unique_language(&mut out, &tag);
    }
    out
}

fn parent_dir_key(url: &str) -> Option<String> {
    let stripped = url.split(['?', '#']).next()?;
    let trimmed = stripped.trim_end_matches('/');
    let (parent, leaf) = trimmed.rsplit_once('/')?;
    if parent.is_empty() || leaf.is_empty() {
        return None;
    }
    Some(parent.to_string())
}

fn valid_proxy_host(host: &str) -> bool {
    if host.parse::<std::net::Ipv4Addr>().is_ok() {
        return true;
    }
    let name = host.strip_suffix('.').unwrap_or(host);
    !name.is_empty()
        && name.len() <= 253
        && name.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        })
}

/// Validate an explicit HTTP proxy setting matching `liberika::source::http::HttpProxy`:
/// empty string clears the proxy; otherwise must be `http://host[:port]` with no
/// credentials, path, query, or fragment. Error messages never echo the raw input.
pub(crate) fn validate_http_proxy(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return Err("HTTP 代理格式无效：请以 http:// 开头，例如 http://127.0.0.1:7890".into());
    };
    if !scheme.eq_ignore_ascii_case("http") {
        return Err("仅支持 http:// 代理地址，例如 http://127.0.0.1:7890".into());
    }
    let authority = rest.strip_suffix('/').unwrap_or(rest);
    if authority.contains('@') {
        return Err("HTTP 代理不支持携带用户名或密码认证".into());
    }
    if authority.contains(['/', '?', '#', '\\']) {
        return Err("HTTP 代理地址不能包含路径、查询参数或片段".into());
    }
    let (host, port) = if let Some(bracketed) = authority.strip_prefix('[') {
        let (inner, tail) = bracketed
            .split_once(']')
            .ok_or_else(|| "HTTP 代理主机地址无效".to_string())?;
        let ip: std::net::Ipv6Addr = inner
            .parse()
            .map_err(|_| "HTTP 代理 IPv6 地址无效".to_string())?;
        let port = match tail {
            "" => None,
            tail => Some(
                tail.strip_prefix(':')
                    .ok_or_else(|| "HTTP 代理主机地址无效".to_string())?,
            ),
        };
        (format!("[{ip}]"), port)
    } else {
        let (host, port) = match authority.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        };
        if !valid_proxy_host(host) {
            return Err("HTTP 代理主机名无效".into());
        }
        (host.to_ascii_lowercase(), port)
    };
    let port = match port {
        None => 80u16,
        Some(port)
            if !port.is_empty()
                && port.len() <= 5
                && port.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            match port.parse::<u16>() {
                Ok(port) if port > 0 => port,
                _ => return Err("HTTP 代理端口号无效（需为 1–65535）".into()),
            }
        }
        Some(_) => return Err("HTTP 代理端口号无效（需为 1–65535）".into()),
    };
    Ok(format!("http://{host}:{port}"))
}

/// How long pre-play danmaku loading waits before starting playback anyway.
pub(super) const PRELOAD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

pub(super) struct PlaybackLaunch {
    pub title: String,
    pub subtitle: PlayingNote,
    pub still: MediaSource,
    pub progress: f64,
    pub source: Option<MediaSource>,
    pub start: f64,
    pub entry: Option<bern::Entry>,
    pub file: Option<erika_store::FileId>,
    pub fingerprint: Option<erika_store::Fingerprint>,
    pub recognize: bool,
    pub from_stage: bool,
    pub media_playing: Option<erika_catalog::MediaId>,
    pub from_queue: bool,
    pub preserve_start_elapsed: bool,
}

#[derive(Clone, Debug)]
pub(super) struct PreloadedDanmaku {
    pub episode: i64,
    pub json: String,
    pub count: usize,
}

pub(super) struct PendingPlayback {
    pub launch: PlaybackLaunch,
    pub file: erika_store::FileId,
    pub preload_revision: u64,
    pub started_at: web_time::Instant,
    pub waiting_recognition: bool,
    pub waiting_comments: bool,
    pub recognition_job: Option<String>,
    pub episode: Option<i64>,
    pub preloaded_danmaku: Option<PreloadedDanmaku>,
    pub stale_refresh: Option<(i64, String)>,
}

pub(super) fn loading_initial() -> PlayerLoading {
    PlayerLoading {
        active: false,
        title: String::new(),
        stage: LoadingStage::Recognizing,
    }
}

/// The audio tracks simulated media offers.
fn sample_audio() -> Vec<MediaTrack> {
    vec![
        MediaTrack {
            id: 1,
            name: "日本語 · FLAC 2.0".into(),
            external: false,
        },
        MediaTrack {
            id: 2,
            name: "中文配音 · AAC 2.0".into(),
            external: false,
        },
    ]
}

pub fn initial() -> PlayerState {
    let mut player = PlayerState {
        danmaku_text: String::new(),
        sending_danmaku: false,
        danmaku_sent_revision: 0,
        queue_index: 1,
        episode_list: Vec::new(),
        has_previous: false,
        has_next: false,
        panel: false,
        flies_in: false,
        arriving: false,
        tab: PlayerTab::Danmaku,
        episode: 1,
        episodes: false,
        subtitle_tracks: Vec::new(),
        subtitle_track: -1,
        audio_tracks: Vec::new(),
        audio_track: -1,
        subtitle_name: String::new(),
        audio_name: String::new(),
        video_info: String::new(),
        enhancement: crate::enhance::OFF_ID.into(),
        enhancement_name: "关闭".into(),
        enhancements: Vec::new(),
        enhancement_groups: Vec::new(),
        has_enhancements: false,
        enhancement_status: crate::enhance::default_status(),
        enhancement_supports_custom: false,
        enhancement_capabilities: String::new(),
        filter: crate::enhance::OFF_ID.into(),
        filter_name: "关闭".into(),
        filters: Vec::new(),
        filter_groups: Vec::new(),
        has_filters: false,
        filter_status: crate::enhance::default_status(),
        filter_supports_custom: false,
        enhancement_page: String::new(),
        enhancement_page_title: String::new(),
        active_enhancements: Vec::new(),
        active_enhancement_is_filter: false,
        picture_plugin_count: 0,
        volume: 0.7,
        volume_percent: 70,
        subtitle_size: 0.5,
        subtitle_scale_percent: 100,
        subtitle_supersampling: true,
        skip_intro: true,
        chapters: Vec::new(),
        has_chapters: false,
        current_chapter: -1,
        skip_kind: SkipKind::None,
        feedback: false,
        subtitle_file: String::new(),
        danmaku_source: String::new(),
        danmaku_count: 0,
        danmaku_colors: danmaku::send_colors(&[]),
        danmaku_color: 0xFFFFFF,
        danmaku_hex_input: false,
        plugin_menu: Vec::new(),
        plugin_menu_shown: false,
        progress_strip: Vec::new(),
        progress_strip_shown: false,
        progress_strip_color: PluginColor::Accent,
        danmaku_density: Vec::new(),
        danmaku_density_shown: false,
        danmaku_density_color: PluginColor::Accent,
        hud_layout: PlayerHudLayout::Default,
        window_drag_anywhere: false,
        rate: 1.0,
        rate_dial_position: (1.0 - 0.25) / 3.75,
        rate_label: speed_label(1.0),
        loading: loading_initial(),
        muted: false,
        debug_hud: false,
        subtitle_delay: 0.0,
        subtitle_delay_text: "0.0s".into(),
        subtitle_style: SubtitleStyleSettings::default(),
        subtitle_now: String::new(),
        container_info: String::new(),
        diagnostics_summary: String::new(),
        danmaku_tracks: Vec::new(),
        has_danmaku_tracks: false,
        exporting_gif: false,
        gif_duration_seconds: 5,
        gif_quality: GifQuality::Normal,
        browser: cfg!(target_arch = "wasm32"),
    };
    simulate_tracks(&mut player);
    player
}

/// The sample audio tracks, the first selected; no subtitles.
fn simulate_tracks(player: &mut PlayerState) {
    player.subtitle_tracks.clear();
    player.audio_tracks = sample_audio();
    player.subtitle_track = -1;
    player.audio_track = 1;
    player.video_info = "HEVC · 1080p".into();
    name_tracks(player);
}

fn clear_tracks(player: &mut PlayerState) {
    player.subtitle_tracks.clear();
    player.audio_tracks.clear();
    player.subtitle_track = -1;
    player.audio_track = -1;
    player.video_info.clear();
    player.container_info.clear();
    player.subtitle_now.clear();
    player.diagnostics_summary.clear();
    player.danmaku_tracks.clear();
    player.has_danmaku_tracks = false;
    name_tracks(player);
}

fn track_name(tracks: &[MediaTrack], id: i64) -> &str {
    tracks
        .iter()
        .find(|track| track.id == id)
        .map(|track| track.name.as_str())
        .unwrap_or("")
}

/// The selected tracks' names.
fn name_tracks(player: &mut PlayerState) {
    let subtitle = track_name(&player.subtitle_tracks, player.subtitle_track);
    if player.subtitle_name != subtitle {
        player.subtitle_name.clear();
        player.subtitle_name.push_str(subtitle);
    }
    let audio = track_name(&player.audio_tracks, player.audio_track);
    if player.audio_name != audio {
        player.audio_name.clear();
        player.audio_name.push_str(audio);
    }
}

fn tracks_equal(current: &[MediaTrack], incoming: &[Track]) -> bool {
    current.len() == incoming.len()
        && current
            .iter()
            .zip(incoming.iter())
            .all(|(a, b)| a.id == b.id && a.name == b.name && a.external == b.external)
}

fn media_tracks(tracks: &[Track]) -> Vec<MediaTrack> {
    tracks
        .iter()
        .map(|track| MediaTrack {
            id: track.id,
            name: track.name.clone(),
            external: track.external,
        })
        .collect()
}

fn danmaku_tracks_equal(current: &[DanmakuTrackItem], incoming: &[KernelDanmakuTrack]) -> bool {
    current.len() == incoming.len()
        && current.iter().zip(incoming.iter()).all(|(a, b)| {
            a.id == b.id
                && a.name == b.name
                && a.source == b.source
                && a.enabled == b.enabled
                && a.offset_seconds.to_bits() == b.offset_seconds.to_bits()
                && a.count == b.count
        })
}

fn danmaku_track_items(tracks: &[KernelDanmakuTrack]) -> Vec<DanmakuTrackItem> {
    tracks
        .iter()
        .map(|track| DanmakuTrackItem {
            id: track.id,
            name: track.name.clone(),
            source: track.source.clone(),
            enabled: track.enabled,
            offset_seconds: track.offset_seconds,
            offset_text: format_signed_seconds(track.offset_seconds),
            count: track.count,
        })
        .collect()
}

/// Media the kernel reads: local files and web addresses.
fn playable(url: &str, browser: bool) -> bool {
    url.starts_with("file:")
        || url.starts_with("http://")
        || url.starts_with("https://")
        || (!browser && url.starts_with("content:"))
        || (browser && url.starts_with("blob:"))
}

/// Describe the logical address, never a resolver's private transport URL.
pub(super) fn source_note(source: &MediaSource) -> PlayingNote {
    if bern::files::file_path(&source.url).is_some()
        || source.url.starts_with("blob:")
        || source.url.starts_with("content:")
    {
        PlayingNote::LocalFile
    } else {
        PlayingNote::Link
    }
}

/// The kernel's subtitle scale for the size slider: 1 at its middle.
fn subtitle_scale(size: f64) -> f64 {
    0.5 + size.clamp(0.0, 1.0)
}

/// The rates of the speed preference.
const PRESET_RATES: [(PlaybackSpeed, f64); 6] = [
    (PlaybackSpeed::Half, 0.5),
    (PlaybackSpeed::Slow, 0.75),
    (PlaybackSpeed::Normal, 1.0),
    (PlaybackSpeed::Fast, 1.25),
    (PlaybackSpeed::Faster, 1.5),
    (PlaybackSpeed::Double, 2.0),
];

/// `0.25×`, `1.0×`, `1.75×`: a rate as the speed menu writes it.
pub(crate) fn speed_label(rate: f64) -> String {
    if rate.fract() == 0.0 {
        format!("{rate:.1}×")
    } else {
        let text = format!("{rate:.2}");
        format!("{}×", text.trim_end_matches('0'))
    }
}

impl ErikaEngine {
    pub(crate) fn open_file_from(&mut self, source: MediaSource, entry: Option<bern::Entry>) {
        self.open_file_named(source, None, entry);
    }

    pub(crate) fn open_file_named(
        &mut self,
        source: MediaSource,
        title: Option<String>,
        entry: Option<bern::Entry>,
    ) {
        let title = title
            .filter(|title| !title.trim().is_empty())
            .unwrap_or_else(|| self.source_name(&source));
        let (file, fingerprint) = self.identify(&source);
        let (start, progress) = self.saved_position(file);
        self.launch_playback(PlaybackLaunch {
            title,
            subtitle: source_note(&source),
            still: no_picture(),
            progress,
            source: Some(source),
            start,
            entry,
            file,
            fingerprint,
            recognize: true,
            from_stage: false,
            media_playing: None,
            from_queue: false,
            preserve_start_elapsed: false,
        });
    }

    pub(super) fn cancel_pending_preload(&mut self) {
        if let Some(pending) = self.pending_playback.take() {
            self.preload_revision += 1;
            if let Some(job) = pending.recognition_job {
                let _ = self.db.catalog_job_transition(
                    &job,
                    "running",
                    "cancelled",
                    "cancelled",
                    "播放前加载已取消",
                    0,
                );
            }
        }
        self.state.player.loading = loading_initial();
    }

    fn preload_title(&self, file: erika_store::FileId, fallback: &str) -> String {
        let binding = self.db.catalog_binding(file).ok().flatten();
        if binding
            .as_ref()
            .is_some_and(|b| b.decision == erika_catalog::Decision::Blocked)
        {
            return fallback.to_string();
        }
        let bound = binding
            .and_then(|binding| binding.items.first().cloned())
            .and_then(|item| self.db.catalog_node(&item.media).ok().flatten())
            .and_then(|node| self.db.catalog_node(&node.root).ok().flatten())
            .map(|root| root.title)
            .filter(|title| !title.trim().is_empty());
        bound
            .or_else(|| {
                self.db
                    .catalog_danmaku(file)
                    .ok()
                    .flatten()
                    .and_then(|d| d.display)
                    .map(|d| d.anime_title)
                    .filter(|title| !title.trim().is_empty())
            })
            .unwrap_or_else(|| fallback.to_string())
    }

    fn can_preload_online_danmaku(
        &self,
        source: &MediaSource,
        file: Option<erika_store::FileId>,
    ) -> bool {
        if !self.state.preferences.load_danmaku_before_play
            || !self.state.features.danmaku
            || file.is_none()
        {
            return false;
        }
        let Some(kernel) = self.kernel() else {
            return false;
        };
        if !erika_store::plugin_sources::is_address(&source.url)
            && !playable(&source.url, kernel.is_browser())
        {
            return false;
        }
        erika_dandanplay::token().is_some()
            || erika_dandanplay::custom::server().is_some()
            || self.remote_transport(source).is_some()
    }

    /// Unified playback entry: either opens the player immediately (default)
    /// or keeps the user on the current screen with a native loading modal
    /// while recognition and online danmaku load first.
    pub(super) fn launch_playback(&mut self, launch: PlaybackLaunch) {
        let can_preload = launch.recognize
            && launch
                .source
                .as_ref()
                .is_some_and(|source| self.can_preload_online_danmaku(source, launch.file));
        if !can_preload {
            self.commit_launch(launch, None);
            return;
        }
        let source = launch.source.clone().expect("checked above");
        let file = launch.file.expect("checked above");
        self.cancel_pending_preload();
        self.preload_revision += 1;
        let preload_revision = self.preload_revision;

        let binding = match self.db.catalog_binding(file) {
            Ok(binding) => binding,
            Err(error) => {
                self.notify(Notice::OperationFailed {
                    reason: error.message,
                });
                self.commit_launch(launch, None);
                return;
            }
        };
        let danmaku = match self.db.catalog_danmaku(file) {
            Ok(danmaku) => danmaku,
            Err(error) => {
                self.notify(Notice::OperationFailed {
                    reason: error.message,
                });
                None
            }
        };
        let matched_episode = danmaku.as_ref().and_then(matching::danmaku_episode_id);
        let remote = self.online_danmaku_remote(Some(&source));
        let mut preloaded_danmaku: Option<PreloadedDanmaku> = None;
        let mut stale_refresh: Option<(i64, String)> = None;
        let mut episode: Option<i64> = None;
        let waiting_comments = match matched_episode {
            Some(id) if self.can_fetch_online_danmaku(id, remote.as_deref()) => {
                if let Some(cached) = danmaku_cache::get(id, remote.as_deref()) {
                    if cached.stale {
                        stale_refresh = Some((id, cached.json.clone()));
                    }
                    preloaded_danmaku = Some(PreloadedDanmaku {
                        episode: id,
                        json: cached.json,
                        count: cached.count,
                    });
                    false
                } else if self.spawn_preload_danmaku(preload_revision, file, &source, id) {
                    episode = Some(id);
                    true
                } else {
                    false
                }
            }
            _ => false,
        };
        let (waiting_recognition, recognition_job) =
            if binding.is_none() && matched_episode.is_none() {
                match self.spawn_preload_recognition(
                    preload_revision,
                    file,
                    &source,
                    launch.fingerprint.clone(),
                ) {
                    matching::PreloadRecognition::None => (false, None),
                    matching::PreloadRecognition::LocalJob(job) => (true, Some(job)),
                    matching::PreloadRecognition::PluginSource => (true, None),
                }
            } else {
                (false, None)
            };
        if !waiting_recognition && !waiting_comments {
            self.commit_launch(launch, preloaded_danmaku);
            if let Some((id, cached_json)) = stale_refresh {
                self.refresh_online_danmaku_if_changed(id, cached_json);
            }
            return;
        }
        let title = self.preload_title(file, &launch.title);
        self.state.player.loading = PlayerLoading {
            active: true,
            title,
            stage: if waiting_recognition {
                LoadingStage::Recognizing
            } else {
                LoadingStage::LoadingDanmaku
            },
        };
        self.pending_playback = Some(PendingPlayback {
            launch,
            file,
            preload_revision,
            started_at: web_time::Instant::now(),
            waiting_recognition,
            waiting_comments,
            recognition_job,
            episode,
            preloaded_danmaku,
            stale_refresh,
        });
    }

    pub(super) fn on_preload_recognition_finished(&mut self, file: erika_store::FileId) {
        let Some((preload_revision, source, fallback_title, need_danmaku)) =
            self.pending_playback.as_mut().and_then(|pending| {
                if pending.file != file || !pending.waiting_recognition {
                    return None;
                }
                pending.waiting_recognition = false;
                pending.recognition_job = None;
                Some((
                    pending.preload_revision,
                    pending.launch.source.clone()?,
                    pending.launch.title.clone(),
                    !pending.waiting_comments
                        && pending.episode.is_none()
                        && pending.preloaded_danmaku.is_none(),
                ))
            })
        else {
            return;
        };
        let title = self.preload_title(file, &fallback_title);
        if self.state.player.loading.active {
            self.state.player.loading.title = title;
        }
        if need_danmaku
            && let Ok(Some(danmaku)) = self.db.catalog_danmaku(file)
            && let Some(id) = matching::danmaku_episode_id(&danmaku)
        {
            let remote = self.online_danmaku_remote(Some(&source));
            if self.can_fetch_online_danmaku(id, remote.as_deref()) {
                if let Some(cached) = danmaku_cache::get(id, remote.as_deref()) {
                    if let Some(pending) = self.pending_playback.as_mut() {
                        pending.episode = Some(id);
                        if cached.stale {
                            pending.stale_refresh = Some((id, cached.json.clone()));
                        }
                        pending.preloaded_danmaku = Some(PreloadedDanmaku {
                            episode: id,
                            json: cached.json,
                            count: cached.count,
                        });
                    }
                } else if self.spawn_preload_danmaku(preload_revision, file, &source, id) {
                    if let Some(pending) = self.pending_playback.as_mut() {
                        pending.waiting_comments = true;
                        pending.episode = Some(id);
                    }
                    if self.state.player.loading.active {
                        self.state.player.loading.stage = LoadingStage::LoadingDanmaku;
                    }
                    return;
                }
            }
        }
        let still_waiting = self
            .pending_playback
            .as_ref()
            .is_some_and(|pending| pending.waiting_comments);
        if !still_waiting {
            self.finish_pending_playback();
        }
    }

    pub(super) fn on_preload_comments_finished(
        &mut self,
        episode: i64,
        result: Result<(String, usize), String>,
    ) {
        let still_recognizing = match self.pending_playback.as_mut() {
            Some(pending) => {
                pending.waiting_comments = false;
                match result {
                    Ok((json, count)) => {
                        pending.preloaded_danmaku = Some(PreloadedDanmaku {
                            episode,
                            json,
                            count,
                        })
                    }
                    Err(reason) => {
                        let waiting = pending.waiting_recognition;
                        self.notify(Notice::OperationFailed { reason });
                        if !waiting {
                            self.finish_pending_playback();
                        }
                        return;
                    }
                }
                pending.waiting_recognition
            }
            None => return,
        };
        if !still_recognizing {
            self.finish_pending_playback();
        }
    }

    pub(super) fn finish_pending_playback(&mut self) {
        let Some(pending) = self.pending_playback.take() else {
            return;
        };
        self.preload_revision += 1;
        if let Some(job) = pending.recognition_job {
            let _ = self.db.catalog_job_transition(
                &job,
                "running",
                "cancelled",
                "cancelled",
                "转为播放后继续识别",
                0,
            );
        }
        self.state.player.loading = loading_initial();
        self.commit_launch(pending.launch, pending.preloaded_danmaku);
        if let Some((id, cached_json)) = pending.stale_refresh {
            self.refresh_online_danmaku_if_changed(id, cached_json);
        }
    }

    fn commit_launch(&mut self, launch: PlaybackLaunch, preloaded: Option<PreloadedDanmaku>) {
        let entering = !(self.state.playing && self.state.expanded);
        self.start(launch.title, launch.subtitle, launch.still, launch.progress);
        if entering {
            self.state.player.flies_in = launch.from_stage;
            self.state.player.arriving = launch.from_stage;
        }
        self.file = launch.file;
        if let Some(media) = launch.media_playing {
            self.media_playing = Some(media);
        }
        if launch.preserve_start_elapsed {
            self.state.elapsed = launch.start;
        }
        if let Some(source) = &launch.source {
            if launch.from_queue {
                self.publish_queue(source);
            } else {
                self.prepare_queue(source);
            }
        }
        let has_preloaded = preloaded.is_some();
        self.preloaded_danmaku = preloaded;
        self.load_from(launch.source.clone(), launch.start, launch.entry);
        if launch.recognize
            && let Some(source) = &launch.source
        {
            self.recognize_with_fetch(source, launch.fingerprint, !has_preloaded);
        }
    }

    /// Catalogue consumers must never observe a plugin's short-lived stream URL.
    pub(crate) fn current_source(&self) -> Option<&MediaSource> {
        self.logical_source.as_ref().or(self.source.as_ref())
    }

    pub(super) fn source_name(&self, source: &MediaSource) -> String {
        if erika_store::plugin_sources::is_address(&source.url) {
            return self
                .db
                .plugin_source_item(&source.url)
                .ok()
                .flatten()
                .map(|entry| entry.item.title)
                .unwrap_or_else(|| "来源影片".into());
        }
        self.kernel
            .as_ref()
            .and_then(|k| k.file_name(&source.url))
            .or_else(|| source.file_name())
            .unwrap_or_else(|| source.url.clone())
    }
    /// Start the player afresh on `episode` of a series, or on a file.
    pub(super) fn reset_player(&mut self, episode: Option<i64>) {
        self.state.player.episode = episode.unwrap_or(1);
        self.state.player.episodes = episode.is_some();
        if !self.state.player.episodes && self.state.player.tab == PlayerTab::Playlist {
            self.state.player.tab = PlayerTab::Playback;
        }
        self.state.player.panel = false;
        self.state.player.feedback = false;
        self.state.player.subtitle_file.clear();
        self.state.player.subtitle_delay = 0.0;
        self.state.player.subtitle_delay_text = "0.0s".into();
        self.state.player.subtitle_now.clear();
        self.state.player.container_info.clear();
        self.state.player.diagnostics_summary.clear();
        self.state.player.danmaku_tracks.clear();
        self.state.player.has_danmaku_tracks = false;
        self.state.player.danmaku_source.clear();
        self.state.player.danmaku_count = 0;
        self.state.player.sending_danmaku = false;
        self.feedback_remaining = 0.0;
    }

    /// The kernel, while the frontend hosts it.
    pub(super) fn kernel(&self) -> Option<Arc<dyn Kernel>> {
        self.kernel.clone().filter(|kernel| kernel.ready())
    }

    /// Play `source` with the kernel from `start` seconds when the kernel
    /// runs and reads it; otherwise the player simulates over the still.
    pub(crate) fn load_from(
        &mut self,
        source: Option<MediaSource>,
        start: f64,
        entry: Option<bern::Entry>,
    ) {
        if let Some(source) = source
            .as_ref()
            .filter(|s| erika_store::plugin_sources::is_address(&s.url))
        {
            // Every entry point comes here, including recent/queue/canonical play.
            // Stop the old transport while the owner obtains a fresh URL.
            self.unload();
            self.logical_source = Some(source.clone());
            self.state.paused = true;
            self.state.elapsed = if start.is_finite() { start.max(0.) } else { 0. };
            self.state.duration = 0.;
            self.state.progress = 0.;
            self.sync_remaining();
            clear_tracks(&mut self.state.player);
            self.resolve_source(source, self.state.elapsed, entry);
            return;
        }
        if let Some((logical, transport)) = source.as_ref().and_then(|source| {
            self.remote_transport(source)
                .map(|transport| (source.clone(), transport))
        }) {
            self.unload();
            self.logical_source = Some(logical);
            self.load_transport(Some(transport), start, Vec::new(), entry);
            return;
        }
        self.logical_source = None;
        self.load_transport(source, start, Vec::new(), entry);
    }

    /// Resolve a mounted PC library with its current, device-local credential.
    /// A token-free HTTP identity also resumes after import and before a rescan.
    pub(crate) fn remote_transport(&self, source: &MediaSource) -> Option<MediaSource> {
        self.db
            .sources()
            .into_iter()
            .filter(|source| source.kind == "dandanplay")
            .find_map(|known| {
                let setting = erika_store::portable::dandanplay_token_setting(known.id);
                erika_dandanplay::remote::authorized_stream(
                    &known.location,
                    &source.url,
                    &self.db.setting(&setting).unwrap_or_default(),
                )
                .map(MediaSource::new)
            })
    }

    pub(crate) fn load_transport(
        &mut self,
        source: Option<MediaSource>,
        start: f64,
        headers: Vec<(String, String)>,
        entry: Option<bern::Entry>,
    ) {
        self.playback_observed = false;
        self.interrupt_played();
        self.clear_chapters();
        self.pause_wanted = None;
        self.seek_wanted = None;
        self.still_wanted = None;
        let kernel = self.kernel();
        match (kernel, source) {
            (Some(kernel), Some(source)) if playable(&source.url, kernel.is_browser()) => {
                if let Err(reason) = kernel.prepare_source_from(&source.url, entry) {
                    self.stop_transport();
                    self.state.paused = true;
                    self.notify(Notice::OperationFailed { reason });
                    return;
                }
                let start = if start.is_finite() {
                    start.max(0.0)
                } else {
                    0.0
                };
                self.first_still_at = start + 3.0;
                self.state.video = true;
                self.state.progress = 0.0;
                self.state.elapsed = start;
                self.state.duration = 0.0;
                self.sync_remaining();
                clear_tracks(&mut self.state.player);
                self.audio_track_languages.clear();
                self.subtitle_track_languages.clear();
                self.subtitle_track_urls.clear();
                let logical = self.logical_source.as_ref().unwrap_or(&source).clone();
                let (work_pref_key, original_language) = self.work_track_context(&logical);
                self.active_work_pref_key = work_pref_key.clone();
                let manual_keys = self.manual_subtitle_keys_for(&logical);
                self.active_manual_subtitle_keys = manual_keys.clone();
                let mut manual_record = self.load_manual_subtitles(&manual_keys);
                if manual_record.prune_missing_local_files() {
                    self.save_manual_subtitles(&manual_keys, &manual_record);
                }
                if let Some(selected_url) = manual_record.selected.as_deref() {
                    self.state.player.subtitle_file =
                        self.source_name(&MediaSource::new(selected_url.to_string()));
                }
                let manual_audio = work_pref_key
                    .as_deref()
                    .and_then(|key| self.db.setting(&format!("track_pref.audio.{key}")));
                let manual_subtitle = work_pref_key
                    .as_deref()
                    .and_then(|key| self.db.setting(&format!("track_pref.subtitle.{key}")));
                let mut sidecars = crate::subtitles::discover_sidecars(&source.url);
                if sidecars.is_empty() && logical.url != source.url {
                    sidecars = crate::subtitles::discover_sidecars(&logical.url);
                }
                let external_subtitles =
                    crate::subtitles::merge_initial_subtitles(&manual_record, sidecars);
                let open_config = self.engine_config_for_open(
                    original_language.as_deref(),
                    manual_audio.as_deref(),
                    manual_subtitle.as_deref(),
                    external_subtitles,
                );
                self.observed_kernel_muted = None;
                self.observed_kernel_debug_hud = None;
                kernel.set_hardware_decode(self.state.preferences.hardware_decode);
                kernel.set_engine_config(&open_config);
                kernel.set_debug_hud(self.state.player.debug_hud);
                kernel.set_muted(self.state.player.muted);
                kernel.set_rate(self.rate());
                kernel.set_subtitle_scale(subtitle_scale(self.state.player.subtitle_size));
                kernel.set_subtitle_supersampling(self.state.player.subtitle_supersampling);
                kernel.set_subtitle_delay(self.state.player.subtitle_delay);
                kernel.set_subtitle_style(&self.subtitle_style_payload());
                kernel.set_enhancement(self.resolve_upscaler_target());
                kernel.set_filter(self.resolve_filter_target());
                kernel.set_danmaku(&self.danmaku_config());
                self.source_headers = headers.clone();
                if let Err(reason) = kernel.open_with_headers(&source.url, start, headers) {
                    self.stop_transport();
                    self.state.paused = true;
                    self.notify(Notice::OperationFailed { reason });
                    return;
                }
                self.state.paused = false;
                // The hub sets the volume of the player that has the media.
                kernel.set_volume(self.state.player.volume);
                if self.seek_wanted.is_none() && start > 0.0 {
                    self.seek_wanted = Some((start, 0));
                }
                self.source = Some(source.clone());
                self.ensure_playback_plugins();
                self.plugins_new_video();
                if let Some(preloaded) = self.preloaded_danmaku.take() {
                    if self.load_danmaku(&kernel, "弹弹play", &preloaded.json).is_ok() {
                        self.episode_playing = Some(preloaded.episode);
                        self.online_danmaku_count = preloaded.count;
                        self.add_danmaku_source("弹弹play".into(), preloaded.count);
                    }
                } else if let Some(episode) = self.episode_playing {
                    // Metadata may have arrived before an asynchronous source
                    // opened. Fetch only now, when its track can be mounted.
                    self.fetch_online_danmaku(episode);
                }
                self.plugin_event("videoLoaded", self.plugin_media());
                self.profile_opening();
                self.mount_danmaku_beside(&source);
            }
            _ if self.logical_source.is_some() => {
                // A real source cannot fall back to the sample playback clock.
                self.state.video = false;
                self.state.paused = true;
                self.notify(Notice::OperationFailed {
                    reason: "播放内核尚未就绪".into(),
                });
            }
            _ => {
                self.unload();
                simulate_tracks(&mut self.state.player);
            }
        }
    }

    fn next_still_path(&mut self, kernel: &dyn Kernel) -> std::path::PathBuf {
        let dir = if kernel.is_browser() {
            std::path::PathBuf::new()
        } else {
            history::stills_dir()
        };
        if self.stills == 0 && !kernel.is_browser() {
            history::forget_stills(&self.db, &self.run);
        }
        self.stills += 1;
        dir.join(format!("{}{}.png", self.run, self.stills))
    }

    /// Ask the kernel for the picture on screen, which the mini player,
    /// the frame's transitions and the recent videos then show.
    pub(super) fn capture_still(&mut self) {
        if !self.state.video {
            return;
        }
        let Some(kernel) = self.kernel() else {
            return;
        };
        let path = self.next_still_path(kernel.as_ref());
        kernel.capture(&path, Some(480));
        self.still_wanted = Some(path);
    }

    /// Capture the current frame and wait briefly so an immediate transition
    /// (such as shrinking to the mini player) already shows the new still on
    /// its first frame instead of flashing an older still first.
    pub(super) fn capture_still_now(&mut self) {
        if !self.state.video {
            return;
        }
        let Some(kernel) = self.kernel() else {
            return;
        };
        let path = self.next_still_path(kernel.as_ref());
        if kernel.capture_now(&path, Some(480), std::time::Duration::from_millis(150)) {
            self.state.still = MediaSource::file(&path);
            self.still_path = Some(path);
            self.still_wanted = None;
        } else {
            self.still_wanted = Some(path);
        }
    }

    /// Save what is on screen in Pictures › Erika, named after the title
    /// and the time in it.
    pub(super) fn save_screenshot(&mut self) -> Result<(), CommandError> {
        let kernel = self.kernel().filter(|_| self.state.video);
        let with_danmaku = self.state.preferences.screenshot_with_danmaku;
        if let Some(kernel) = &kernel
            && kernel.is_browser()
        {
            kernel.capture_with_danmaku(std::path::Path::new("Erika.png"), None, with_danmaku);
            return Ok(());
        }
        let (Some(kernel), Some(home)) = (kernel, std::env::var_os("HOME")) else {
            self.notify(Notice::ScreenshotPending);
            return Ok(());
        };
        let seconds = self.state.elapsed.max(0.0) as u64;
        let title: String = self
            .state
            .title
            .chars()
            .map(|c| if c == '/' || c == ':' { '_' } else { c })
            .collect();
        let file = format!(
            "{title} {:02}-{:02}-{:02}.png",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        );
        kernel.capture_with_danmaku(
            &std::path::Path::new(&home)
                .join("Pictures/Erika")
                .join(&file),
            None,
            with_danmaku,
        );
        Ok(())
    }

    /// The kernel lets go of what it played.
    pub(super) fn unload(&mut self) {
        self.cancel_resolution();
        self.logical_source = None;
        self.stop_transport();
    }

    fn stop_transport(&mut self) {
        self.playback_observed = false;
        self.interrupt_played();
        self.clear_chapters();
        if self.state.video
            && let Some(kernel) = &self.kernel
        {
            kernel.close();
        }
        self.state.video = false;
        self.source = None;
        self.source_headers.clear();
        self.observed_kernel_muted = None;
        self.observed_kernel_debug_hud = None;
        self.state.player.enhancement_status = crate::enhance::default_status();
        self.state.player.filter_status = crate::enhance::default_status();
        self.refresh_progress_strip();
        self.refresh_danmaku_density();
    }

    /// The playback rate: a plugin's, or the speed preference's.
    pub(crate) fn rate(&self) -> f64 {
        if let Some(rate) = self.rate_override {
            return rate;
        }
        PRESET_RATES
            .iter()
            .find(|(speed, _)| *speed == self.state.preferences.speed)
            .map_or(1.0, |(_, rate)| *rate)
    }

    /// The rates the speed menu offers: the preference's six and those the
    /// running plugins add, the one playing selected.
    pub(crate) fn show_speeds(&mut self) {
        let current = self.rate();
        self.state.player.rate = current;
        self.state.player.rate_dial_position = ((current - 0.25) / 3.75).clamp(0.0, 1.0);
        self.state.player.rate_label = speed_label(current);
        let mut rates: Vec<f64> = PRESET_RATES.iter().map(|(_, rate)| *rate).collect();
        rates.extend(self.plugins.extensions().speeds);
        rates.sort_by(f64::total_cmp);
        rates.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
        self.state.speeds = rates
            .into_iter()
            .map(|rate| SpeedOption {
                id: format!("{rate}"),
                rate,
                label: speed_label(rate),
                selected: (rate - current).abs() < 1e-6,
            })
            .collect();
    }

    /// Play at `rate`: a preset is the speed preference, kept; another rate
    /// a plugin offers plays until the preference changes.
    pub(crate) fn play_at(&mut self, rate: f64) -> Result<(), CommandError> {
        if !self
            .state
            .speeds
            .iter()
            .any(|option| (option.rate - rate).abs() < 1e-6)
        {
            return Err(CommandError::new(
                "invalid_rate",
                format!("{rate}× is not offered"),
            ));
        }
        match PRESET_RATES
            .iter()
            .find(|(_, preset)| (preset - rate).abs() < 1e-6)
        {
            Some((speed, _)) => erika::Commands::set_speed(self, speed.clone()),
            None => {
                self.set_rate_override(Some(rate));
                Ok(())
            }
        }
    }

    /// Step the playback rate up (`delta > 0`) or down (`delta < 0`) across
    /// `state.speeds`, clamping at either end and always showing a notice.
    pub(crate) fn step_speed_by(&mut self, delta: i64) -> Result<(), CommandError> {
        if !self.state.playing || delta == 0 {
            return Ok(());
        }
        if self.state.speeds.is_empty() {
            self.show_speeds();
        }
        let current = self.rate();
        let target = if delta > 0 {
            self.state
                .speeds
                .iter()
                .find(|option| option.rate > current + 1e-6)
                .map(|option| option.rate)
        } else {
            self.state
                .speeds
                .iter()
                .rfind(|option| option.rate < current - 1e-6)
                .map(|option| option.rate)
        };
        if let Some(target_rate) = target {
            self.play_at(target_rate)?;
        }
        self.notify(Notice::PlaybackSpeed {
            label: speed_label(self.rate()),
        });
        Ok(())
    }

    /// Reset playback speed to `1.0×` and show a notice.
    pub(crate) fn reset_playback_speed(&mut self) -> Result<(), CommandError> {
        if !self.state.playing {
            return Ok(());
        }
        erika::Commands::set_speed(self, PlaybackSpeed::Normal)?;
        self.notify(Notice::PlaybackSpeed {
            label: speed_label(self.rate()),
        });
        Ok(())
    }

    /// Set a continuous playback rate from an inline speed dial (`0.25×`–`4.0×`,
    /// quantized to `0.05×` steps) without spamming toast notices during drags.
    pub(crate) fn set_dial_rate_value(&mut self, rate: f64) -> Result<(), CommandError> {
        if !self.state.playing || !rate.is_finite() {
            return Ok(());
        }
        let quantized = ((rate.clamp(0.25, 4.0) * 20.0).round() / 20.0).clamp(0.25, 4.0);
        if (quantized - self.rate()).abs() < 1e-6 {
            return Ok(());
        }
        match PRESET_RATES
            .iter()
            .find(|(_, preset)| (preset - quantized).abs() < 1e-6)
        {
            Some((speed, _)) => erika::Commands::set_speed(self, speed.clone()),
            None => {
                self.set_rate_override(Some(quantized));
                Ok(())
            }
        }
    }

    /// Nudge the inline speed dial up or down by `delta` (clamped to `0.25×`–`4.0×`).
    pub(crate) fn step_dial_rate_by(&mut self, delta: f64) -> Result<(), CommandError> {
        if !self.state.playing || !delta.is_finite() || delta == 0.0 {
            return Ok(());
        }
        self.set_dial_rate_value(self.rate() + delta)
    }

    /// Play at `rate` in place of the speed preference, or at its own
    /// again.
    pub(crate) fn set_rate_override(&mut self, rate: Option<f64>) {
        self.rate_override = rate.map(|rate| rate.clamp(0.0625, 16.0));
        self.apply_speed();
        self.show_speeds();
    }

    pub(super) fn apply_speed(&mut self) {
        if self.state.video
            && let Some(kernel) = self.kernel()
        {
            kernel.set_rate(self.rate());
        }
    }

    pub(crate) fn sync_remaining(&mut self) {
        self.state.remaining = (self.state.duration - self.state.elapsed).max(0.0);
    }

    pub(super) fn update_position(&mut self, seconds: f64) {
        if self.pending_playback.is_some() || (self.logical_source.is_some() && !self.state.video) {
            return;
        }
        self.interrupt_played();
        if self.state.video {
            let duration = self.state.duration;
            let seconds = if duration > 0.0 {
                seconds.clamp(0.0, duration)
            } else {
                seconds.max(0.0)
            };
            if let Some(kernel) = self.kernel() {
                kernel.seek(seconds);
            }
            self.seek_wanted = Some((seconds, 0));
            self.state.elapsed = seconds;
            self.sync_remaining();
            self.plugin_event(
                "seek",
                serde_json::json!({ "time": seconds, "duration": duration }),
            );
            self.state.progress = if duration > 0.0 {
                seconds / duration
            } else {
                0.0
            };
            self.update_chapter_position();
            self.refresh_playing_catalog();
            return;
        }
        self.state.progress = seconds.clamp(0.0, LENGTH) / LENGTH;
        self.state.elapsed = self.state.progress * LENGTH;
        self.sync_remaining();
    }

    /// Pause, or play on: from the start once it ended.
    pub(super) fn toggle(&mut self) {
        if self.pending_playback.is_some() || (self.logical_source.is_some() && !self.state.video) {
            return;
        }
        if self.state.progress >= 1.0 {
            self.update_position(0.0);
        }
        self.state.paused = !self.state.paused;
        self.plugin_event(
            if self.state.paused { "pause" } else { "play" },
            self.plugin_media(),
        );
        if self.state.video
            && let Some(kernel) = self.kernel()
        {
            if self.state.paused {
                kernel.pause()
            } else {
                kernel.play()
            }
            self.pause_wanted = Some((self.state.paused, 0));
            if self.state.paused {
                self.capture_still();
            }
        }
    }

    pub(super) fn take_kernel_results(&mut self) {
        let results = self
            .kernel
            .as_ref()
            .map(|k| k.take_results())
            .unwrap_or_default();
        for result in results {
            if matches!(result.operation, kernel::Operation::Subtitle(_))
                && result.source.is_some()
                && self.source.as_ref().map(|s| &s.url) != result.source.as_ref()
            {
                continue;
            }
            match result.result {
                Err(reason) => self.notify(Notice::OperationFailed { reason }),
                Ok(()) => match result.operation {
                    kernel::Operation::Screenshot(path) => {
                        let file = path.to_string_lossy().into_owned();
                        if self.kernel.as_ref().is_some_and(|k| k.is_browser()) {
                            self.notify(Notice::ScreenshotDownload { file });
                        } else {
                            self.notify(Notice::ScreenshotSaved { file });
                        }
                    }
                    kernel::Operation::Subtitle(url) => {
                        let keys = self.current_manual_subtitle_keys();
                        if !keys.is_empty() {
                            let mut record = self.load_manual_subtitles(&keys);
                            if record.add_and_select(&url) {
                                self.save_manual_subtitles(&keys, &record);
                            }
                        }
                        let file = self.source_name(&MediaSource::new(url));
                        self.state.player.subtitle_file = file.clone();
                        self.notify(Notice::SubtitleChosen { file });
                    }
                    kernel::Operation::Setting => {}
                },
            }
        }
    }

    pub(super) fn tick_player(&mut self) {
        self.take_kernel_results();
        self.take_export_results();
        if self
            .pending_playback
            .as_ref()
            .is_some_and(|pending| pending.started_at.elapsed() >= PRELOAD_TIMEOUT)
        {
            self.finish_pending_playback();
        }
        if !self.state.playing {
            return;
        }
        self.feedback_remaining = (self.feedback_remaining - 0.25).max(0.0);
        self.refresh_playing_catalog();
        let feedback = self.feedback_remaining > 0.0;
        if self.state.player.feedback != feedback {
            self.state.player.feedback = feedback;
        }
        if self.state.video {
            if let Some(kernel) = self.kernel() {
                self.follow(kernel.playback());
                if !self.state.playing {
                    return;
                }
                while let Some((file, result)) = kernel.take_danmaku_result() {
                    match result {
                        Ok(count) => {
                            self.add_danmaku_source(file.clone(), count);
                            self.notify(Notice::DanmakuMounted {
                                file,
                                count: count as i64,
                            });
                        }
                        Err(_) => self.notify(Notice::DanmakuUnreadable { file }),
                    }
                }
                if let Some(url) = kernel.captured_source() {
                    self.state.still = MediaSource::new(url);
                    self.still_wanted = None;
                }
            }
            self.save_history_now_and_then();
            return;
        }
        if self.state.paused || self.logical_source.is_some() {
            return;
        }
        self.update_position(self.state.progress * LENGTH + 0.25 * self.rate());
        if self.state.progress >= 1.0 {
            self.advance_at_end();
        }
    }

    /// Take on what the kernel plays. A pause or seek the user just asked
    /// for holds for a few ticks until the kernel shows it. When the media
    /// fails, the frame's video says why.
    fn follow(&mut self, playback: Playback) {
        self.follow_at(playback, web_time::Instant::now());
    }

    fn follow_at(&mut self, playback: Playback, at: web_time::Instant) {
        if playback.source.as_deref().is_some_and(|source| {
            self.source.as_ref().map(|current| current.url.as_str()) != Some(source)
        }) {
            return;
        }
        self.observe_played(&playback, self.seek_wanted.is_some(), at);
        if playback.error.is_some() {
            self.state.paused = true;
            return;
        }
        if !playback.loaded {
            return;
        }
        self.playback_observed = true;
        // A picture of the media, past its fade-in, stands for it from now
        // on.
        if playback.picture
            && playback.still.is_none()
            && !self.state.still.url.starts_with("blob:")
            && self.still_wanted.is_none()
            && (playback.position >= self.first_still_at || playback.ended)
        {
            self.capture_still();
        }
        if let Some(still) = &playback.still
            && self.still_wanted.as_ref() == Some(still)
        {
            self.state.still = MediaSource::file(still);
            self.still_path = Some(still.clone());
            self.still_wanted = None;
        }
        let duration = playback.duration.unwrap_or(0.0).max(0.0);
        let duration_changed = self.state.duration != duration;
        self.state.duration = duration;
        self.refresh_chapters(&playback.chapters);
        let mut position = playback.position.max(0.0);
        if let Some((target, ticks)) = self.seek_wanted {
            if (position - target).abs() < 1.5 || ticks >= 8 {
                self.seek_wanted = None;
            } else {
                self.seek_wanted = Some((target, ticks + 1));
                position = target;
            }
        }
        if duration > 0.0 {
            position = position.min(duration);
        }
        self.state.elapsed = position;
        self.state.progress = if duration > 0.0 {
            position / duration
        } else {
            0.0
        };
        let paused = !playback.playing;
        match self.pause_wanted {
            Some((wanted, ticks)) if wanted != paused && ticks < 4 => {
                self.pause_wanted = Some((wanted, ticks + 1));
            }
            _ => {
                self.pause_wanted = None;
                self.state.paused = paused;
            }
        }
        if playback.ended {
            self.state.progress = 1.0;
            self.state.elapsed = duration;
            self.state.paused = true;
        }
        self.sync_remaining();
        if let Some(caps) = playback.capabilities {
            self.update_kernel_capabilities(caps);
        }
        let player = &mut self.state.player;
        let mut tracks_changed = false;
        if !tracks_equal(&player.subtitle_tracks, &playback.subtitle_tracks) {
            player.subtitle_tracks = media_tracks(&playback.subtitle_tracks);
            self.subtitle_track_languages = playback
                .subtitle_tracks
                .iter()
                .map(|track| (track.id, track.language.clone()))
                .collect();
            self.subtitle_track_urls = playback
                .subtitle_tracks
                .iter()
                .filter_map(|track| track.url.as_ref().map(|url| (track.id, url.clone())))
                .collect();
            tracks_changed = true;
        }
        if !tracks_equal(&player.audio_tracks, &playback.audio_tracks) {
            player.audio_tracks = media_tracks(&playback.audio_tracks);
            self.audio_track_languages = playback
                .audio_tracks
                .iter()
                .map(|track| (track.id, track.language.clone()))
                .collect();
            tracks_changed = true;
        }
        let subtitle_track = playback.subtitle_track.unwrap_or(-1);
        if player.subtitle_track != subtitle_track {
            player.subtitle_track = subtitle_track;
            tracks_changed = true;
        }
        let audio_track = playback.audio_track.unwrap_or(-1);
        if player.audio_track != audio_track {
            player.audio_track = audio_track;
            tracks_changed = true;
        }
        if player.video_info != playback.video {
            player.video_info = playback.video;
        }
        if player.container_info != playback.container {
            player.container_info = playback.container;
        }
        if !playback.diagnostics_summary.is_empty()
            && player.diagnostics_summary != playback.diagnostics_summary
        {
            player.diagnostics_summary = playback.diagnostics_summary;
        }
        if player.subtitle_now != playback.subtitle_now {
            player.subtitle_now = playback.subtitle_now;
        }
        if !danmaku_tracks_equal(&player.danmaku_tracks, &playback.danmaku_tracks) {
            player.danmaku_tracks = danmaku_track_items(&playback.danmaku_tracks);
            player.has_danmaku_tracks = !player.danmaku_tracks.is_empty();
        }
        if let Some(prev) = self.observed_kernel_muted {
            if prev != playback.muted && player.muted != playback.muted {
                player.muted = playback.muted;
            }
        }
        self.observed_kernel_muted = Some(playback.muted);
        if let Some(prev) = self.observed_kernel_debug_hud {
            if prev != playback.debug_hud && player.debug_hud != playback.debug_hud {
                player.debug_hud = playback.debug_hud;
            }
        }
        self.observed_kernel_debug_hud = Some(playback.debug_hud);
        crate::enhance::sync_status(&mut player.enhancement_status, &playback.upscaler_status);
        crate::enhance::sync_status(&mut player.filter_status, &playback.filter_status);
        if tracks_changed {
            name_tracks(player);
        }
        self.update_chapter_position();
        self.refresh_progress_strip();
        if duration_changed {
            self.refresh_danmaku_density();
        }
        self.project_playing_content(false);
        if playback.ended && self.seek_wanted.is_none() {
            self.save_played();
            self.advance_at_end();
        }
    }

    pub(super) fn select_subtitle(&mut self, id: i64) -> Result<(), CommandError> {
        if id >= 0
            && !self
                .state
                .player
                .subtitle_tracks
                .iter()
                .any(|track| track.id == id)
        {
            return Err(CommandError::new(
                "no_such_track",
                "the media has no such subtitle track",
            ));
        }
        self.state.player.subtitle_track = id.max(-1);
        name_tracks(&mut self.state.player);
        let manual_keys = self.current_manual_subtitle_keys();
        if !manual_keys.is_empty() {
            let mut record = self.load_manual_subtitles(&manual_keys);
            if !record.is_empty() {
                if id >= 0 {
                    if let Some(url) = self.subtitle_track_urls.get(&id).cloned() {
                        let normalized = crate::subtitles::canonical_subtitle_url(&url);
                        record.selected = Some(normalized.clone());
                        self.state.player.subtitle_file =
                            self.source_name(&MediaSource::new(normalized));
                    } else {
                        record.selected = None;
                    }
                } else {
                    record.selected = None;
                }
                self.save_manual_subtitles(&manual_keys, &record);
            }
        }
        if id >= 0 {
            if let Some(work_key) = self.active_work_pref_key.as_deref()
                && let Some(track) = self
                    .state
                    .player
                    .subtitle_tracks
                    .iter()
                    .find(|track| track.id == id)
            {
                let meta_lang = self
                    .subtitle_track_languages
                    .get(&id)
                    .and_then(|lang| lang.as_deref());
                if let Some(lang) =
                    crate::subtitles::normalize_track_language(meta_lang, &track.name)
                {
                    self.db
                        .set_setting(&format!("track_pref.subtitle.{work_key}"), Some(&lang));
                }
            }
        }
        if self.state.video
            && let Some(kernel) = self.kernel()
        {
            kernel.select_subtitle((id >= 0).then_some(id));
        }
        Ok(())
    }

    pub(super) fn select_audio(&mut self, id: i64) -> Result<(), CommandError> {
        if !self
            .state
            .player
            .audio_tracks
            .iter()
            .any(|track| track.id == id)
        {
            return Err(CommandError::new(
                "no_such_track",
                "the media has no such audio track",
            ));
        }
        self.state.player.audio_track = id;
        name_tracks(&mut self.state.player);
        if let Some(work_key) = self.active_work_pref_key.as_deref()
            && let Some(track) = self
                .state
                .player
                .audio_tracks
                .iter()
                .find(|track| track.id == id)
        {
            let meta_lang = self
                .audio_track_languages
                .get(&id)
                .and_then(|lang| lang.as_deref());
            if let Some(lang) = crate::subtitles::normalize_track_language(meta_lang, &track.name) {
                self.db
                    .set_setting(&format!("track_pref.audio.{work_key}"), Some(&lang));
            }
        }
        if self.state.video
            && let Some(kernel) = self.kernel()
        {
            kernel.select_audio(id);
        }
        Ok(())
    }

    pub(super) fn add_subtitle(&mut self, source: &MediaSource) {
        if self.state.video
            && let Some(kernel) = self.kernel()
        {
            kernel.add_subtitle(&source.url);
        }
    }

    pub(super) fn player_episode(&mut self, episode: i64) -> Result<(), CommandError> {
        self.require_playing()?;
        if !self.state.player.episodes {
            return Err(CommandError::new(
                "no_episodes",
                "this media has no episode list",
            ));
        }
        self.play_queue(episode, true)
    }

    pub(super) fn preview_volume(&mut self, value: f64) -> Result<(), CommandError> {
        if !value.is_finite() {
            return Err(CommandError::new("invalid_value", "value must be finite"));
        }
        self.state.player.volume = value.clamp(0.0, 1.0);
        self.state.player.volume_percent = (self.state.player.volume * 100.0).round() as i64;
        if self.state.video
            && let Some(kernel) = self.kernel()
        {
            kernel.set_volume(self.state.player.volume);
        }
        Ok(())
    }

    pub(super) fn player_number(&mut self, key: &str, value: f64) -> Result<(), CommandError> {
        if !value.is_finite() {
            return Err(CommandError::new("invalid_value", "value must be finite"));
        }
        let kernel = self.kernel().filter(|_| self.state.video);
        match key {
            "volume" => {
                self.preview_volume(value)?;
            }
            "subtitle_size" => {
                self.state.player.subtitle_size = value.clamp(0.0, 1.0);
                self.state.player.subtitle_scale_percent =
                    (subtitle_scale(self.state.player.subtitle_size) * 100.0).round() as i64;
                if let Some(kernel) = kernel {
                    kernel.set_subtitle_scale(subtitle_scale(self.state.player.subtitle_size));
                }
            }
            _ => {
                return Err(CommandError::new(
                    "unknown_player_option",
                    "unknown player option",
                ));
            }
        }
        self.db.set_setting(
            &format!("player.{key}"),
            Some(&value.clamp(0.0, 1.0).to_string()),
        );
        Ok(())
    }

    fn work_track_context(&self, source: &MediaSource) -> (Option<String>, Option<String>) {
        let media_id = self.media_playing.clone().or_else(|| {
            let file = self.file?;
            let binding = self.db.catalog_binding(file).ok().flatten()?;
            binding.items.first().map(|item| item.media.clone())
        });
        if let Some(media_id) = media_id
            && let Ok(Some(node)) = self.db.catalog_node(&media_id)
        {
            let root = self
                .db
                .catalog_node(&node.root)
                .ok()
                .flatten()
                .unwrap_or(node);
            let orig = (!root.original_language.trim().is_empty())
                .then(|| root.original_language.trim().to_string());
            return (Some(format!("work:{}", root.id.0)), orig);
        }
        let dir_key = parent_dir_key(&source.url).map(|dir| format!("dir:{dir}"));
        (dir_key, None)
    }

    fn manual_subtitle_keys_for(&self, logical: &MediaSource) -> Vec<String> {
        let mut keys = Vec::with_capacity(2);
        if let Some(file) = self.file {
            keys.push(crate::subtitles::manual_subtitle_file_key(file));
        }
        let url = logical.url.trim();
        if !url.is_empty() {
            let url_key = crate::subtitles::manual_subtitle_url_key(url);
            if !keys.contains(&url_key) {
                keys.push(url_key);
            }
        }
        keys
    }

    fn current_manual_subtitle_keys(&self) -> Vec<String> {
        if let Some(logical) = self.current_source() {
            let mut keys = self.manual_subtitle_keys_for(logical);
            for existing in &self.active_manual_subtitle_keys {
                if !keys.contains(existing) {
                    keys.push(existing.clone());
                }
            }
            keys
        } else {
            self.active_manual_subtitle_keys.clone()
        }
    }

    fn load_manual_subtitles(&self, keys: &[String]) -> crate::subtitles::ManualSubtitlesRecord {
        let mut combined = crate::subtitles::ManualSubtitlesRecord::default();
        for key in keys {
            if let Some(raw) = self.db.setting(key)
                && let Some(parsed) = crate::subtitles::ManualSubtitlesRecord::parse(&raw)
            {
                combined.merge_from(parsed);
            }
        }
        combined
    }

    fn save_manual_subtitles(
        &self,
        keys: &[String],
        record: &crate::subtitles::ManualSubtitlesRecord,
    ) {
        let serialized = record.to_json();
        for key in keys {
            self.db.set_setting(key, serialized.as_deref());
        }
    }

    pub(crate) fn engine_config(&self) -> PlaybackEngineConfig {
        self.engine_config_for_open(None, None, None, Vec::new())
    }

    pub(crate) fn engine_config_for_open(
        &self,
        original_language: Option<&str>,
        manual_audio: Option<&str>,
        manual_subtitle: Option<&str>,
        external_subtitles: Vec<crate::kernel::InitialExternalSubtitle>,
    ) -> PlaybackEngineConfig {
        let prefs = &self.state.preferences;
        let gpu_adapter_luid = prefs.gpu_adapter.trim().parse::<u64>().unwrap_or(0);
        let http_proxy = (!prefs.http_proxy.trim().is_empty()).then(|| prefs.http_proxy.clone());
        let http_read_ahead_bytes = (prefs.http_read_ahead_mb > 0)
            .then(|| (prefs.http_read_ahead_mb as u64).saturating_mul(1024 * 1024));
        let http_back_buffer_bytes = (prefs.http_back_buffer_mb > 0)
            .then(|| (prefs.http_back_buffer_mb as u64).saturating_mul(1024 * 1024));
        PlaybackEngineConfig {
            hdr_output: prefs.hdr_output.clone(),
            decode_backend: prefs.decode_backend.clone(),
            renderer_backend: prefs.renderer_backend.clone(),
            gpu_adapter_luid,
            http_proxy,
            http_read_ahead_bytes,
            http_back_buffer_bytes,
            preferred_audio_languages: preferred_audio_languages(
                &prefs.language,
                original_language,
                manual_audio,
            ),
            preferred_subtitle_languages: preferred_subtitle_languages_with_override(
                &prefs.language,
                manual_subtitle,
            ),
            external_subtitles,
        }
    }

    pub(crate) fn apply_engine_config(&self) {
        if let Some(kernel) = self.kernel.as_ref() {
            kernel.set_engine_config(&self.engine_config());
        }
    }

    pub(crate) fn refresh_gpu_adapters(&mut self) {
        let Some(kernel) = self.kernel.as_ref() else {
            return;
        };
        let raw = kernel.gpu_adapters();
        if raw.is_empty() {
            self.state.preferences.gpu_adapters.clear();
            self.state.preferences.has_gpu_adapters = false;
            return;
        }
        let mut options = Vec::with_capacity(raw.len() + 1);
        if !raw.iter().any(|(id, _)| id == "0") {
            options.push(GpuAdapterOption {
                id: "0".into(),
                name: "系统默认".into(),
            });
        }
        for (id, name) in raw {
            options.push(GpuAdapterOption { id, name });
        }
        self.state.preferences.has_gpu_adapters = !options.is_empty();
        self.state.preferences.gpu_adapters = options;
    }

    pub(crate) fn subtitle_style_payload(&self) -> SubtitleStylePayload {
        let style = &self.state.player.subtitle_style;
        SubtitleStylePayload {
            color: style.color.clone(),
            outline_width: style.outline_width,
            shadow_depth: style.shadow_depth,
            alignment: style.alignment.clone(),
            margin_vertical: style.margin_vertical.round() as i64,
            bold: style.bold,
            font_family: style.font_family.clone(),
            font_file: style.font_file.clone(),
            override_ass: style.override_ass,
            font_bytes: self.subtitle_font_bytes.clone(),
        }
    }

    pub(crate) fn apply_subtitle_style(&self) {
        if let Some(kernel) = self.kernel() {
            kernel.set_subtitle_style(&self.subtitle_style_payload());
        }
    }

    pub(super) fn set_muted_state(&mut self, muted: bool) {
        self.state.player.muted = muted;
        self.db.set_setting(
            "player.muted",
            Some(if muted { "true" } else { "false" }),
        );
        if self.state.video
            && let Some(kernel) = self.kernel()
        {
            kernel.set_muted(muted);
        }
    }

    pub(super) fn set_debug_hud_state(&mut self, enabled: bool) {
        self.state.player.debug_hud = enabled;
        if let Some(kernel) = self.kernel() {
            kernel.set_debug_hud(enabled);
        }
    }

    pub(super) fn set_hdr_output_mode(&mut self, mode: HdrOutputMode) {
        self.db
            .set_setting("playback.hdr_output", Some(&format!("{mode:?}")));
        self.state.preferences.hdr_output = mode;
        self.apply_engine_config();
    }

    pub(super) fn set_decode_backend_mode(&mut self, backend: DecodeBackend) {
        self.db
            .set_setting("playback.decode_backend", Some(&format!("{backend:?}")));
        self.state.preferences.decode_backend = backend;
        self.apply_engine_config();
    }

    pub(super) fn set_renderer_backend_mode(&mut self, backend: RendererBackend) {
        self.db
            .set_setting("playback.renderer_backend", Some(&format!("{backend:?}")));
        self.state.preferences.renderer_backend = backend;
        self.apply_engine_config();
    }

    pub(super) fn set_gpu_adapter_id(&mut self, adapter_id: String) -> Result<(), CommandError> {
        let trimmed = adapter_id.trim();
        let normalized = if trimmed.is_empty() {
            "0".to_string()
        } else {
            trimmed
                .parse::<u64>()
                .map_err(|_| CommandError::new("invalid_adapter", "显卡标识格式无效"))?
                .to_string()
        };
        self.state.preferences.gpu_adapter = normalized.clone();
        self.db.set_setting(
            "playback.gpu_adapter",
            (normalized != "0").then_some(normalized.as_str()),
        );
        self.apply_engine_config();
        Ok(())
    }

    pub(super) fn set_http_proxy_url(&mut self, proxy: String) -> Result<(), CommandError> {
        let normalized = validate_http_proxy(&proxy)
            .map_err(|message| CommandError::new("invalid_proxy", message))?;
        self.state.preferences.http_proxy = normalized.clone();
        self.db.set_setting(
            "network.http_proxy",
            (!normalized.is_empty()).then_some(normalized.as_str()),
        );
        self.apply_engine_config();
        if normalized.is_empty() {
            self.notify(Notice::HttpProxyCleared);
        } else {
            self.notify(Notice::HttpProxyUpdated);
        }
        Ok(())
    }

    pub(super) fn set_http_buffer_sizes(&mut self, read_ahead_mb: i64, back_buffer_mb: i64) {
        let read_ahead_mb = read_ahead_mb.clamp(0, 256);
        let back_buffer_mb = back_buffer_mb.clamp(0, 512);
        self.state.preferences.http_read_ahead_mb = read_ahead_mb;
        self.state.preferences.http_back_buffer_mb = back_buffer_mb;
        self.db.set_setting(
            "network.http_read_ahead_mb",
            (read_ahead_mb > 0).then_some(&read_ahead_mb.to_string()),
        );
        self.db.set_setting(
            "network.http_back_buffer_mb",
            (back_buffer_mb > 0).then_some(&back_buffer_mb.to_string()),
        );
        self.apply_engine_config();
    }

    pub(super) fn set_subtitle_delay_seconds(&mut self, seconds: f64) -> Result<(), CommandError> {
        if !seconds.is_finite() {
            return Err(CommandError::new("invalid_value", "value must be finite"));
        }
        let clamped = ((seconds * 10.0).round() / 10.0).clamp(-SUBTITLE_DELAY_LIMIT, SUBTITLE_DELAY_LIMIT);
        self.state.player.subtitle_delay = clamped;
        self.state.player.subtitle_delay_text = format_signed_seconds(clamped);
        if self.state.video
            && let Some(kernel) = self.kernel()
        {
            kernel.set_subtitle_delay(clamped);
        }
        Ok(())
    }

    pub(super) fn shift_subtitle_delay_seconds(&mut self, seconds: f64) -> Result<(), CommandError> {
        if !seconds.is_finite() {
            return Err(CommandError::new("invalid_value", "value must be finite"));
        }
        let next = self.state.player.subtitle_delay + seconds;
        self.set_subtitle_delay_seconds(next)
    }

    pub(super) fn remove_external_subtitle(&mut self, id: i64) -> Result<(), CommandError> {
        let track = self
            .state
            .player
            .subtitle_tracks
            .iter()
            .find(|track| track.id == id)
            .cloned()
            .ok_or_else(|| {
                CommandError::new("no_such_track", "the media has no such subtitle track")
            })?;
        if !track.external {
            return Err(CommandError::new(
                "cannot_remove_track",
                "内封字幕轨无法移除",
            ));
        }
        if self.state.video
            && let Some(kernel) = self.kernel()
        {
            kernel
                .remove_subtitle(id)
                .map_err(|reason| CommandError::new("cannot_remove_track", reason))?;
        }
        let removed_url = self.subtitle_track_urls.remove(&id);
        if let Some(url) = removed_url.as_deref() {
            let manual_keys = self.current_manual_subtitle_keys();
            if !manual_keys.is_empty() {
                let mut record = self.load_manual_subtitles(&manual_keys);
                if record.remove_url(url) {
                    self.save_manual_subtitles(&manual_keys, &record);
                }
            }
        }
        self.state
            .player
            .subtitle_tracks
            .retain(|track| track.id != id);
        if self.state.player.subtitle_track == id {
            self.state.player.subtitle_track = -1;
            self.state.player.subtitle_file.clear();
        }
        name_tracks(&mut self.state.player);
        self.notify(Notice::SubtitleRemoved);
        Ok(())
    }

    pub(super) fn set_subtitle_style_color(&mut self, color: SubtitleColor) {
        self.db
            .set_setting("subtitle.color", Some(&format!("{color:?}")));
        self.state.player.subtitle_style.color = color;
        self.apply_subtitle_style();
    }

    pub(super) fn set_subtitle_style_alignment(&mut self, alignment: SubtitleAlignment) {
        self.db
            .set_setting("subtitle.alignment", Some(&format!("{alignment:?}")));
        self.state.player.subtitle_style.alignment = alignment;
        self.apply_subtitle_style();
    }

    pub(super) fn subtitle_style_number(
        &mut self,
        key: &str,
        value: f64,
    ) -> Result<(), CommandError> {
        if !value.is_finite() {
            return Err(CommandError::new("invalid_value", "value must be finite"));
        }
        let style = &mut self.state.player.subtitle_style;
        let persisted = match key {
            "outline_width" => {
                style.outline_width = value.clamp(0.0, 10.0);
                style.outline_width.to_string()
            }
            "shadow_depth" => {
                style.shadow_depth = value.clamp(0.0, 10.0);
                style.shadow_depth.to_string()
            }
            "margin_vertical" => {
                style.margin_vertical = value.round().clamp(0.0, 400.0);
                (style.margin_vertical as i64).to_string()
            }
            _ => {
                return Err(CommandError::new(
                    "unknown_subtitle_option",
                    "unknown subtitle option",
                ));
            }
        };
        self.db
            .set_setting(&format!("subtitle.{key}"), Some(&persisted));
        self.apply_subtitle_style();
        Ok(())
    }

    pub(super) fn subtitle_style_switch(
        &mut self,
        key: &str,
        value: bool,
    ) -> Result<(), CommandError> {
        let style = &mut self.state.player.subtitle_style;
        match key {
            "bold" => style.bold = value,
            "override_ass" => style.override_ass = value,
            _ => {
                return Err(CommandError::new(
                    "unknown_subtitle_option",
                    "unknown subtitle option",
                ));
            }
        }
        self.db.set_setting(
            &format!("subtitle.{key}"),
            Some(if value { "true" } else { "false" }),
        );
        self.apply_subtitle_style();
        Ok(())
    }

    pub(super) fn set_subtitle_font_family(&mut self, family: String) {
        let family = family.trim().to_string();
        self.state.player.subtitle_style.font_family = family.clone();
        self.db.set_setting(
            "subtitle.font_family",
            (!family.is_empty()).then_some(family.as_str()),
        );
        self.apply_subtitle_style();
    }

    pub(super) fn attach_subtitle_font_file(
        &mut self,
        source: &MediaSource,
    ) -> Result<(), CommandError> {
        let file_name = self.source_name(source);
        if let Some(path) = bern::files::file_path(&source.url) {
            if let Some(kernel) = self.kernel() {
                if let Err(reason) = kernel.register_subtitle_font_file(&path)
                    && reason != "unsupported"
                {
                    return Err(CommandError::new("subtitle_font_failed", reason));
                }
            }
            let path_str = path.to_string_lossy().into_owned();
            self.subtitle_font_bytes = None;
            self.state.player.subtitle_style.font_file = path_str.clone();
            self.db
                .set_setting("subtitle.font_file", Some(&path_str));
        } else {
            let file = source
                .open()
                .map_err(|error| CommandError::new("subtitle_font_failed", error.message))?;
            let mut bytes = Vec::new();
            file.take(MAX_SUBTITLE_FONT_BYTES)
                .read_to_end(&mut bytes)
                .map_err(|error| CommandError::new("subtitle_font_failed", error.to_string()))?;
            if bytes.is_empty() {
                return Err(CommandError::new("subtitle_font_failed", "字体文件为空"));
            }
            self.subtitle_font_bytes = Some(bytes);
            self.state.player.subtitle_style.font_file = file_name.clone();
            self.db
                .set_setting("subtitle.font_file", Some(&file_name));
        }
        self.apply_subtitle_style();
        self.notify(Notice::SubtitleFontLoaded { file: file_name });
        Ok(())
    }

    pub(super) fn clear_subtitle_custom_font(&mut self) {
        self.subtitle_font_bytes = None;
        self.state.player.subtitle_style.font_family.clear();
        self.state.player.subtitle_style.font_file.clear();
        self.db.set_setting("subtitle.font_family", None);
        self.db.set_setting("subtitle.font_file", None);
        if let Some(kernel) = self.kernel() {
            kernel.clear_subtitle_fonts();
        }
        self.apply_subtitle_style();
        self.notify(Notice::SubtitleFontsCleared);
    }

    pub(super) fn set_gif_duration_seconds(&mut self, seconds: i64) {
        let seconds = seconds.clamp(1, 30);
        self.state.player.gif_duration_seconds = seconds;
        self.db
            .set_setting("player.gif_duration_seconds", Some(&seconds.to_string()));
    }

    pub(super) fn set_gif_quality_mode(&mut self, quality: GifQuality) {
        self.state.player.gif_quality = quality.clone();
        self.db
            .set_setting("player.gif_quality", Some(&format!("{quality:?}")));
    }

    fn export_dir_and_title(&self) -> (std::path::PathBuf, String) {
        let title: String = self
            .state
            .title
            .chars()
            .map(|c| {
                if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                    '_'
                } else {
                    c
                }
            })
            .collect();
        let title = if title.trim().is_empty() {
            "Erika".to_string()
        } else {
            title
        };
        let dir = std::env::var_os("HOME")
            .map(|home| std::path::PathBuf::from(home).join("Pictures/Erika"))
            .or_else(|| bern::storage::cache_dir().map(|dir| dir.join("exports")))
            .unwrap_or_else(std::env::temp_dir);
        (dir, title)
    }

    pub(super) fn start_export_gif(&mut self) -> Result<(), CommandError> {
        self.require_playing()?;
        if self.state.player.exporting_gif {
            return Err(CommandError::new("busy", "正在导出 GIF，请稍候"));
        }
        let Some(kernel) = self.kernel().filter(|_| self.state.video) else {
            return Err(CommandError::new("no_video", "当前没有可导出的视频画面"));
        };
        let start = self.state.elapsed.max(0.0);
        let span = self.state.player.gif_duration_seconds.clamp(1, 30) as f64;
        let end = if self.state.duration > 0.0 {
            (start + span).min(self.state.duration)
        } else {
            start + span
        };
        if end <= start + 0.1 {
            return Err(CommandError::new(
                "invalid_range",
                "当前播放位置接近结尾，无法导出 GIF",
            ));
        }
        let seconds = start as u64;
        let (dir, title) = self.export_dir_and_title();
        let file = format!(
            "{title} {:02}-{:02}-{:02}.gif",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        );
        let output_path = if kernel.is_browser() {
            std::path::PathBuf::from(&file)
        } else {
            let _ = std::fs::create_dir_all(&dir);
            dir.join(&file)
        };
        let high_quality = self.state.player.gif_quality == GifQuality::High;
        self.state.player.exporting_gif = true;
        self.notify(Notice::GifExportStarted);
        in_background(&self.export_inbox, move || {
            let result = kernel.export_gif(output_path, start, end, high_quality);
            vec![ExportDone::Gif(file, result)]
        });
        Ok(())
    }

    pub(super) fn start_export_diagnostics(&mut self) -> Result<(), CommandError> {
        let Some(kernel) = self.kernel().or_else(|| self.kernel.clone()) else {
            return Err(CommandError::new("no_kernel", "播放内核不可用"));
        };
        let (dir, _) = self.export_dir_and_title();
        let file = format!("erika-diagnostics-{}.json", erika_store::now());
        let output_path = if kernel.is_browser() {
            std::path::PathBuf::from(&file)
        } else {
            let _ = std::fs::create_dir_all(&dir);
            dir.join(&file)
        };
        in_background(&self.export_inbox, move || {
            let result = kernel.export_diagnostics(output_path);
            vec![ExportDone::Diagnostics(file, result)]
        });
        Ok(())
    }

    pub(super) fn take_export_results(&mut self) {
        let done: Vec<ExportDone> = {
            let mut inbox = self
                .export_inbox
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            std::mem::take(&mut *inbox)
        };
        for item in done {
            match item {
                ExportDone::Gif(file, result) => {
                    self.state.player.exporting_gif = false;
                    match result {
                        Ok(()) => self.notify(Notice::GifExported { file }),
                        Err(reason) => self.notify(Notice::OperationFailed { reason }),
                    }
                }
                ExportDone::Diagnostics(file, result) => match result {
                    Ok(summary) => {
                        if !summary.is_empty() {
                            self.state.player.diagnostics_summary = summary;
                        }
                        self.notify(Notice::DiagnosticsExported { file });
                    }
                    Err(reason) => self.notify(Notice::OperationFailed { reason }),
                },
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::kernel::Kernel;
    use erika::Commands;
    use std::sync::Mutex;

    #[test]
    fn android_content_urls_open_native_kernel_without_simulating() {
        let url = "content://com.android.externalstorage.documents/tree/primary%3AAnime/document/primary%3AAnime%2F01.mp4";
        assert!(playable(url, false));
        assert!(!playable(url, true));

        let kernel = Arc::new(FakeKernel::default());
        let mut e = ErikaEngine::default();
        e.kernel = Some(kernel.clone());
        e.open_file(MediaSource::new(url)).unwrap();
        assert!(
            e.state.video,
            "content:// must use the native kernel, not simulated playback"
        );
        let opens = kernel.opens.lock().unwrap();
        assert_eq!(opens.len(), 1);
        assert_eq!(opens[0].0, url);
    }

    #[test]
    fn source_notes_classify_logical_addresses() {
        for url in [
            "file:///Videos/movie.mkv",
            "blob:https://example.invalid/local-video",
            "content://media/external/video/71",
        ] {
            assert_eq!(source_note(&MediaSource::new(url)), PlayingNote::LocalFile);
        }
        for url in [
            "https://example.invalid/movie.mkv",
            "http://example.invalid/movie.mp4",
            "erika-source://2/opaque-item",
        ] {
            assert_eq!(source_note(&MediaSource::new(url)), PlayingNote::Link);
        }
    }

    fn playing() -> ErikaEngine {
        let mut e = ErikaEngine::default();
        e.play(
            "葬送的芙莉莲".into(),
            4,
            still(),
            0.35,
            MediaSource::new("file:///Videos/frieren-04.mkv"),
            false,
        )
        .unwrap();
        e
    }
    #[test]
    fn seeking_clamps_and_never_toggles_pause() {
        let mut e = playing();
        e.toggle_pause().unwrap();
        e.skip(10.0).unwrap();
        assert!(e.state.paused);
        assert_eq!(e.state.elapsed.floor(), 8.0 * 60.0 + 39.0);
        e.skip(-10000.0).unwrap();
        assert_eq!(e.state.progress, 0.0);
        e.seek(2.0).unwrap();
        assert_eq!(e.state.progress, 1.0);
        assert!(e.seek(f64::NAN).is_err());
    }
    #[test]
    fn clock_obeys_pause_rate_and_end_policy() {
        let mut e = playing();
        e.seek(0.0).unwrap();
        e.set_speed(PlaybackSpeed::Double).unwrap();
        e.player_tick().unwrap();
        assert!((e.state.progress * LENGTH - 0.5).abs() < 0.001);
        e.toggle_pause().unwrap();
        let position = e.state.progress;
        e.player_tick().unwrap();
        assert_eq!(position, e.state.progress);
        e.toggle_pause().unwrap();
        e.seek(1.0).unwrap();
        e.player_tick().unwrap();
        // A single source has no invented following episode.
        assert_eq!(e.state.player.episode, 4);
        assert!(e.state.paused);
        assert!(e.select_episode(12).is_err());
    }
    #[test]
    fn panels_and_episode_boundaries_preserve_the_player() {
        let mut e = playing();
        e.player_panel(true).unwrap();
        assert!(e.state.expanded);
        assert!(e.select_episode(13).is_err());
        assert_eq!(e.state.player.episode, 4);
        e.minimize().unwrap();
        assert!(!e.state.player.panel);
        e.expand().unwrap();
        assert!(e.state.expanded);
        e.open_file(MediaSource::new("file:///video.mp4")).unwrap();
        assert!(!e.state.player.episodes);
        assert!(e.change_episode(1).is_err());
    }
    #[test]
    fn simulated_media_has_no_subtitles() {
        let mut e = playing();
        assert!(e.state.player.subtitle_tracks.is_empty());
        assert_eq!(
            (
                e.state.player.subtitle_track,
                e.state.player.subtitle_name.as_str()
            ),
            (-1, "")
        );
        assert_eq!(
            e.select_subtitle_track(1).unwrap_err().code,
            "no_such_track"
        );
        e.select_subtitle_track(-1).unwrap();
        e.select_audio_track(2).unwrap();
        assert_eq!(e.state.player.audio_name, "中文配音 · AAC 2.0");
        assert_eq!(e.select_audio_track(-1).unwrap_err().code, "no_such_track");
    }

    /// Records what the engine asks and answers with `playback`.
    #[derive(Default)]
    pub(crate) struct FakeKernel {
        calls: Mutex<Vec<String>>,
        pub(crate) playback: Mutex<Playback>,
        pub(crate) opens: Mutex<Vec<(String, f64, Vec<(String, String)>)>>,
        pub(crate) entries: Mutex<Vec<Option<bern::Entry>>>,
        pub(crate) engine_config: Mutex<PlaybackEngineConfig>,
        pub(crate) allow_remove_subtitle: Mutex<bool>,
        results: Mutex<Vec<crate::kernel::OperationResult>>,
    }

    impl FakeKernel {
        fn call(&self, call: String) {
            self.calls.lock().unwrap().push(call);
        }
        fn calls(&self) -> Vec<String> {
            std::mem::take(&mut *self.calls.lock().unwrap())
        }
    }

    impl Kernel for FakeKernel {
        fn ready(&self) -> bool {
            true
        }
        fn prepare_source_from(
            &self,
            _url: &str,
            entry: Option<bern::Entry>,
        ) -> Result<(), String> {
            self.entries.lock().unwrap().push(entry);
            Ok(())
        }
        fn open_with_headers(
            &self,
            url: &str,
            start: f64,
            headers: Vec<(String, String)>,
        ) -> Result<(), String> {
            self.opens
                .lock()
                .unwrap()
                .push((url.into(), start, headers));
            self.open(url, start);
            Ok(())
        }
        fn open(&self, url: &str, start: f64) {
            self.call(format!("open {url} {start}"))
        }
        fn play(&self) {
            self.call("play".into())
        }
        fn pause(&self) {
            self.call("pause".into())
        }
        fn seek(&self, seconds: f64) {
            self.call(format!("seek {seconds}"))
        }
        fn set_volume(&self, volume: f64) {
            self.call(format!("volume {volume}"))
        }
        fn set_rate(&self, rate: f64) {
            self.call(format!("rate {rate}"))
        }
        fn set_engine_config(&self, config: &PlaybackEngineConfig) {
            *self.engine_config.lock().unwrap() = config.clone();
        }
        fn select_audio(&self, id: i64) {
            self.call(format!("audio {id}"))
        }
        fn select_subtitle(&self, id: Option<i64>) {
            self.call(format!("subtitle {id:?}"))
        }
        fn add_subtitle(&self, url: &str) {
            self.call(format!("add {url}"))
        }
        fn remove_subtitle(&self, id: i64) -> Result<(), String> {
            if *self.allow_remove_subtitle.lock().unwrap() {
                self.call(format!("remove_subtitle {id}"));
                Ok(())
            } else {
                Err("unsupported".into())
            }
        }
        fn set_subtitle_scale(&self, scale: f64) {
            self.call(format!("scale {scale}"))
        }
        fn set_subtitle_supersampling(&self, enabled: bool) {
            self.call(format!("subtitle supersampling {enabled}"))
        }
        fn set_enhancement(&self, enhancement: crate::kernel::UpscalerTarget) {
            self.call(format!("enhance {enhancement:?}"))
        }
        fn set_filter(&self, filter: crate::kernel::FilterTarget) {
            self.call(format!("filter {filter:?}"))
        }
        fn set_danmaku(&self, config: &crate::kernel::DanmakuConfig) {
            self.call(format!(
                "danmaku {} {} {} {} {} {}",
                config.enabled,
                config.opacity,
                config.font_size,
                config.area,
                config.scroll_seconds,
                config.delay
            ))
        }
        fn add_danmaku(&self, name: &str, contents: &str) -> Result<usize, String> {
            self.call(format!("add danmaku {name}"));
            contents.parse::<usize>().map_err(|error| error.to_string())
        }
        fn send_danmaku(&self, text: &str, rgb: u32) {
            self.call(format!("send {text} {rgb:06x}"))
        }
        fn capture(&self, path: &std::path::Path, width: Option<u32>) {
            self.call(format!("capture {} {width:?}", path.display()))
        }
        fn close(&self) {
            self.call("close".into())
        }
        fn playback(&self) -> Playback {
            self.playback.lock().unwrap().clone()
        }
        fn take_results(&self) -> Vec<crate::kernel::OperationResult> {
            std::mem::take(&mut *self.results.lock().unwrap())
        }
    }

    fn with_kernel() -> (ErikaEngine, Arc<FakeKernel>) {
        let kernel = Arc::new(FakeKernel::default());
        let mut engine = ErikaEngine::default();
        engine.kernel = Some(kernel.clone());
        (engine, kernel)
    }

    #[test]
    fn mounted_remote_playback_keeps_keys_out_of_history_and_resolves_again_on_resume() {
        let (mut e, kernel) = with_kernel();
        e.state.preferences.auto_match = false;
        e.state.features.danmaku = false;
        let base = "https://media.example.invalid/proxy";
        let logical = format!("{base}/api/v1/stream/id/video-1");
        let source =
            e.db.add_source("dandanplay", "客厅", base, "movie")
                .unwrap();
        let setting = erika_store::portable::dandanplay_token_setting(source);
        e.db.set_setting(&setting, Some("fake-key-one"));
        let file =
            e.db.saw(
                source,
                &logical,
                100,
                0,
                Some(&erika_store::Fingerprint {
                    md5: "f".repeat(32),
                    size: 100,
                }),
            )
            .unwrap();
        e.open_file_named(
            MediaSource::new(&logical),
            Some("来源文件名.mp4".into()),
            None,
        );
        assert_eq!(e.state.title, "来源文件名.mp4");
        assert_eq!(e.file, Some(file));
        assert_eq!(e.current_source().unwrap().url, logical);
        assert_eq!(
            kernel.opens.lock().unwrap()[0].0,
            format!("{logical}?token=fake-key-one")
        );
        assert!(!e.plugin_media().to_string().contains("fake-key"));
        *kernel.playback.lock().unwrap() = Playback {
            source: e.source.as_ref().map(|s| s.url.clone()),
            loaded: true,
            playing: true,
            position: 25.,
            duration: Some(100.),
            ..Default::default()
        };
        e.player_tick().unwrap();
        e.return_to_frame().unwrap();
        assert_eq!(e.db.recents(10)[0].url, logical);
        assert_eq!(e.db.progress(file), Some((25., 100.)));
        assert!(!format!("{:?}", e.state.recents).contains("fake-key"));
        assert!(e.db.entries(None).iter().all(|a| !a.url.contains("token=")));

        e.db.set_setting(&setting, Some("fake-key-two"));
        e.continue_last().unwrap();
        assert_eq!(
            kernel.opens.lock().unwrap().last().unwrap().0,
            format!("{logical}?token=fake-key-two")
        );
        assert_eq!(e.state.elapsed, 25.);
        assert_eq!(e.state.title, "来源文件名");
        assert_eq!(e.file, Some(file));
        assert!(
            e.queue
                .iter()
                .all(|item| !item.source.url.contains("token="))
        );
        e.db.remove_source(source);
        assert!(e.remote_transport(&MediaSource::new(&logical)).is_none());
    }

    #[test]
    fn mounted_remote_without_a_kernel_does_not_simulate_playback() {
        let mut e = ErikaEngine::default();
        e.state.preferences.auto_match = false;
        let base = "https://media.example.invalid";
        e.db.add_source("dandanplay", "客厅", base, "movie")
            .unwrap();
        e.open_file(MediaSource::new(format!("{base}/api/v1/stream/id/video")))
            .unwrap();
        assert!(!e.state.video);
        assert!(e.state.paused);
        e.player_tick().unwrap();
        assert_eq!(e.state.elapsed, 0.);
        assert!(e.db.recents(10).is_empty());
    }

    #[test]
    fn subtitle_quality_is_independent_from_picture_enhancement_and_saved() {
        let (mut e, kernel) = with_kernel();
        assert_eq!(e.state.player.enhancement, "off");
        assert!(e.state.player.subtitle_supersampling);
        e.open_file(MediaSource::new("file:///Videos/a.mkv"))
            .unwrap();
        let calls = kernel.calls();
        assert!(calls.contains(&"enhance Off".to_string()));
        assert!(calls.contains(&"subtitle supersampling true".to_string()));

        e.set_subtitle_supersampling(false).unwrap();
        assert_eq!(kernel.calls(), ["subtitle supersampling false"]);
        assert_eq!(
            e.db.setting("subtitle_supersampling").as_deref(),
            Some("false")
        );
        e.open_file(MediaSource::new("file:///Videos/b.mkv"))
            .unwrap();
        assert!(!e.state.player.subtitle_supersampling);
        assert!(
            kernel
                .calls()
                .contains(&"subtitle supersampling false".to_string())
        );
        e.set_subtitle_supersampling(true).unwrap();
        assert_eq!(
            e.db.setting("subtitle_supersampling").as_deref(),
            Some("true")
        );
    }

    #[test]
    fn files_play_through_the_kernel_and_follow_what_it_reports() {
        let (mut e, kernel) = with_kernel();
        e.open_file(MediaSource::new("file:///Videos/%E5%BD%B1.mkv"))
            .unwrap();
        assert!(e.state.video && e.state.playing);
        let calls = kernel.calls();
        let open = calls
            .iter()
            .position(|call| call == "open file:///Videos/%E5%BD%B1.mkv 0")
            .unwrap();
        assert_eq!(calls[open + 1..], ["volume 0.7"]);
        *kernel.playback.lock().unwrap() = Playback {
            loaded: true,
            playing: true,
            position: 30.0,
            duration: Some(120.0),
            subtitle_tracks: vec![Track {
                id: 3,
                name: "简体中文 · ASS".into(),
                external: false,
                language: Some("chi".into()),
                url: None,
            }],
            subtitle_track: Some(3),
            audio_tracks: vec![Track {
                id: 1,
                name: "JPN · OPUS".into(),
                external: false,
                language: Some("jpn".into()),
                url: None,
            }],
            audio_track: Some(1),
            video: "HEVC · 1080p".into(),
            ..Playback::default()
        };
        e.player_tick().unwrap();
        assert_eq!(
            (e.state.elapsed, e.state.duration, e.state.progress),
            (30.0, 120.0, 0.25)
        );
        assert!(!e.state.paused);
        assert_eq!(e.state.player.subtitle_name, "简体中文 · ASS");
        assert_eq!(e.state.player.audio_name, "JPN · OPUS");
        // A pause holds until the kernel reports it.
        e.toggle_pause().unwrap();
        let calls = kernel.calls();
        assert_eq!(calls[0], "pause");
        assert!(calls[1].starts_with("capture ") && calls[1].ends_with(".png Some(480)"));
        e.player_tick().unwrap();
        assert!(e.state.paused);
        e.skip(10.0).unwrap();
        assert_eq!(kernel.calls(), ["seek 40"]);
        e.player_tick().unwrap();
        assert_eq!(e.state.elapsed, 40.0);
        e.select_subtitle_track(-1).unwrap();
        e.set_player_number("volume".into(), 0.4).unwrap();
        e.set_speed(PlaybackSpeed::Double).unwrap();
        assert_eq!(kernel.calls(), ["subtitle None", "volume 0.4", "rate 2"]);
        kernel.playback.lock().unwrap().ended = true;
        e.player_tick().unwrap();
        assert!(e.state.paused && e.state.progress == 1.0);
        // Back in the empty frame, the file plays on from where it was.
        e.return_to_frame().unwrap();
        assert!(!e.state.video);
        assert_eq!(kernel.calls(), ["close"]);
        assert_eq!(
            e.state.recents[0].source,
            Some(MediaSource::new("file:///Videos/%E5%BD%B1.mkv"))
        );
    }

    #[test]
    fn the_first_picture_becomes_the_still() {
        let (mut e, kernel) = with_kernel();
        e.open_file(MediaSource::new("file:///Videos/a.mkv"))
            .unwrap();
        kernel.calls();
        let sample = e.state.still.clone();
        *kernel.playback.lock().unwrap() = Playback {
            loaded: true,
            playing: true,
            picture: true,
            position: 1.0,
            ..Playback::default()
        };
        e.player_tick().unwrap();
        assert!(kernel.calls().is_empty(), "not during the fade-in");
        kernel.playback.lock().unwrap().position = 3.5;
        e.player_tick().unwrap();
        let calls = kernel.calls();
        let path = calls[0]
            .strip_prefix("capture ")
            .unwrap()
            .trim_end_matches(" Some(480)")
            .to_string();
        // Asked once, until the kernel has written it.
        e.player_tick().unwrap();
        assert!(kernel.calls().is_empty());
        assert_eq!(e.state.still, sample);
        kernel.playback.lock().unwrap().still = Some(path.clone().into());
        e.player_tick().unwrap();
        assert_eq!(e.state.still, MediaSource::file(&path));
        // The recent videos show it while it is there.
        std::fs::create_dir_all(std::path::Path::new(&path).parent().unwrap()).unwrap();
        std::fs::write(&path, b"png").unwrap();
        e.return_to_frame().unwrap();
        assert_eq!(e.state.recents[0].still, MediaSource::file(&path));
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn recent_videos_and_where_each_file_stopped_are_kept() {
        let (mut e, kernel) = with_kernel();
        assert!(e.state.recents.is_empty());
        assert_eq!(e.return_to_frame().unwrap_err().code, "nothing_playing");
        assert_eq!(e.continue_last().unwrap_err().code, "no_such_recent");
        let dir = std::env::temp_dir().join(format!("erika-history-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["one", "two", "three", "four"] {
            std::fs::write(dir.join(format!("{name}.mkv")), name).unwrap();
        }
        let play = |e: &mut ErikaEngine, name: &str, position: f64| {
            e.open_file(MediaSource::file(dir.join(name))).unwrap();
            *kernel.playback.lock().unwrap() = Playback {
                loaded: true,
                playing: true,
                position,
                duration: Some(1440.0),
                ..Playback::default()
            };
            e.player_tick().unwrap();
            e.return_to_frame().unwrap();
        };
        for name in ["one.mkv", "two.mkv", "three.mkv", "four.mkv"] {
            play(&mut e, name, 600.0);
        }
        // The newest first, and no more than three.
        let names: Vec<_> = e
            .state
            .recents
            .iter()
            .map(|recent| recent.name.as_str())
            .collect();
        assert_eq!(names, ["four.mkv", "three.mkv", "two.mkv"]);
        assert_eq!(e.state.recents[0].progress, 600.0 / 1440.0);
        assert_eq!(e.state.recents[0].remaining, 840.0);
        // Played again, it picks up where it stopped and moves to the front.
        kernel.calls();
        e.play_recent("two.mkv".into()).unwrap();
        assert_eq!(e.state.elapsed, 600.0);
        assert!(
            kernel
                .calls()
                .iter()
                .any(|call| call.starts_with("open ") && call.ends_with(" 600"))
        );
        e.player_tick().unwrap();
        e.return_to_frame().unwrap();
        assert_eq!(e.state.recents[0].name, "two.mkv");
        // A copy of a file is the same file: it picks up there too.
        std::fs::write(dir.join("copy.mkv"), "two").unwrap();
        kernel.calls();
        e.open_file(MediaSource::file(dir.join("copy.mkv")))
            .unwrap();
        assert_eq!(e.state.elapsed, 600.0);
        e.player_tick().unwrap();
        e.close_player().unwrap();
        assert_eq!(
            e.play_recent("gone.mkv".into()).unwrap_err().code,
            "no_such_recent"
        );
        e.continue_last().unwrap();
        assert_eq!(e.state.title, "copy");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn screenshots_are_saved_at_the_videos_size_and_named_after_the_moment() {
        let (mut e, kernel) = with_kernel();
        e.open_file(MediaSource::new("file:///Videos/a%3Ab.mkv"))
            .unwrap();
        *kernel.playback.lock().unwrap() = Playback {
            loaded: true,
            position: 3725.0,
            duration: Some(4000.0),
            ..Playback::default()
        };
        e.player_tick().unwrap();
        kernel.calls();
        e.screenshot().unwrap();
        let call = kernel.calls().pop().unwrap();
        assert!(
            call.ends_with("/Pictures/Erika/a_b.mkv 01-02-05.png None"),
            "{call}"
        );
        assert_eq!(e.state.notice, None);
        let path = std::path::PathBuf::from("/Pictures/Erika/a_b.mkv 01-02-05.png");
        kernel
            .results
            .lock()
            .unwrap()
            .push(crate::kernel::OperationResult {
                source: e.source.as_ref().map(|s| s.url.clone()),
                operation: crate::kernel::Operation::Screenshot(path.clone()),
                result: Ok(()),
            });
        e.player_tick().unwrap();
        assert_eq!(
            e.state.notice,
            Some(Notice::ScreenshotSaved {
                file: path.to_string_lossy().into_owned()
            })
        );
        kernel
            .results
            .lock()
            .unwrap()
            .push(crate::kernel::OperationResult {
                source: None,
                operation: crate::kernel::Operation::Screenshot(path),
                result: Err("disk full".into()),
            });
        e.player_tick().unwrap();
        assert_eq!(
            e.state.notice,
            Some(Notice::OperationFailed {
                reason: "disk full".into()
            })
        );
    }

    #[test]
    fn gesture_volume_previews_without_persisting_until_committed() {
        let (mut e, _) = with_kernel();
        e.set_player_number("volume".into(), 0.4).unwrap();
        for value in [0.5, 0.7, 1.5] {
            e.preview_player_volume(value).unwrap();
            assert_eq!(e.db.setting("player.volume").as_deref(), Some("0.4"));
        }
        assert_eq!(e.state.player.volume, 1.0);
        assert_eq!(e.state.player.volume_percent, 100);
        assert!(e.preview_player_volume(f64::NAN).is_err());
        assert!(e.preview_player_volume(f64::INFINITY).is_err());
        assert_eq!(e.state.player.volume, 1.0);
        e.set_player_number("volume".into(), 0.7).unwrap();
        assert_eq!(e.db.setting("player.volume").as_deref(), Some("0.7"));
    }

    #[test]
    fn slider_readouts_match_units_and_clamped_settings() {
        let (mut e, _) = with_kernel();
        assert_eq!(e.state.player.volume_percent, 70);
        assert_eq!(e.state.player.subtitle_scale_percent, 100);
        assert_eq!(e.state.danmaku_settings.opacity_percent, 80);
        assert_eq!(e.state.danmaku_settings.font_points, "29.0");
        assert_eq!(e.state.danmaku_settings.scroll_seconds, "10.0");
        assert_eq!(e.state.danmaku_settings.delay_seconds, "0.0");
        e.set_player_number("volume".into(), 2.0).unwrap();
        e.set_player_number("subtitle_size".into(), 0.0).unwrap();
        assert_eq!(e.state.player.volume_percent, 100);
        assert_eq!(e.state.player.subtitle_scale_percent, 50);
        e.set_player_number("subtitle_size".into(), 1.0).unwrap();
        assert_eq!(e.state.player.subtitle_scale_percent, 150);
        e.set_danmaku_number("opacity".into(), 0.29).unwrap();
        e.set_danmaku_number("font_size".into(), 0.29).unwrap();
        e.set_danmaku_number("speed".into(), 1.0).unwrap();
        e.set_danmaku_number("delay".into(), -2.5).unwrap();
        assert_eq!(e.state.danmaku_settings.opacity_percent, 29);
        assert_eq!(e.state.danmaku_settings.font_points, "25.8");
        assert_eq!(e.state.danmaku_settings.scroll_seconds, "6.0");
        assert_eq!(e.state.danmaku_settings.delay_seconds, "2.5");
        assert_eq!(e.danmaku_config().delay, -2.5);
    }

    #[test]
    fn real_chapters_seek_and_skip_to_interval_ends_without_toggling_pause() {
        use crate::kernel::Chapter;
        let (mut e, kernel) = with_kernel();
        e.open_file(MediaSource::new("file:///Videos/chapters.mkv"))
            .unwrap();
        kernel.calls();
        let playback = Playback {
            loaded: true,
            playing: true,
            duration: Some(100.0),
            position: 12.0,
            chapters: vec![
                Chapter {
                    title: "Prologue".into(),
                    start: 0.0,
                    end: None,
                },
                Chapter {
                    title: "OP".into(),
                    start: 10.0,
                    end: None,
                },
                Chapter {
                    title: "Part A".into(),
                    start: 30.0,
                    end: None,
                },
                Chapter {
                    title: "ED".into(),
                    start: 90.0,
                    end: Some(100.0),
                },
            ],
            ..Playback::default()
        };
        e.follow(playback.clone());
        assert_eq!(e.state.player.chapters[1].at, 0.1);
        assert_eq!(e.state.player.current_chapter, 1);
        assert_eq!(e.state.player.skip_kind, SkipKind::Opening);
        e.skip_segment().unwrap();
        assert_eq!(kernel.calls(), ["seek 30"]);
        assert_eq!(e.state.elapsed, 30.0);
        assert!(!e.state.paused);
        assert_eq!(e.state.player.skip_kind, SkipKind::None);
        // A click outside OP/ED is a no-op, never the former +85 seconds.
        e.skip_segment().unwrap();
        assert!(kernel.calls().is_empty());
        e.state.paused = true;
        e.seek_chapter(3).unwrap();
        assert_eq!(kernel.calls(), ["seek 90"]);
        assert!(e.state.paused);
        assert_eq!(e.state.player.skip_kind, SkipKind::Ending);
        e.skip_segment().unwrap();
        assert_eq!(kernel.calls(), ["seek 99.5"]);
        assert_eq!(e.state.player.skip_kind, SkipKind::None);
        assert!(e.seek_chapter(20).is_err());
        assert!(kernel.calls().is_empty());
        e.seek_chapter(1).unwrap();
        kernel.calls();
        e.set_skip_intro(false).unwrap();
        assert_eq!(e.db.setting("skip_segments").as_deref(), Some("false"));
        e.skip_segment().unwrap();
        assert!(kernel.calls().is_empty());
        e.set_skip_intro(true).unwrap();
        assert_eq!(e.state.player.skip_kind, SkipKind::Opening);
        // A new source clears metadata immediately, and rejects a late old report.
        e.open_file(MediaSource::new("file:///Videos/plain.mkv"))
            .unwrap();
        assert!(!e.state.player.has_chapters);
        e.follow(Playback {
            source: Some("file:///Videos/chapters.mkv".into()),
            ..playback
        });
        assert!(!e.state.player.has_chapters);
        e.follow(Playback {
            loaded: true,
            duration: Some(60.0),
            ..Playback::default()
        });
        assert!(e.state.player.chapters.is_empty());
        assert_eq!(e.state.player.skip_kind, SkipKind::None);
    }

    #[test]
    fn delayed_duration_repositions_chapters_and_preserves_post_credit_content() {
        use crate::kernel::Chapter;
        let (mut e, kernel) = with_kernel();
        e.open_file(MediaSource::new("file:///Videos/chapters.mkv"))
            .unwrap();
        kernel.calls();
        let playback = Playback {
            loaded: true,
            position: 92.0,
            chapters: vec![
                Chapter {
                    title: "ED".into(),
                    start: 90.0,
                    end: Some(200.0),
                },
                Chapter {
                    title: "Preview".into(),
                    start: 95.0,
                    end: None,
                },
            ],
            ..Playback::default()
        };
        e.follow(playback.clone());
        assert_eq!(e.state.player.chapters[0].at, 0.0);
        e.follow(Playback {
            duration: Some(100.0),
            ..playback
        });
        assert_eq!(e.state.player.chapters[0].at, 0.9);
        e.skip_segment().unwrap();
        assert_eq!(kernel.calls(), ["seek 95"]);
        assert_eq!(e.state.player.current_chapter, 1);
        assert_eq!(e.state.player.skip_kind, SkipKind::None);
        e.close_player().unwrap();
        assert!(e.state.player.chapters.is_empty());
    }

    #[test]
    fn danmaku_settings_reach_the_kernel_in_its_terms() {
        let (mut e, kernel) = with_kernel();
        e.open_file(MediaSource::new("file:///Videos/a.mkv"))
            .unwrap();
        let calls = kernel.calls();
        let open = calls
            .iter()
            .position(|call| call.starts_with("open "))
            .unwrap();
        // Before the media opens: 80% opacity, 29 points, half the height,
        // 10 seconds across, no delay.
        assert!(
            calls[..open].contains(&"danmaku true 0.8 29 0.5 10 0".to_string()),
            "{calls:?}"
        );
        e.set_danmaku_number("speed".into(), 1.0).unwrap();
        e.set_danmaku_number("delay".into(), -2.5).unwrap();
        e.set_danmaku_area(DanmakuArea::Full).unwrap();
        e.set_preference("show_danmaku".into(), false).unwrap();
        assert_eq!(
            kernel.calls(),
            [
                "danmaku true 0.8 29 0.5 6 0",
                "danmaku true 0.8 29 0.5 6 -2.5",
                "danmaku true 0.8 29 1 6 -2.5",
                "danmaku false 0.8 29 1 6 -2.5",
            ]
        );
        assert_eq!(
            e.set_danmaku_switch("block_colored".into(), true)
                .unwrap_err()
                .code,
            "unknown_danmaku_option"
        );
        e.set_danmaku_switch("block_top".into(), true).unwrap();
        assert!(e.state.danmaku_settings.block_top);
        // Manual opacity changes still reach the renderer.
        e.set_danmaku_number("opacity".into(), 0.5).unwrap();
        assert_eq!(e.danmaku_config().opacity, 0.5);
        assert!(
            kernel
                .calls()
                .contains(&"danmaku false 0.5 29 1 6 -2.5".to_string())
        );
    }

    #[test]
    fn danmaku_offset_moves_in_steps_and_takes_exact_seconds() {
        let (mut e, kernel) = with_kernel();
        e.shift_danmaku_offset(-5.0).unwrap();
        e.shift_danmaku_offset(-5.0).unwrap();
        e.shift_danmaku_offset(-5.0).unwrap();
        assert_eq!(e.state.danmaku_settings.delay, -15.0);
        assert_eq!(e.state.danmaku_settings.delay_seconds, "15.0");
        assert_eq!(e.danmaku_config().delay, -15.0);
        e.set_danmaku_offset(0.0).unwrap();
        assert_eq!(e.state.danmaku_settings.delay, 0.0);
        // Plugins set exact offsets, up to ten minutes either way.
        e.set_danmaku_offset(91.25).unwrap();
        assert_eq!(e.danmaku_config().delay, 91.25);
        e.set_danmaku_offset(1e6).unwrap();
        assert_eq!(e.state.danmaku_settings.delay, 600.0);
        assert!(e.set_danmaku_offset(f64::NAN).is_err());
        assert!(e.shift_danmaku_offset(f64::INFINITY).is_err());
        e.set_danmaku_offset(-90.0).unwrap();
        e.state.danmaku_settings = danmaku::initial();
        e.restore_playback_preferences();
        assert_eq!(e.state.danmaku_settings.delay, -90.0);
        assert!(kernel.calls().iter().all(|call| !call.starts_with("send")));
    }

    #[test]
    fn random_danmaku_colors_are_saved_and_reach_the_kernel() {
        let (mut e, _) = with_kernel();
        assert!(!e.danmaku_config().random_colors);
        e.set_danmaku_switch("random_colors".into(), true).unwrap();
        assert!(e.state.danmaku_settings.random_colors);
        assert!(e.danmaku_config().random_colors);
        assert_eq!(
            e.db.setting("danmaku.random_colors").as_deref(),
            Some("true")
        );
        e.state.danmaku_settings = danmaku::initial();
        e.restore_playback_preferences();
        assert!(e.danmaku_config().random_colors);
    }

    #[test]
    fn the_composer_color_comes_from_its_chips_hex_and_plugins() {
        let (mut e, _) = with_kernel();
        let rgb = |e: &ErikaEngine| -> Vec<i64> {
            e.state
                .player
                .danmaku_colors
                .iter()
                .map(|color| color.rgb)
                .collect()
        };
        assert_eq!(
            rgb(&e),
            [0xFFFFFF, 0x000000, 0xFFFF00, 0x04CD00, 0xFE0502, 0x4266BE]
        );
        assert_eq!(e.state.player.danmaku_color, 0xFFFFFF);
        assert!(!e.state.player.danmaku_hex_input);
        e.set_danmaku_color(0xFE0502).unwrap();
        assert_eq!(e.state.player.danmaku_color, 0xFE0502);
        assert_eq!(
            e.set_danmaku_color(0x1000000).unwrap_err().code,
            "invalid_color"
        );
        assert_eq!(e.set_danmaku_color(-1).unwrap_err().code, "invalid_color");
        e.set_danmaku_color_hex("#89d5ff".into()).unwrap();
        assert_eq!(e.state.player.danmaku_color, 0x89D5FF);
        assert_eq!(
            e.set_danmaku_color_hex("蓝色".into()).unwrap_err().code,
            "invalid_color"
        );

        e.set_plugin_danmaku_colors(&[0x89D5FF, 0xFFFFFF], true);
        assert_eq!(rgb(&e).len(), 7);
        assert_eq!(e.state.player.danmaku_colors[6].label, "#89D5FF");
        assert!(e.state.player.danmaku_hex_input);
        assert_eq!(e.state.player.danmaku_color, 0x89D5FF);
        // Without the plugin, a color the composer no longer offers is reset.
        e.set_plugin_danmaku_colors(&[], false);
        assert_eq!(rgb(&e).len(), 6);
        assert!(!e.state.player.danmaku_hex_input);
        assert_eq!(e.state.player.danmaku_color, 0xFFFFFF);
    }

    #[test]
    fn high_resolution_danmaku_is_saved_and_independent_from_layout() {
        let (mut e, _) = with_kernel();
        assert!(e.state.danmaku_settings.supersampling);
        let original = e.danmaku_config();
        e.set_danmaku_switch("supersampling".into(), false).unwrap();
        assert!(!e.danmaku_config().supersampling);
        assert_eq!(
            e.db.setting("danmaku_supersampling").as_deref(),
            Some("false")
        );
        assert_eq!(e.danmaku_config().font_size, original.font_size);
        assert_eq!(e.danmaku_config().scroll_seconds, original.scroll_seconds);
        e.open_file(MediaSource::new("file:///Videos/a.mkv"))
            .unwrap();
        assert!(!e.danmaku_config().supersampling);
        e.set_danmaku_switch("supersampling".into(), true).unwrap();
        assert!(e.danmaku_config().supersampling);
        assert_eq!(
            e.db.setting("danmaku_supersampling").as_deref(),
            Some("true")
        );
    }

    #[test]
    fn danmaku_files_are_mounted_by_hand_and_from_beside_the_video() {
        let dir = std::env::temp_dir().join(format!("erika-danmaku-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // The fake kernel takes a file's text as its number of comments.
        std::fs::write(dir.join("ep.xml"), "120").unwrap();
        std::fs::write(dir.join("more.json"), "30").unwrap();
        std::fs::write(dir.join("broken.xml"), "not danmaku").unwrap();
        let (mut e, kernel) = with_kernel();
        e.mount_danmaku(MediaSource::file(dir.join("more.json")))
            .unwrap();
        assert_eq!(e.state.notice, Some(Notice::DanmakuNeedsVideo));
        e.open_file(MediaSource::file(dir.join("ep.mkv"))).unwrap();
        assert!(kernel.calls().contains(&"add danmaku ep.xml".to_string()));
        assert_eq!(
            (
                e.state.player.danmaku_source.as_str(),
                e.state.player.danmaku_count
            ),
            ("ep.xml", 120)
        );
        e.mount_danmaku(MediaSource::file(dir.join("more.json")))
            .unwrap();
        assert_eq!(
            e.state.notice,
            Some(Notice::DanmakuMounted {
                file: "more.json".into(),
                count: 30
            })
        );
        assert_eq!(
            (
                e.state.player.danmaku_source.as_str(),
                e.state.player.danmaku_count
            ),
            ("ep.xml、more.json", 150)
        );
        e.mount_danmaku(MediaSource::file(dir.join("broken.xml")))
            .unwrap();
        assert_eq!(
            e.state.notice,
            Some(Notice::DanmakuUnreadable {
                file: "broken.xml".into()
            })
        );
        // Another video starts without them.
        e.open_file(MediaSource::new("file:///Videos/b.mkv"))
            .unwrap();
        assert_eq!(
            (
                e.state.player.danmaku_source.as_str(),
                e.state.player.danmaku_count
            ),
            ("", 0)
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_users_danmaku_shows_through_the_kernel() {
        let (mut e, kernel) = with_kernel();
        e.open_file(MediaSource::new("file:///Videos/a.mkv"))
            .unwrap();
        kernel.calls();
        assert!(e.send_danmaku("  前方高能  ".into()).is_err());
        assert!(kernel.calls().is_empty());
        assert_eq!(e.state.player.danmaku_text, "  前方高能  ");
        e.send_own_danmaku("  前方高能  ", 0xFFFF00);
        assert_eq!(kernel.calls(), ["send 前方高能 ffff00"]);
    }

    fn combined_media(
        e: &mut ErikaEngine,
    ) -> (
        i64,
        erika_catalog::FileBinding,
        Vec<erika_catalog::MediaNode>,
    ) {
        use erika_catalog::*;
        use serde_json::json;
        e.state.preferences.auto_match = false;
        e.state.features.danmaku = false;
        let file =
            e.db.opened(
                "https://example.invalid/combined.mkv",
                Some(&erika_store::Fingerprint {
                    md5: "d".repeat(32),
                    size: 1234,
                }),
            )
            .unwrap();
        let work = tmdb::parse_work(Kind::Tv, 80, &json!({"id":80,"name":"合辑测试","seasons":[{"id":81,"season_number":0,"name":"特别篇"}]})).unwrap();
        let season = tmdb::parse_season(
            &work,
            0,
            &json!({"id":81,"season_number":0,"name":"特别篇","episodes":[
            {"id":82,"season_number":0,"episode_number":1,"name":"上篇"},
            {"id":83,"season_number":0,"episode_number":2,"name":"下篇"},
            {"id":84,"season_number":0,"episode_number":3,"name":"续篇"}]}),
        )
        .unwrap();
        let mut nodes = vec![work.node, season.node];
        nodes.extend(season.episodes.clone());
        let binding = FileBinding {
            file,
            decision: Decision::Manual,
            evidence: "test".into(),
            revision: 0,
            items: season.episodes[..2]
                .iter()
                .enumerate()
                .map(|(i, n)| BindingItem {
                    media: n.id.clone(),
                    start_seconds: Some(i as f64 * 60.),
                    end_seconds: Some((i + 1) as f64 * 60.),
                })
                .collect(),
        };
        (file, binding, nodes)
    }

    #[test]
    fn actual_playback_marks_chapters_without_enabling_file_resume() {
        use std::time::Duration;
        let (mut e, _) = with_kernel();
        let (file, binding, nodes) = combined_media(&mut e);
        e.db.catalog_apply(&nodes, &[], &[binding.clone()], &[])
            .unwrap();
        e.state.preferences.remember_position = false;
        e.open_file(MediaSource::new("https://example.invalid/combined.mkv"))
            .unwrap();
        let at = web_time::Instant::now();
        for second in 0..=60 {
            e.follow_at(
                Playback {
                    loaded: true,
                    playing: true,
                    position: second as f64,
                    duration: Some(120.),
                    ..Default::default()
                },
                at + Duration::from_secs(second),
            );
        }
        e.save_history();
        assert!(
            e.db.catalog_watched(&binding.items[0].media)
                .unwrap()
                .unwrap()
                .watched
        );
        assert!(
            e.db.catalog_watched(&binding.items[1].media)
                .unwrap()
                .is_none()
        );
        assert!(e.db.progress(file).is_none());
        e.update_position(119.);
        e.follow_at(
            Playback {
                loaded: true,
                playing: true,
                position: 119.,
                duration: Some(120.),
                ..Default::default()
            },
            at + Duration::from_secs(61),
        );
        e.follow_at(
            Playback {
                loaded: true,
                ended: true,
                position: 120.,
                duration: Some(120.),
                ..Default::default()
            },
            at + Duration::from_secs(62),
        );
        assert!(
            e.db.catalog_watched(&binding.items[1].media)
                .unwrap()
                .is_none()
        );
        assert!(e.db.progress(file).is_none());
    }

    #[test]
    fn untimed_collection_is_marked_at_real_eof_not_an_optimistic_seek() {
        use std::time::Duration;
        let (mut e, _) = with_kernel();
        let (_, mut binding, nodes) = combined_media(&mut e);
        for i in &mut binding.items {
            i.start_seconds = None;
            i.end_seconds = None;
        }
        e.db.catalog_apply(&nodes, &[], &[binding.clone()], &[])
            .unwrap();
        e.open_file(MediaSource::new("https://example.invalid/combined.mkv"))
            .unwrap();
        let at = web_time::Instant::now();
        for second in 0..=119 {
            e.follow_at(
                Playback {
                    loaded: true,
                    playing: true,
                    position: second as f64,
                    duration: Some(120.),
                    ..Default::default()
                },
                at + Duration::from_secs(second),
            );
        }
        e.follow_at(
            Playback {
                loaded: true,
                playing: true,
                position: 119.96,
                duration: Some(120.),
                ..Default::default()
            },
            at + Duration::from_secs(120),
        );
        e.save_history();
        assert!(
            binding
                .items
                .iter()
                .all(|i| e.db.catalog_watched(&i.media).unwrap().is_none())
        );
        e.follow_at(
            Playback {
                loaded: true,
                ended: true,
                position: 119.96,
                duration: Some(120.),
                ..Default::default()
            },
            at + Duration::from_millis(120250),
        );
        assert!(
            binding
                .items
                .iter()
                .all(|i| e.db.catalog_watched(&i.media).unwrap().unwrap().watched)
        );
    }

    #[test]
    fn combined_playback_tracks_chapters_seeks_eof_and_external_undo() {
        let (mut e, kernel) = with_kernel();
        let (_, binding, nodes) = combined_media(&mut e);
        let change =
            e.db.catalog_apply(&nodes, &[], &[binding.clone()], &[])
                .unwrap();
        e.open_file(MediaSource::new("https://example.invalid/combined.mkv"))
            .unwrap();
        assert_eq!(
            e.state.subtitle,
            PlayingNote::SeasonEpisodeTitled {
                season: 0,
                episode: 1,
                title: "上篇".into(),
            }
        );
        assert_eq!(e.state.player.queue_index, 1);
        *kernel.playback.lock().unwrap() = Playback {
            source: Some("https://example.invalid/combined.mkv".into()),
            loaded: true,
            playing: true,
            position: 75.,
            duration: Some(120.),
            ..Default::default()
        };
        e.player_tick().unwrap();
        assert_eq!(
            e.state.subtitle,
            PlayingNote::SeasonEpisodeTitled {
                season: 0,
                episode: 2,
                title: "下篇".into(),
            }
        );
        assert_eq!(e.media_playing, Some(binding.items[1].media.clone()));
        assert_eq!(e.state.player.queue_index, 2);
        e.skip(-60.).unwrap();
        assert_eq!(e.state.player.queue_index, 1);
        assert_eq!(e.media_playing, Some(binding.items[0].media.clone()));
        e.seek_wanted = None;
        kernel.calls();
        kernel.playback.lock().unwrap().ended = true;
        e.player_tick().unwrap();
        assert_eq!(e.state.player.queue_index, 2);
        assert!(e.state.paused);
        assert!(!kernel.calls().iter().any(|c| c.starts_with("open ")));
        e.db.catalog_undo(&change.id).unwrap();
        e.player_tick().unwrap();
        assert!(e.media_playing.is_none());
        assert_eq!(e.state.title, "combined.mkv");
        assert_eq!(e.state.subtitle, PlayingNote::Link);
        assert_eq!(e.queue.len(), 1);
    }

    #[test]
    fn partial_chapters_make_one_queue_item_without_a_guessed_episode() {
        let (mut e, _) = with_kernel();
        let (_, mut binding, nodes) = combined_media(&mut e);
        binding.items[1].start_seconds = None;
        e.db.catalog_apply(&nodes, &[], &[binding], &[]).unwrap();
        e.open_file(MediaSource::new("https://example.invalid/combined.mkv"))
            .unwrap();
        assert!(e.media_playing.is_none());
        assert_eq!(e.state.player.episode, 0);
        assert_eq!(e.queue.len(), 1);
        assert!(e.queue[0].start.is_none());
        assert!(e.queue[0].media.is_none());
        assert_eq!(e.state.title, "合辑测试");
    }

    #[test]
    fn catalog_edits_from_another_engine_refresh_without_reopening_the_file() {
        let (mut e, kernel) = with_kernel();
        let (_, binding, nodes) = combined_media(&mut e);
        e.open_file(MediaSource::new("https://example.invalid/combined.mkv"))
            .unwrap();
        kernel.calls();
        let change = e.db.catalog_apply(&nodes, &[], &[binding], &[]).unwrap();
        e.player_tick().unwrap();
        assert_eq!(e.state.title, "合辑测试");
        assert!(e.media_playing.is_some());
        e.db.catalog_undo(&change.id).unwrap();
        e.player_tick().unwrap();
        assert_eq!(e.state.title, "combined.mkv");
        assert!(e.media_playing.is_none());
        assert!(!kernel.calls().iter().any(|c| c.starts_with("open ")));
    }

    #[test]
    fn metadata_refresh_updates_the_player_without_rebinding_or_reopening() {
        let (mut e, kernel) = with_kernel();
        let (file, binding, mut nodes) = combined_media(&mut e);
        e.db.catalog_apply(&nodes, &[], &[binding], &[]).unwrap();
        e.open_file(MediaSource::new("https://example.invalid/combined.mkv"))
            .unwrap();
        kernel.calls();
        let revision = e.db.catalog_revision(file).unwrap();
        nodes[0].title = "更新后的片名".into();
        e.db.catalog_save_nodes(&nodes[..1]).unwrap();
        e.player_tick().unwrap();
        assert_eq!(e.state.title, "更新后的片名");
        assert_eq!(e.db.catalog_revision(file).unwrap(), revision);
        assert!(!kernel.calls().iter().any(|c| c.starts_with("open ")));
    }

    #[test]
    fn canonical_play_uses_requested_seconds_not_saved_progress_or_ratio() {
        let (mut e, kernel) = with_kernel();
        let (file, binding, nodes) = combined_media(&mut e);
        e.db.catalog_apply(&nodes, &[], &[binding.clone()], &[])
            .unwrap();
        e.db.save_progress(file, 15., 0.);
        let source = MediaSource::new("https://example.invalid/combined.mkv");
        e.play_media(binding.items[1].media.0.clone(), source.clone(), 75., false)
            .unwrap();
        assert_eq!(e.state.elapsed, 75.);
        assert_eq!(e.media_playing, Some(binding.items[1].media.clone()));
        assert!(
            kernel
                .calls()
                .iter()
                .any(|c| c == "open https://example.invalid/combined.mkv 75")
        );
        // An out-of-range resume is clamped to this chapter, not chapter one.
        e.play_media(binding.items[1].media.0.clone(), source.clone(), 15., false)
            .unwrap();
        assert_eq!(e.state.elapsed, 60.);
        assert!(
            kernel
                .calls()
                .iter()
                .any(|c| c == "open https://example.invalid/combined.mkv 60")
        );
        for position in [f64::NAN, f64::INFINITY, -1.] {
            assert_eq!(
                e.play_media(
                    binding.items[1].media.0.clone(),
                    source.clone(),
                    position,
                    false
                )
                .unwrap_err()
                .code,
                "invalid_time"
            );
        }
        assert!(kernel.calls().is_empty());
    }

    #[test]
    fn canonical_play_rejects_stale_items_and_resumes_unpositioned_collections_as_files() {
        let (mut e, kernel) = with_kernel();
        let (_, mut binding, nodes) = combined_media(&mut e);
        binding.items[1].start_seconds = None;
        let change =
            e.db.catalog_apply(&nodes, &[], &[binding.clone()], &[])
                .unwrap();
        let source = MediaSource::new("https://example.invalid/combined.mkv");
        assert_eq!(
            e.play_media(binding.items[1].media.0.clone(), source.clone(), 80., false)
                .unwrap_err()
                .code,
            "stale_binding"
        );
        assert!(kernel.calls().is_empty());
        e.play_media(String::new(), source.clone(), 80., true)
            .unwrap();
        assert_eq!(e.state.elapsed, 80.);
        assert!(e.media_playing.is_none());
        assert_eq!(e.queue.len(), 1);
        kernel.calls();
        e.db.catalog_undo(&change.id).unwrap();
        assert_eq!(
            e.play_media(String::new(), source, 80., false)
                .unwrap_err()
                .code,
            "stale_binding"
        );
        assert!(kernel.calls().is_empty());
    }

    #[test]
    fn real_queue_switches_sources_and_end_obeys_playback_end() {
        let (mut e, kernel) = with_kernel();
        let dir = std::env::temp_dir().join(format!("erika-queue-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["EP10.mkv", "EP1.mkv", "EP2.mkv", "notes.txt"] {
            std::fs::write(dir.join(name), name).unwrap();
        }
        e.open_folder(MediaSource::file(&dir)).unwrap();
        assert_eq!(
            e.state
                .player
                .episode_list
                .iter()
                .map(|e| e.name.as_str())
                .collect::<Vec<_>>(),
            ["EP1", "EP2", "EP10"]
        );
        let first = e.source.clone().unwrap();
        e.state.player.subtitle_file = "EP1.srt".into();
        kernel.calls();
        *kernel.playback.lock().unwrap() = Playback {
            source: Some(first.url.clone()),
            loaded: true,
            ended: true,
            duration: Some(100.0),
            position: 100.0,
            ..Playback::default()
        };
        e.player_tick().unwrap();
        assert_eq!(e.state.player.queue_index, 2);
        assert!(e.state.player.subtitle_file.is_empty());
        assert!(kernel.calls().iter().any(|c| c.contains("EP2.mkv 0")));
        e.player_tick().unwrap(); // The old EOF must not skip EP2 as well.
        assert_eq!(e.state.player.queue_index, 2);
        e.select_episode(3).unwrap();
        assert!(!e.state.player.has_next);
        assert!(e.change_episode(1).is_err());

        // Pause at end keeps player open and paused on the current episode.
        e.set_playback_end(PlaybackEnd::Pause).unwrap();
        e.select_episode(1).unwrap();
        *kernel.playback.lock().unwrap() = Playback {
            source: Some(first.url.clone()),
            loaded: true,
            ended: true,
            duration: Some(100.0),
            position: 100.0,
            ..Playback::default()
        };
        e.player_tick().unwrap();
        assert!(e.state.playing);
        assert_eq!(e.state.player.queue_index, 1);
        assert!(e.state.paused);

        // Exit at end closes the player completely.
        e.set_playback_end(PlaybackEnd::Exit).unwrap();
        *kernel.playback.lock().unwrap() = Playback {
            source: Some(first.url),
            loaded: true,
            ended: true,
            duration: Some(100.0),
            position: 100.0,
            ..Playback::default()
        };
        e.player_tick().unwrap();
        assert!(!e.state.playing);
        assert!(!e.state.expanded);
        assert!(e.queue.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn playback_end_restores_new_values_and_migrates_legacy_settings() {
        let (mut e, _kernel) = with_kernel();
        e.db.set_setting("autoplay", Some("false"));
        e.restore_playback_preferences();
        assert_eq!(e.state.preferences.playback_end, PlaybackEnd::Pause);

        e.set_playback_end(PlaybackEnd::Next).unwrap();
        assert_eq!(e.db.setting("autoplay"), None);
        e.restore_playback_preferences();
        assert_eq!(e.state.preferences.playback_end, PlaybackEnd::Next);

        e.db.set_setting("playback.end", Some("Stop"));
        e.restore_playback_preferences();
        assert_eq!(e.state.preferences.playback_end, PlaybackEnd::Pause);

        e.set_playback_end(PlaybackEnd::Exit).unwrap();
        e.restore_playback_preferences();
        assert_eq!(e.state.preferences.playback_end, PlaybackEnd::Exit);
    }

    #[test]
    fn send_acknowledgements_preserve_failed_drafts_and_ignore_previous_playback() {
        use crate::matching::Found;
        let (mut e, kernel) = with_kernel();
        let source = MediaSource::new("file:///Videos/a.mkv");
        e.open_file(source.clone()).unwrap();
        let revision = e.match_revision;
        e.state.player.danmaku_text = "草稿".into();
        e.state.player.sending_danmaku = true;
        assert_eq!(
            e.send_online_danmaku("重复请求".into()).unwrap_err().code,
            "sending"
        );
        assert_eq!(e.state.player.danmaku_text, "草稿");
        e.found.lock().unwrap().push(Found::Sent {
            revision,
            request_generation: e.danmaku_generation,
            text: "草稿".into(),
            color: 0xFFFFFF,
            result: Err("离线".into()),
        });
        e.take_found();
        assert!(!e.state.player.sending_danmaku);
        assert_eq!(e.state.player.danmaku_text, "草稿");
        assert_eq!(e.state.player.danmaku_sent_revision, 0);
        e.open_file(source).unwrap(); // Even the same URL is a new playback.
        kernel.calls();
        e.found.lock().unwrap().push(Found::Sent {
            revision,
            request_generation: e.danmaku_generation,
            text: "草稿".into(),
            color: 0xFFFFFF,
            result: Ok(()),
        });
        e.take_found();
        assert!(kernel.calls().is_empty());
        assert_eq!(e.state.player.danmaku_text, "草稿");
        assert_eq!(e.state.player.danmaku_sent_revision, 0);
        e.state.player.danmaku_text = "当前弹幕".into();
        e.found.lock().unwrap().push(Found::Sent {
            revision: e.match_revision,
            request_generation: e.danmaku_generation,
            text: "当前弹幕".into(),
            color: 0xFE0502,
            result: Ok(()),
        });
        e.take_found();
        assert_eq!(kernel.calls(), ["send 当前弹幕 fe0502"]);
    }

    #[test]
    fn changing_danmaku_invalidates_late_replies_even_without_a_fetch() {
        use crate::matching::Found;
        use erika_catalog::*;
        let (mut e, kernel) = with_kernel();
        let (file, _, _) = combined_media(&mut e);
        e.open_file(MediaSource::new("https://example.invalid/combined.mkv"))
            .unwrap();
        let mut dm = DanmakuBinding {
            file,
            reference: ProviderRef {
                provider: Provider::Dandanplay,
                scope: String::new(),
                kind: Kind::Episode,
                id: "10001".into(),
            },
            media: None,
            manual: true,
            fingerprint_verified: false,
            shift_seconds: 0.,
            user_shift_seconds: 0.,
            revision: 0,
            display: None,
        };
        dm = e.db.catalog_set_danmaku(&dm).unwrap();
        e.show_catalog(file).unwrap();
        let generation = e.danmaku_generation;
        // An offset edit keeps in-flight comments and the send acknowledgement valid.
        dm.user_shift_seconds = 5.;
        dm = e.db.catalog_set_danmaku(&dm).unwrap();
        e.show_catalog(file).unwrap();
        assert_eq!(e.danmaku_generation, generation);
        e.state.player.sending_danmaku = true;
        dm.reference.id = "10002".into();
        let change = e.db.catalog_apply(&[], &[], &[], &[dm]).unwrap();
        e.show_catalog(file).unwrap();
        assert!(e.danmaku_generation > generation);
        assert!(!e.state.player.sending_danmaku);
        assert_eq!(e.episode_playing, Some(10002));
        e.state.player.sending_danmaku = true;
        e.state.player.danmaku_text = "新轨道草稿".into();
        kernel.calls();
        e.found.lock().unwrap().extend([
            Found::Sent {
                revision: e.match_revision,
                request_generation: generation,
                text: "新轨道草稿".into(),
                color: 0xFFFFFF,
                result: Ok(()),
            },
            Found::Comments {
                revision: e.match_revision,
                request_generation: generation,
                episode: 10001,
                result: Ok(("120".into(), 120)),
            },
        ]);
        e.take_found();
        assert!(kernel.calls().is_empty());
        assert!(e.state.player.sending_danmaku);
        assert_eq!(e.state.player.danmaku_text, "新轨道草稿");
        assert_eq!(e.state.player.danmaku_sent_revision, 0);
        // Undo is another identity transition, not a resurrection of old callbacks.
        let before_undo = e.danmaku_generation;
        e.db.catalog_undo(&change.id).unwrap();
        e.show_catalog(file).unwrap();
        assert!(e.danmaku_generation > before_undo);
        assert_eq!(e.episode_playing, Some(10001));
    }

    #[test]
    fn disabled_resume_and_saved_controls_are_honored() {
        let (mut e, _) = with_kernel();
        let fingerprint = erika_store::Fingerprint {
            md5: "01234567890123456789012345678901".into(),
            size: 123,
        };
        let file = e.db.opened("file:///video.mkv", Some(&fingerprint));
        e.db.save_progress(file.unwrap(), 120.0, 500.0);
        e.set_preference("remember_position".into(), false).unwrap();
        assert_eq!(e.saved_position(file), (0.0, 0.0));
        e.set_player_number("volume".into(), 0.25).unwrap();
        e.set_danmaku_number("opacity".into(), 0.61).unwrap();
        e.set_danmaku_switch("block_top".into(), true).unwrap();
        e.set_speed(PlaybackSpeed::Faster).unwrap();
        e.state.preferences = settings::default_preferences();
        e.state.player = initial();
        e.state.danmaku_settings = danmaku::initial();
        e.restore_playback_preferences();
        assert!(!e.state.preferences.remember_position);
        assert_eq!(e.state.player.volume_percent, 25);
        assert_eq!(e.state.danmaku_settings.opacity_percent, 61);
        assert!(e.state.danmaku_settings.block_top);
        assert_eq!(e.state.preferences.speed, PlaybackSpeed::Faster);
    }

    #[test]
    fn failed_or_pending_opens_preserve_existing_history() {
        for identified in [false, true] {
            for failed in [false, true] {
                let (mut e, kernel) = with_kernel();
                e.state.preferences.auto_match = false;
                let url = "https://example.invalid/resume.mp4";
                let file = identified.then(|| {
                    let file =
                        e.db.opened(
                            url,
                            Some(&erika_store::Fingerprint {
                                md5: "a".repeat(32),
                                size: 100,
                            }),
                        )
                        .unwrap();
                    e.db.save_progress(file, 12., 30.);
                    file
                });
                e.db.remember(url, "resume.mp4", None, 12., 30.);
                e.show_recents();
                e.continue_last().unwrap();
                *kernel.playback.lock().unwrap() = Playback {
                    source: Some(url.into()),
                    error: failed.then(|| "unauthorized".into()),
                    ..Default::default()
                };
                e.player_tick().unwrap();
                e.close_player().unwrap();
                let recent = &e.db.recents(10)[0];
                assert_eq!((recent.position, recent.duration), (12., 30.));
                assert_eq!(recent.title, "resume.mp4");
                if let Some(file) = file {
                    assert_eq!(e.db.progress(file), Some((12., 30.)));
                }
                e.continue_last().unwrap();
                assert_eq!(e.state.elapsed, 12.);
            }
        }
    }

    #[test]
    fn only_observed_playback_enters_history_even_without_a_duration() {
        let (mut e, kernel) = with_kernel();
        e.state.preferences.auto_match = false;
        let first = "https://example.invalid/first.mp4";
        e.open_file(MediaSource::new(first)).unwrap();
        e.close_player().unwrap();
        assert!(e.db.recents(10).is_empty());
        e.open_file(MediaSource::new(first)).unwrap();
        *kernel.playback.lock().unwrap() = Playback {
            source: Some(first.into()),
            loaded: true,
            playing: true,
            position: 8.,
            ..Default::default()
        };
        e.player_tick().unwrap();
        // A later transport failure keeps the last observed position.
        kernel.playback.lock().unwrap().error = Some("disconnected".into());
        e.player_tick().unwrap();
        e.close_player().unwrap();
        assert_eq!(e.db.recents(10)[0].position, 8.);
        let second = "https://example.invalid/second.mp4";
        e.open_file(MediaSource::new(second)).unwrap();
        e.player_tick().unwrap(); // A stale report from the first source is ignored.
        e.close_player().unwrap();
        assert_eq!(e.db.recents(10).len(), 1);
        assert_eq!(e.db.recents(10)[0].url, first);
    }

    #[test]
    fn a_failing_file_stops_the_clock() {
        let (mut e, kernel) = with_kernel();
        e.open_file(MediaSource::new("file:///broken.mkv")).unwrap();
        kernel.playback.lock().unwrap().error = Some("invalid data".into());
        e.player_tick().unwrap();
        assert!(e.state.paused && e.state.video);
        assert_eq!((e.state.elapsed, e.state.notice.clone()), (0.0, None));
    }

    #[test]
    fn episodes_play_their_files_and_magnets_do_not_fake_playback() {
        let (mut e, kernel) = with_kernel();
        e.open_link("magnet:?xt=urn:btih:abc".into()).unwrap();
        assert!(!e.state.video);
        assert!(kernel.calls().is_empty());
        // An episode the user has no file of plays nothing and says so.
        e.close_player().unwrap();
        e.play(
            "葬送的芙莉莲".into(),
            4,
            still(),
            0.35,
            MediaSource::new(""),
            false,
        )
        .unwrap();
        assert!(!e.state.playing);
        assert_eq!(e.state.notice, Some(Notice::NoEpisodeFile));
        e.play(
            "葬送的芙莉莲".into(),
            4,
            still(),
            0.35,
            MediaSource::new("file:///Videos/frieren-04.mkv"),
            false,
        )
        .unwrap();
        assert!(e.state.video);
        assert_eq!(e.state.subtitle, PlayingNote::Episode { episode: 4 });
        assert!(
            kernel
                .calls()
                .contains(&"open file:///Videos/frieren-04.mkv 0".to_string())
        );
    }

    #[test]
    fn load_danmaku_before_play_defers_open_mounts_comments_and_dismisses_on_loaded() {
        let (mut e, kernel) = with_kernel();
        e.state.features.danmaku = true;
        e.set_preference("load_danmaku_before_play".into(), true)
            .unwrap();
        assert!(e.state.preferences.load_danmaku_before_play);

        // Verify preference survives reload.
        e.state.preferences.load_danmaku_before_play = false;
        e.restore_playback_preferences();
        assert!(e.state.preferences.load_danmaku_before_play);

        // Set up a mounted dandanplay remote source so online danmaku is eligible
        // without mutating process-global account tokens.
        let source_id =
            e.db.add_source("dandanplay", "remote", "http://127.0.0.1:9", "anime")
                .unwrap();
        let _ = source_id;
        let url = "http://127.0.0.1:9/api/v1/stream/id/ep1";
        let fp = erika_store::Fingerprint {
            md5: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into(),
            size: 4096,
        };
        let file = e.db.opened(url, Some(&fp)).unwrap();
        let work_id = erika_catalog::MediaId::new();
        let work = erika_catalog::MediaNode {
            id: work_id.clone(),
            kind: erika_catalog::Kind::Tv,
            parent: None,
            root: work_id.clone(),
            season_number: None,
            episode_number: None,
            original_label: String::new(),
            title: "葬送的芙莉莲".into(),
            original_title: String::new(),
            overview: String::new(),
            date: String::new(),
            original_language: String::new(),
            runtime_minutes: None,
            reference: Some(
                erika_catalog::ProviderRef::tmdb(erika_catalog::Kind::Tv, 2001).unwrap(),
            ),
            artwork: Default::default(),
            revision: 1,
        };
        let season_id = erika_catalog::MediaId::new();
        let season = erika_catalog::MediaNode {
            id: season_id.clone(),
            kind: erika_catalog::Kind::Season,
            parent: Some(work_id.clone()),
            root: work_id.clone(),
            season_number: Some(1),
            episode_number: None,
            original_label: String::new(),
            title: "第 1 季".into(),
            original_title: String::new(),
            overview: String::new(),
            date: String::new(),
            original_language: String::new(),
            runtime_minutes: None,
            reference: Some(
                erika_catalog::ProviderRef::tmdb(erika_catalog::Kind::Season, 2002).unwrap(),
            ),
            artwork: Default::default(),
            revision: 1,
        };
        let ep = erika_catalog::MediaNode {
            id: erika_catalog::MediaId::new(),
            kind: erika_catalog::Kind::Episode,
            parent: Some(season_id),
            root: work_id,
            season_number: Some(1),
            episode_number: Some(1),
            original_label: String::new(),
            title: "冒险的终点".into(),
            original_title: String::new(),
            overview: String::new(),
            date: String::new(),
            original_language: String::new(),
            runtime_minutes: None,
            reference: Some(
                erika_catalog::ProviderRef::tmdb(erika_catalog::Kind::Episode, 2003).unwrap(),
            ),
            artwork: Default::default(),
            revision: 1,
        };
        let binding = erika_catalog::FileBinding {
            file,
            revision: 0,
            decision: erika_catalog::Decision::Auto,
            items: vec![erika_catalog::BindingItem {
                media: ep.id.clone(),
                start_seconds: None,
                end_seconds: None,
            }],
            evidence: "test".into(),
        };
        let danmaku = erika_catalog::DanmakuBinding {
            file,
            reference: erika_catalog::ProviderRef {
                provider: erika_catalog::Provider::Dandanplay,
                scope: String::new(),
                kind: erika_catalog::Kind::Episode,
                id: "12345".into(),
            },
            media: Some(ep.id.clone()),
            manual: false,
            fingerprint_verified: false,
            shift_seconds: 0.0,
            user_shift_seconds: 0.0,
            revision: 0,
            display: None,
        };
        e.db.catalog_apply(&[work, season, ep], &[], &[binding], &[danmaku])
            .unwrap();

        // Opening the file stays on the current page with the loading modal and defers kernel.open.
        e.open_file(MediaSource::new(url)).unwrap();
        assert!(e.state.player.loading.active);
        assert_eq!(e.state.player.loading.title, "葬送的芙莉莲");
        assert_eq!(e.state.player.loading.stage, LoadingStage::LoadingDanmaku);
        assert!(!e.state.playing);
        assert!(!e.state.expanded);
        assert!(!e.state.video);
        assert!(!kernel.calls().iter().any(|c| c.starts_with("open ")));
        assert!(
            e.pending_playback
                .as_ref()
                .is_some_and(|p| p.waiting_comments)
        );

        // Deliver preloaded comments from background task.
        let preload_revision = e.preload_revision;
        e.found
            .lock()
            .unwrap()
            .push(matching::Found::PreloadComments {
                preload_revision,
                file,
                episode: 12345,
                result: Ok(("42".into(), 42)),
            });
        e.take_found();

        // Modal closes immediately and video opens with preloaded danmaku mounted.
        assert!(e.pending_playback.is_none());
        assert!(!e.state.player.loading.active);
        assert!(e.state.playing);
        assert!(e.state.expanded);
        assert!(e.state.video);
        assert_eq!(e.state.player.danmaku_count, 42);
        let calls = kernel.calls();
        assert!(calls.iter().any(|c| c.starts_with("open ")));
        assert!(calls.contains(&"add danmaku 弹弹play".to_string()));
    }

    #[test]
    fn danmaku_cache_replay_opens_instantly_and_swr_refreshes_silently() {
        let (mut e, kernel) = with_kernel();
        e.state.features.danmaku = true;
        e.set_preference("load_danmaku_before_play".into(), true)
            .unwrap();
        e.db.add_source("dandanplay", "remote", "http://127.0.0.1:9", "anime")
            .unwrap();

        let url = "http://127.0.0.1:9/api/v1/stream/id/ep_cached_instant";
        let file = e
            .db
            .opened(
                url,
                Some(&erika_store::Fingerprint {
                    md5: "99999999999999999999999999999999".into(),
                    size: 4096,
                }),
            )
            .unwrap();
        // Only a manual danmaku binding (no content binding): replay must not block on recognition.
        let danmaku = erika_catalog::DanmakuBinding {
            file,
            reference: erika_catalog::ProviderRef {
                provider: erika_catalog::Provider::Dandanplay,
                scope: String::new(),
                kind: erika_catalog::Kind::Episode,
                id: "54321".into(),
            },
            media: None,
            manual: true,
            fingerprint_verified: false,
            shift_seconds: 0.0,
            user_shift_seconds: 0.0,
            revision: 0,
            display: None,
        };
        e.db.catalog_apply(&[], &[], &[], &[danmaku]).unwrap();

        // Seed a stale cached payload for this remote stream.
        danmaku_cache::put_with_timestamp_for_test(54321, Some(url), "15", 15, 1);

        // Opening starts immediately without any loading modal and mounts cached danmaku.
        e.open_file(MediaSource::new(url)).unwrap();
        assert!(e.pending_playback.is_none());
        assert!(!e.state.player.loading.active);
        assert!(e.state.playing);
        assert!(e.state.expanded);
        assert!(e.state.video);
        assert_eq!(e.episode_playing, Some(54321));
        assert_eq!(e.online_danmaku_count, 15);
        assert_eq!(e.state.player.danmaku_count, 15);
        assert!(kernel.calls().contains(&"add danmaku 弹弹play".to_string()));

        // A failing background SWR refresh stays silent (no error notice).
        e.state.notice = None;
        e.found
            .lock()
            .unwrap()
            .push(matching::Found::RefreshedComments {
                revision: e.match_revision,
                request_generation: e.danmaku_generation,
                episode: 54321,
                remote: Some(url.into()),
                previous_json: "15".into(),
                result: Err("network offline".into()),
            });
        e.take_found();
        assert!(e.state.notice.is_none());
        assert_eq!(e.state.player.danmaku_count, 15);

        // A changed background SWR payload reloads danmaku and updates the cache.
        e.found
            .lock()
            .unwrap()
            .push(matching::Found::RefreshedComments {
                revision: e.match_revision,
                request_generation: e.danmaku_generation,
                episode: 54321,
                remote: Some(url.into()),
                previous_json: "15".into(),
                result: Ok(("28".into(), 28)),
            });
        e.take_found();
        assert_eq!(e.online_danmaku_count, 28);
        assert_eq!(e.state.player.danmaku_count, 28);
        let refreshed = danmaku_cache::get(54321, Some(url)).unwrap();
        assert_eq!(refreshed.count, 28);
        assert!(!refreshed.stale);

        // With `load_danmaku_before_play == false`, cached danmaku also loads synchronously.
        e.close_player().unwrap();
        e.set_preference("load_danmaku_before_play".into(), false)
            .unwrap();
        e.open_file(MediaSource::new(url)).unwrap();
        assert!(e.state.playing);
        assert!(e.state.video);
        assert_eq!(e.episode_playing, Some(54321));
        assert_eq!(e.online_danmaku_count, 28);
        assert_eq!(e.state.player.danmaku_count, 28);

        danmaku_cache::remove_for_test(54321, Some(url));
    }

    #[test]
    fn skip_cancel_and_timeout_handle_danmaku_preload_cleanly() {
        let (mut e, kernel) = with_kernel();
        e.state.features.danmaku = true;
        e.set_preference("load_danmaku_before_play".into(), true)
            .unwrap();
        e.db.add_source("dandanplay", "remote", "http://127.0.0.1:9", "anime")
            .unwrap();

        // Cancel path: stays on current screen and does not open the video.
        let url_cancel = "http://127.0.0.1:9/api/v1/stream/id/ep_cancel";
        e.db.opened(
            url_cancel,
            Some(&erika_store::Fingerprint {
                md5: "11111111111111111111111111111111".into(),
                size: 4096,
            }),
        )
        .unwrap();
        e.open_file(MediaSource::new(url_cancel)).unwrap();
        assert!(e.state.player.loading.active);
        assert_eq!(e.state.player.loading.stage, LoadingStage::Recognizing);
        assert!(!e.state.playing);
        e.cancel_danmaku_preload().unwrap();
        assert!(!e.state.player.loading.active);
        assert!(e.pending_playback.is_none());
        assert!(!e.state.playing);
        assert!(!kernel.calls().iter().any(|c| c.starts_with("open ")));

        // Skip path: opens immediately and dismisses the loading modal.
        let url = "http://127.0.0.1:9/api/v1/stream/id/ep2";
        e.db.opened(
            url,
            Some(&erika_store::Fingerprint {
                md5: "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".into(),
                size: 4096,
            }),
        )
        .unwrap();
        e.open_file(MediaSource::new(url)).unwrap();
        assert!(e.state.player.loading.active);
        assert!(!e.state.playing);
        assert!(!e.state.video);

        e.skip_danmaku_preload().unwrap();
        assert!(e.state.playing);
        assert!(e.state.expanded);
        assert!(e.state.video);
        assert!(!e.state.player.loading.active);
        assert!(kernel.calls().iter().any(|c| c.starts_with("open ")));

        // Cancelling a second preload while another video is playing keeps the current video intact.
        let url_keep = "http://127.0.0.1:9/api/v1/stream/id/ep_keep";
        e.db.opened(
            url_keep,
            Some(&erika_store::Fingerprint {
                md5: "22222222222222222222222222222222".into(),
                size: 4096,
            }),
        )
        .unwrap();
        let active_title = e.state.title.clone();
        e.open_file(MediaSource::new(url_keep)).unwrap();
        assert!(e.state.player.loading.active);
        assert!(e.state.playing);
        assert_eq!(e.state.title, active_title);
        e.cancel_danmaku_preload().unwrap();
        assert!(!e.state.player.loading.active);
        assert!(e.state.playing);
        assert!(e.state.video);
        assert_eq!(e.state.title, active_title);

        // Timeout path: even when nothing is playing yet, tick_player starts playback once expired.
        e.close_player().unwrap();
        let url3 = "http://127.0.0.1:9/api/v1/stream/id/ep3";
        e.db.opened(
            url3,
            Some(&erika_store::Fingerprint {
                md5: "cccccccccccccccccccccccccccccccc".into(),
                size: 4096,
            }),
        )
        .unwrap();
        e.open_file(MediaSource::new(url3)).unwrap();
        assert!(e.state.player.loading.active);
        assert!(!e.state.playing);
        assert!(!e.state.video);
        e.pending_playback.as_mut().unwrap().started_at =
            web_time::Instant::now() - PRELOAD_TIMEOUT - std::time::Duration::from_secs(1);
        e.player_tick().unwrap();
        assert!(e.pending_playback.is_none());
        assert!(!e.state.player.loading.active);
        assert!(e.state.playing);
        assert!(e.state.video);
    }

    #[test]
    fn steady_follow_ticks_do_not_dirty_player_when_tracks_and_chapters_are_unchanged() {
        use erika::{Engine, field_index as F};

        let (mut e, kernel) = with_kernel();
        e.open_file(MediaSource::new("file:///Videos/steady.mkv"))
            .unwrap();
        let mut pb = Playback {
            source: Some("file:///Videos/steady.mkv".into()),
            loaded: true,
            playing: true,
            position: 10.0,
            duration: Some(1200.0),
            subtitle_tracks: vec![Track {
                id: 1,
                name: "简中".into(),
                external: false,
                language: Some("chi".into()),
                url: None,
            }],
            subtitle_track: Some(1),
            audio_tracks: vec![Track {
                id: 2,
                name: "JPN".into(),
                external: false,
                language: Some("jpn".into()),
                url: None,
            }],
            audio_track: Some(2),
            video: "HEVC · 1080p".into(),
            chapters: vec![crate::kernel::Chapter {
                title: "Part A".into(),
                start: 0.0,
                end: Some(600.0),
            }],
            ..Playback::default()
        };
        *kernel.playback.lock().unwrap() = pb.clone();
        e.player_tick().unwrap();
        // Drain initial open/load dirty fields.
        let _ = e.take_dirty_fields();

        // Next 250 ms tick with only position advancing: only PROGRESS and ELAPSED may be dirty.
        pb.position = 10.25;
        *kernel.playback.lock().unwrap() = pb.clone();
        e.player_tick().unwrap();
        let dirty = e.take_dirty_fields().unwrap();
        assert!(dirty.contains(&F::PROGRESS));
        assert!(dirty.contains(&F::ELAPSED));
        assert!(
            !dirty.contains(&F::PLAYER),
            "steady playback tick unexpectedly dirtied PLAYER: {dirty:?}"
        );

        // Changing subtitle selection DOES dirty PLAYER and updates subtitle_name.
        pb.position = 10.5;
        pb.subtitle_track = None;
        *kernel.playback.lock().unwrap() = pb;
        e.player_tick().unwrap();
        let dirty = e.take_dirty_fields().unwrap();
        assert!(dirty.contains(&F::PLAYER));
        assert_eq!(e.state.player.subtitle_track, -1);
        assert_eq!(e.state.player.subtitle_name, "");
    }

    #[test]
    fn http_proxy_validation_matches_liberika_rules_and_never_echoes_secrets() {
        assert_eq!(validate_http_proxy("").unwrap(), "");
        assert_eq!(validate_http_proxy("   ").unwrap(), "");
        assert_eq!(
            validate_http_proxy("  HTTP://Proxy.Local:7890/ ").unwrap(),
            "http://proxy.local:7890"
        );
        assert_eq!(
            validate_http_proxy("http://127.0.0.1").unwrap(),
            "http://127.0.0.1:80"
        );
        assert_eq!(
            validate_http_proxy("http://[::1]:8080").unwrap(),
            "http://[::1]:8080"
        );
        for bad in [
            "https://proxy.local:443",
            "socks5://user:s3cret@127.0.0.1:1080",
            "http://user:s3cret@proxy.local:8080",
            "http://proxy.local:8080/path",
            "http://proxy.local:8080?a=1",
            "http://proxy.local:0",
            "http://proxy.local:99999",
            "proxy.local:8080",
        ] {
            let err = validate_http_proxy(bad).unwrap_err();
            assert!(!err.contains("s3cret"), "error leaked secret: {err}");
        }
    }

    #[test]
    fn engine_subtitle_danmaku_and_export_commands_persist_and_validate() {
        let (mut e, kernel) = with_kernel();
        e.set_hdr_output(HdrOutputMode::Sdr).unwrap();
        e.set_decode_backend(DecodeBackend::Cuda).unwrap();
        e.set_renderer_backend(RendererBackend::Wgpu).unwrap();
        e.set_gpu_adapter("123456".into()).unwrap();
        assert!(e.set_gpu_adapter("not-a-luid".into()).is_err());
        e.set_http_proxy("http://127.0.0.1:7890/".into()).unwrap();
        assert_eq!(e.state.preferences.http_proxy, "http://127.0.0.1:7890");
        assert_eq!(e.state.notice, Some(Notice::HttpProxyUpdated));
        assert_eq!(
            e.set_http_proxy("http://user:pw@127.0.0.1:7890".into())
                .unwrap_err()
                .code,
            "invalid_proxy"
        );
        e.set_http_buffers(4, 32).unwrap();
        e.set_preference("screenshot_with_danmaku".into(), true)
            .unwrap();

        let cfg = e.engine_config();
        assert_eq!(cfg.hdr_output, HdrOutputMode::Sdr);
        assert_eq!(cfg.decode_backend, DecodeBackend::Cuda);
        assert_eq!(cfg.renderer_backend, RendererBackend::Wgpu);
        assert_eq!(cfg.gpu_adapter_luid, 123456);
        assert_eq!(cfg.http_proxy.as_deref(), Some("http://127.0.0.1:7890"));
        assert_eq!(cfg.http_read_ahead_bytes, Some(4 * 1024 * 1024));
        assert_eq!(cfg.http_back_buffer_bytes, Some(32 * 1024 * 1024));

        e.toggle_mute().unwrap();
        assert!(e.state.player.muted);
        e.toggle_debug_hud().unwrap();
        assert!(e.state.player.debug_hud);

        e.set_subtitle_color(SubtitleColor::Yellow).unwrap();
        e.set_subtitle_alignment(SubtitleAlignment::Top).unwrap();
        e.set_subtitle_style_number("outline_width".into(), 3.5)
            .unwrap();
        e.set_subtitle_style_number("shadow_depth".into(), 1.5)
            .unwrap();
        e.set_subtitle_style_number("margin_vertical".into(), 80.0)
            .unwrap();
        e.set_subtitle_style_switch("bold".into(), true).unwrap();
        e.set_subtitle_style_switch("override_ass".into(), true)
            .unwrap();
        e.set_subtitle_font("Noto Sans CJK SC".into()).unwrap();
        e.shift_subtitle_delay(1.5).unwrap();
        assert_eq!(e.state.player.subtitle_delay, 1.5);
        assert_eq!(e.state.player.subtitle_delay_text, "+1.5s");

        e.set_danmaku_shadow_style(DanmakuShadowStyle::Soft)
            .unwrap();
        e.set_danmaku_number("outline_width".into(), 2.5).unwrap();
        e.set_danmaku_number("shadow_offset".into(), 2.0).unwrap();
        e.set_danmaku_number("track_gap_ratio".into(), 0.25)
            .unwrap();
        e.set_danmaku_switch("allow_stacking".into(), true).unwrap();
        e.set_danmaku_switch("allow_scroll_overwrite".into(), true)
            .unwrap();
        e.set_danmaku_limits(120, 8).unwrap();
        e.set_danmaku_font("PingFang SC".into()).unwrap();
        e.add_danmaku_block_word("剧透".into()).unwrap();
        assert!(e.state.danmaku_settings.has_block_words);
        assert_eq!(e.danmaku_config().max_quantity, Some(120));
        assert_eq!(e.danmaku_config().max_lines_per_mode, Some(8));
        assert!(e.danmaku_config().block_words.contains(&"剧透".to_string()));

        e.set_gif_duration(8).unwrap();
        e.set_gif_quality(GifQuality::High).unwrap();

        // Reset in-memory state and verify persistence restores every new field.
        e.state.preferences = settings::default_preferences();
        e.state.danmaku_settings = danmaku::initial();
        e.state.player = initial();
        e.restore_playback_preferences();
        assert_eq!(e.state.preferences.hdr_output, HdrOutputMode::Sdr);
        assert_eq!(e.state.preferences.decode_backend, DecodeBackend::Cuda);
        assert_eq!(e.state.preferences.renderer_backend, RendererBackend::Wgpu);
        assert_eq!(e.state.preferences.gpu_adapter, "123456");
        assert_eq!(e.state.preferences.http_proxy, "http://127.0.0.1:7890");
        assert_eq!(e.state.preferences.http_read_ahead_mb, 4);
        assert_eq!(e.state.preferences.http_back_buffer_mb, 32);
        assert!(e.state.preferences.screenshot_with_danmaku);
        assert!(e.state.player.muted);
        assert_eq!(e.state.player.gif_duration_seconds, 8);
        assert_eq!(e.state.player.gif_quality, GifQuality::High);
        assert_eq!(e.state.player.subtitle_style.color, SubtitleColor::Yellow);
        assert_eq!(
            e.state.player.subtitle_style.alignment,
            SubtitleAlignment::Top
        );
        assert_eq!(e.state.player.subtitle_style.outline_width, 3.5);
        assert_eq!(e.state.player.subtitle_style.shadow_depth, 1.5);
        assert_eq!(e.state.player.subtitle_style.margin_vertical, 80.0);
        assert!(e.state.player.subtitle_style.bold);
        assert!(e.state.player.subtitle_style.override_ass);
        assert_eq!(e.state.player.subtitle_style.font_family, "Noto Sans CJK SC");
        assert_eq!(
            e.state.danmaku_settings.shadow_style,
            DanmakuShadowStyle::Soft
        );
        assert_eq!(e.state.danmaku_settings.outline_width, 2.5);
        assert_eq!(e.state.danmaku_settings.shadow_offset, 2.0);
        assert_eq!(e.state.danmaku_settings.track_gap_ratio, 0.25);
        assert!(e.state.danmaku_settings.allow_stacking);
        assert!(e.state.danmaku_settings.allow_scroll_overwrite);
        assert_eq!(e.state.danmaku_settings.max_quantity, 120);
        assert_eq!(e.state.danmaku_settings.max_lines_per_mode, 8);
        assert_eq!(e.state.danmaku_settings.font_family, "PingFang SC");
        assert_eq!(
            e.state
                .danmaku_settings
                .block_words
                .iter()
                .map(|w| w.word.as_str())
                .collect::<Vec<_>>(),
            vec!["剧透"]
        );

        // External subtitle removal guard: embedded tracks cannot be removed.
        e.open_file(MediaSource::new("file:///Videos/sub.mkv"))
            .unwrap();
        *kernel.playback.lock().unwrap() = Playback {
            loaded: true,
            playing: true,
            position: 10.0,
            duration: Some(120.0),
            subtitle_tracks: vec![
                Track {
                    id: 1,
                    name: "内封".into(),
                    external: false,
                    language: None,
                    url: None,
                },
                Track {
                    id: 1000,
                    name: "外挂.ass".into(),
                    external: true,
                    language: None,
                    url: Some("file:///Videos/外挂.ass".into()),
                },
            ],
            subtitle_track: Some(1000),
            ..Playback::default()
        };
        e.player_tick().unwrap();
        assert_eq!(
            e.remove_subtitle_track(1).unwrap_err().code,
            "cannot_remove_track"
        );
        // FakeKernel default remove_subtitle returns Err("unsupported")
        assert_eq!(
            e.remove_subtitle_track(1000).unwrap_err().code,
            "cannot_remove_track"
        );
    }

    #[test]
    fn speed_shortcuts_step_clamp_reset_and_respect_plugin_speeds() {
        let (mut e, kernel) = with_kernel();
        e.state.preferences.auto_match = false;
        e.state.features.danmaku = false;

        // Ignored while not playing: rate and notice remain untouched.
        assert!(!e.state.playing);
        let initial_rev = e.state.notice_revision;
        e.step_speed(1).unwrap();
        e.step_speed(-1).unwrap();
        e.reset_speed().unwrap();
        assert_eq!(e.rate(), 1.0);
        assert_eq!(e.state.notice_revision, initial_rev);
        assert_eq!(e.state.notice, None);

        // Start playback with a real file backed by FakeKernel.
        e.open_file(MediaSource::new("file:///Videos/speed-test.mkv"))
            .unwrap();
        assert!(e.state.playing);
        let _ = kernel.calls();

        // delta == 0 is a no-op.
        let rev = e.state.notice_revision;
        e.step_speed(0).unwrap();
        assert_eq!(e.rate(), 1.0);
        assert_eq!(e.state.notice_revision, rev);

        // If speeds list happens to be empty, step_speed populates it first.
        e.state.speeds.clear();
        e.step_speed(1).unwrap();
        assert_eq!(e.rate(), 1.25);
        assert_eq!(e.state.preferences.speed, PlaybackSpeed::Fast);
        assert_eq!(
            e.state.notice,
            Some(Notice::PlaybackSpeed {
                label: "1.25×".into()
            })
        );
        assert!(kernel.calls().iter().any(|call| call == "rate 1.25"));

        // Step up through presets to the top (2.0×) and verify clamping.
        e.step_speed(1).unwrap();
        assert_eq!(e.rate(), 1.5);
        assert_eq!(
            e.state.notice,
            Some(Notice::PlaybackSpeed {
                label: "1.5×".into()
            })
        );
        e.step_speed(1).unwrap();
        assert_eq!(e.rate(), 2.0);
        assert_eq!(
            e.state.notice,
            Some(Notice::PlaybackSpeed {
                label: "2.0×".into()
            })
        );
        let rev_at_max = e.state.notice_revision;
        let _ = kernel.calls();
        e.step_speed(1).unwrap();
        assert_eq!(e.rate(), 2.0);
        assert_eq!(e.state.notice_revision, rev_at_max + 1);
        assert_eq!(
            e.state.notice,
            Some(Notice::PlaybackSpeed {
                label: "2.0×".into()
            })
        );
        assert!(kernel.calls().is_empty());

        // Step down all the way to the bottom (0.5×) and verify clamping.
        for expected in [1.5, 1.25, 1.0, 0.75, 0.5] {
            e.step_speed(-1).unwrap();
            assert!((e.rate() - expected).abs() < 1e-6);
        }
        assert_eq!(
            e.state.notice,
            Some(Notice::PlaybackSpeed {
                label: "0.5×".into()
            })
        );
        let rev_at_min = e.state.notice_revision;
        e.step_speed(-1).unwrap();
        assert_eq!(e.rate(), 0.5);
        assert_eq!(e.state.notice_revision, rev_at_min + 1);
        assert_eq!(
            e.state.notice,
            Some(Notice::PlaybackSpeed {
                label: "0.5×".into()
            })
        );

        // Reset restores 1.0× and notifies.
        let _ = kernel.calls();
        e.reset_speed().unwrap();
        assert_eq!(e.rate(), 1.0);
        assert_eq!(e.state.preferences.speed, PlaybackSpeed::Normal);
        assert_eq!(e.rate_override, None);
        assert_eq!(
            e.state.notice,
            Some(Notice::PlaybackSpeed {
                label: "1.0×".into()
            })
        );
        assert!(kernel.calls().iter().any(|call| call == "rate 1"));

        // Plugin-extended speeds (0.25× and 3.0×) participate in stepping and reset cleanly.
        e.plugins.insert_test_speeds("test.speed", vec![0.25, 3.0]);
        e.show_speeds();
        e.play_at(2.0).unwrap();
        e.step_speed(1).unwrap();
        assert_eq!(e.rate(), 3.0);
        assert_eq!(e.rate_override, Some(3.0));
        assert_eq!(
            e.state.notice,
            Some(Notice::PlaybackSpeed {
                label: "3.0×".into()
            })
        );
        // Clamp at plugin max (3.0×).
        let rev_plugin_max = e.state.notice_revision;
        e.step_speed(1).unwrap();
        assert_eq!(e.rate(), 3.0);
        assert_eq!(e.state.notice_revision, rev_plugin_max + 1);

        // Reset from plugin override back to 1.0×.
        e.reset_speed().unwrap();
        assert_eq!(e.rate(), 1.0);
        assert_eq!(e.rate_override, None);
        assert_eq!(e.state.preferences.speed, PlaybackSpeed::Normal);
        assert_eq!(
            e.state.notice,
            Some(Notice::PlaybackSpeed {
                label: "1.0×".into()
            })
        );

        // Step down into plugin min (0.25×) and clamp there.
        e.play_at(0.5).unwrap();
        e.step_speed(-1).unwrap();
        assert_eq!(e.rate(), 0.25);
        assert_eq!(e.rate_override, Some(0.25));
        assert_eq!(
            e.state.notice,
            Some(Notice::PlaybackSpeed {
                label: "0.25×".into()
            })
        );
        let rev_plugin_min = e.state.notice_revision;
        e.step_speed(-1).unwrap();
        assert_eq!(e.rate(), 0.25);
        assert_eq!(e.state.notice_revision, rev_plugin_min + 1);
    }

    #[test]
    fn dial_rate_adjusts_continuously_without_toast_and_updates_label_and_position() {
        let (mut e, _kernel) = with_kernel();
        e.state.preferences.auto_match = false;
        e.state.features.danmaku = false;
        e.open_file(MediaSource::new("file:///Videos/dial-test.mkv"))
            .unwrap();
        let notice_before = e.state.notice_revision;

        e.set_dial_rate(2.52).unwrap();
        assert_eq!(e.rate(), 2.5);
        assert_eq!(e.state.player.rate, 2.5);
        assert_eq!(e.state.player.rate_label, "2.5×");
        assert!((e.state.player.rate_dial_position - (2.5 - 0.25) / 3.75).abs() < 1e-6);
        assert_eq!(e.state.notice_revision, notice_before);

        e.step_dial_rate(0.1).unwrap();
        assert_eq!(e.rate(), 2.6);
        assert_eq!(e.state.player.rate_label, "2.6×");

        e.set_dial_rate(9.0).unwrap();
        assert_eq!(e.rate(), 4.0);
        assert!((e.state.player.rate_dial_position - 1.0).abs() < 1e-6);

        e.set_dial_rate(0.05).unwrap();
        assert_eq!(e.rate(), 0.25);
        assert!(e.state.player.rate_dial_position.abs() < 1e-6);

        // Matching a preset speed clears the override and syncs the preference.
        e.set_dial_rate(1.5).unwrap();
        assert_eq!(e.rate_override, None);
        assert_eq!(e.state.preferences.speed, PlaybackSpeed::Faster);
        assert_eq!(e.state.player.rate_label, "1.5×");
    }

    #[test]
    fn preferred_subtitle_languages_follows_interface_language_and_system_locale() {
        assert_eq!(
            preferred_subtitle_languages(&InterfaceLanguage::Chinese),
            vec!["zh-Hans".to_string(), "zh".to_string()]
        );
        assert_eq!(
            preferred_subtitle_languages(&InterfaceLanguage::English),
            vec!["en".to_string()]
        );
        let mut system = Vec::new();
        push_unique_language(&mut system, "zh_CN.UTF-8");
        push_unique_language(&mut system, "zh-CN");
        push_unique_language(&mut system, "C.UTF-8");
        push_unique_language(&mut system, "en_US@euro");
        assert_eq!(system, vec!["zh-CN".to_string(), "en-US".to_string()]);
    }

    #[test]
    fn preferred_audio_languages_follows_locale_original_language_and_manual_override() {
        // Non-English UI + cataloged Japanese anime -> Japanese first, then UI languages.
        assert_eq!(
            preferred_audio_languages(&InterfaceLanguage::Chinese, Some("ja"), None),
            vec!["ja", "zh-Hans", "zh"]
        );
        // Non-English UI + uncataloged dual-audio anime -> UI languages, then Japanese fallback.
        assert_eq!(
            preferred_audio_languages(&InterfaceLanguage::Chinese, None, None),
            vec!["zh-Hans", "zh", "ja"]
        );
        // Non-English UI + cataloged Chinese donghua -> Chinese first.
        assert_eq!(
            preferred_audio_languages(&InterfaceLanguage::Chinese, Some("zh"), None),
            vec!["zh", "zh-Hans"]
        );
        // English UI + Japanese anime -> English first, then Japanese.
        assert_eq!(
            preferred_audio_languages(&InterfaceLanguage::English, Some("ja"), None),
            vec!["en", "ja"]
        );
        // Manual per-work override always wins at rank 0.
        assert_eq!(
            preferred_audio_languages(&InterfaceLanguage::Chinese, Some("ja"), Some("en")),
            vec!["en", "ja", "zh-Hans", "zh"]
        );
    }

    #[test]
    fn manual_audio_and_subtitle_selection_persists_for_next_episode_of_same_work() {
        let kernel = Arc::new(FakeKernel::default());
        let mut e = ErikaEngine::default();
        e.db = erika_store::Db::in_memory();
        e.kernel = Some(kernel.clone());
        e.state.preferences.language = InterfaceLanguage::Chinese;
        e.state.preferences.auto_match = false;
        e.state.features.danmaku = false;

        let dir = std::env::temp_dir().join(format!(
            "erika-track-mem-{}-{}",
            std::process::id(),
            erika_store::now()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let ep1 = dir.join("Show - 01.mkv");
        let ep2 = dir.join("Show - 02.mkv");
        std::fs::write(&ep1, b"video1").unwrap();
        std::fs::write(&ep2, b"video2").unwrap();
        std::fs::write(dir.join("Show - 02.ass"), b"[Script Info]\n").unwrap();

        e.open_file(MediaSource::file(&ep1)).unwrap();
        *kernel.playback.lock().unwrap() = Playback {
            loaded: true,
            playing: true,
            position: 5.0,
            duration: Some(120.0),
            audio_tracks: vec![
                Track {
                    id: 1,
                    name: "English · AAC".into(),
                    external: false,
                    language: Some("eng".into()),
                    url: None,
                },
                Track {
                    id: 2,
                    name: "Japanese · AAC".into(),
                    external: false,
                    language: Some("jpn".into()),
                    url: None,
                },
            ],
            audio_track: Some(2),
            subtitle_tracks: vec![
                Track {
                    id: 3,
                    name: "简体中文 · ASS".into(),
                    external: false,
                    language: Some("chi".into()),
                    url: None,
                },
                Track {
                    id: 4,
                    name: "繁體中文 · ASS".into(),
                    external: false,
                    language: Some("chi".into()),
                    url: None,
                },
            ],
            subtitle_track: Some(3),
            ..Playback::default()
        };
        e.player_tick().unwrap();

        // User manually switches to English audio and Traditional Chinese subtitles.
        e.select_audio_track(1).unwrap();
        e.select_subtitle_track(4).unwrap();

        // Opening episode 2 in the same folder/work carries the remembered
        // preferences AND discovers episode 2's sidecar `.ass` subtitle.
        e.open_file(MediaSource::file(&ep2)).unwrap();
        let cfg = kernel.engine_config.lock().unwrap().clone();
        assert_eq!(cfg.preferred_audio_languages.first().map(String::as_str), Some("en"));
        assert_eq!(
            cfg.preferred_subtitle_languages.first().map(String::as_str),
            Some("zh-Hant")
        );
        assert_eq!(cfg.external_subtitles.len(), 1);
        assert_eq!(
            cfg.external_subtitles[0].title.as_deref(),
            Some("Show - 02.ass")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn manually_attached_subtitles_persist_across_reopen_respect_selection_and_removal() {
        let kernel = Arc::new(FakeKernel::default());
        *kernel.allow_remove_subtitle.lock().unwrap() = true;
        let mut e = ErikaEngine::default();
        e.db = erika_store::Db::in_memory();
        e.kernel = Some(kernel.clone());
        e.state.preferences.language = InterfaceLanguage::Chinese;
        e.state.preferences.auto_match = false;
        e.state.features.danmaku = false;

        let root = std::env::temp_dir().join(format!(
            "erika-manual-sub-persist-{}-{}",
            std::process::id(),
            erika_store::now()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let video_dir = root.join("anime");
        let other_dir = root.join("downloaded_subs");
        std::fs::create_dir_all(&video_dir).unwrap();
        std::fs::create_dir_all(&other_dir).unwrap();

        let video = video_dir.join("ep01.mkv");
        let sidecar = video_dir.join("ep01.sc.ass");
        let sub_a = other_dir.join("custom_a.ass");
        let sub_b = other_dir.join("custom_b.srt");
        std::fs::write(&video, b"video").unwrap();
        std::fs::write(&sidecar, b"[Script Info]\n").unwrap();
        std::fs::write(&sub_a, b"[Script Info]\n").unwrap();
        std::fs::write(&sub_b, b"1\n00:00:01,000 --> 00:00:02,000\nhello\n").unwrap();

        let video_src = MediaSource::file(&video);
        let sub_a_url = MediaSource::file(&sub_a).url;
        let sub_b_url = MediaSource::file(&sub_b).url;
        let sidecar_url = MediaSource::file(&sidecar).url;

        // 1. Open video and manually attach two external subtitles from another folder.
        e.open_file(video_src.clone()).unwrap();
        e.attach_subtitle(MediaSource::file(&sub_a)).unwrap();
        kernel.results.lock().unwrap().push(crate::kernel::OperationResult {
            source: Some(video_src.url.clone()),
            operation: crate::kernel::Operation::Subtitle(sub_a_url.clone()),
            result: Ok(()),
        });
        e.attach_subtitle(MediaSource::file(&sub_b)).unwrap();
        kernel.results.lock().unwrap().push(crate::kernel::OperationResult {
            source: Some(video_src.url.clone()),
            operation: crate::kernel::Operation::Subtitle(sub_b_url.clone()),
            result: Ok(()),
        });
        e.player_tick().unwrap();

        // Exit playback and reopen: both manual subtitles + sidecar are restored,
        // and the last attached subtitle (`sub_b`) is promoted as `preferred = true`.
        e.close_player().unwrap();
        e.open_file(video_src.clone()).unwrap();
        let cfg = kernel.engine_config.lock().unwrap().clone();
        assert_eq!(cfg.external_subtitles.len(), 3);
        assert_eq!(cfg.external_subtitles[0].url, sub_b_url);
        assert!(cfg.external_subtitles[0].preferred);
        assert!(cfg.external_subtitles.iter().any(|s| s.url == sub_a_url && !s.preferred));
        assert!(cfg.external_subtitles.iter().any(|s| s.url == sidecar_url && !s.preferred));
        assert_eq!(e.state.player.subtitle_file, "custom_b.srt");

        // 2. Kernel reports the loaded tracks; user switches selection to `sub_a`.
        *kernel.playback.lock().unwrap() = Playback {
            source: Some(video_src.url.clone()),
            loaded: true,
            playing: true,
            position: 5.0,
            duration: Some(120.0),
            subtitle_tracks: vec![
                Track {
                    id: 1,
                    name: "简体中文 · ASS".into(),
                    external: false,
                    language: Some("chi".into()),
                    url: None,
                },
                Track {
                    id: 1_000_001,
                    name: "custom_b.srt".into(),
                    external: true,
                    language: None,
                    url: Some(sub_b_url.clone()),
                },
                Track {
                    id: 1_000_002,
                    name: "custom_a.ass".into(),
                    external: true,
                    language: None,
                    url: Some(sub_a_url.clone()),
                },
            ],
            subtitle_track: Some(1_000_001),
            ..Playback::default()
        };
        e.player_tick().unwrap();
        e.select_subtitle_track(1_000_002).unwrap();

        e.close_player().unwrap();
        e.open_file(video_src.clone()).unwrap();
        let cfg = kernel.engine_config.lock().unwrap().clone();
        assert_eq!(cfg.external_subtitles[0].url, sub_a_url);
        assert!(cfg.external_subtitles[0].preferred);

        // 3. User switches to embedded subtitle: manual subtitles stay attached,
        //    but none is marked `preferred` on reopen.
        e.player_tick().unwrap();
        e.select_subtitle_track(1).unwrap();
        e.close_player().unwrap();
        e.open_file(video_src.clone()).unwrap();
        let cfg = kernel.engine_config.lock().unwrap().clone();
        assert_eq!(cfg.external_subtitles.len(), 3);
        assert!(cfg.external_subtitles.iter().all(|s| !s.preferred));

        // 4. User removes `sub_a` via `remove_subtitle_track`: it must not come back.
        e.player_tick().unwrap();
        e.remove_subtitle_track(1_000_002).unwrap();
        e.close_player().unwrap();
        e.open_file(video_src.clone()).unwrap();
        let cfg = kernel.engine_config.lock().unwrap().clone();
        assert!(!cfg.external_subtitles.iter().any(|s| s.url == sub_a_url));
        assert!(cfg.external_subtitles.iter().any(|s| s.url == sub_b_url));

        // 5. Deleting `sub_b` on disk silently prunes it on reopen.
        std::fs::remove_file(&sub_b).unwrap();
        e.close_player().unwrap();
        e.open_file(video_src).unwrap();
        let cfg = kernel.engine_config.lock().unwrap().clone();
        assert_eq!(cfg.external_subtitles.len(), 1);
        assert_eq!(cfg.external_subtitles[0].url, sidecar_url);

        let _ = std::fs::remove_dir_all(&root);
    }
}
