//! The engine of Erika's shell. liberika plays the files and links the
//! user opens; the modules' sample media still play on a simulated clock
//! over their stills.

mod onboarding;
mod settings;

#[cfg(feature = "bern-module-account")]
mod account;
#[cfg(feature = "bern-module-account")]
mod bangumi;

mod assistant;
mod catalog_matching;
mod catalog_playback;
mod chapters;
mod danmaku;
mod danmaku_cache;
mod enhance;
mod history;
mod kernel;
mod keys;
mod links;
mod markdown;
mod matching;
mod playback_preferences;
mod player;
mod plugins;
mod queue;
#[cfg(feature = "bern-module-remote")]
mod remote_control;
mod runtime_logs;
mod search;
mod session_scope;
mod state_sync;
mod subtitles;
#[cfg(feature = "bern-module-sync")]
mod sync_restore;

use bern::CommandError;
use bern::media::MediaSource;
use bern::query::Answer;
use bern::resources::Resources;
use erika_protocol::erika::{self, *};
use kernel::Kernel;
use std::sync::Arc;

/// A simulated episode's length in seconds.
const LENGTH: f64 = 1455.0;

/// The still the frame shows under the video, and for simulated media.
const STILL: &str = "design/assets/still1.jpg";

pub struct ErikaEngine {
    #[cfg(feature = "bern-agent")]
    chat: assistant::Runtime,
    #[cfg(feature = "bern-agent")]
    pub(crate) peers: assistant::peers::PeerHost,
    pub(crate) state: State,
    pub(crate) sync: state_sync::StateSync,
    pub(crate) progress_strip_filled: Option<usize>,
    feedback_remaining: f64,
    pub(crate) plugins: plugins::Plugins,
    /// A rate a plugin set, in place of the speed preference's.
    pub(crate) rate_override: Option<f64>,
    pub(crate) saved_modules: Option<Vec<String>>,
    /// Runtime target while a feature change starts/stops its modules.
    pub(crate) pending_modules: Option<Vec<String>>,
    pub(crate) onboarding_completed: bool,
    /// liberika, where it runs, and the media it plays.
    kernel: Option<Arc<dyn Kernel>>,
    pub(crate) kernel_capabilities: kernel::KernelUpscalerCapabilities,
    pub(crate) kernel_capabilities_probed: bool,
    pub(crate) kernel_capabilities_probing: bool,
    pub(crate) kernel_capabilities_inbox:
        Arc<std::sync::Mutex<Option<kernel::KernelUpscalerCapabilities>>>,
    source: Option<MediaSource>,
    source_headers: Vec<(String, String)>,
    subtitle_font_bytes: Option<Vec<u8>>,
    audio_track_languages: std::collections::HashMap<i64, Option<String>>,
    subtitle_track_languages: std::collections::HashMap<i64, Option<String>>,
    subtitle_track_urls: std::collections::HashMap<i64, String>,
    active_work_pref_key: Option<String>,
    active_manual_subtitle_keys: Vec<String>,
    observed_kernel_muted: Option<bool>,
    observed_kernel_debug_hud: Option<bool>,
    export_inbox: Arc<std::sync::Mutex<Vec<player::ExportDone>>>,
    /// The current transport has reported a loaded playback, not just accepted an open request.
    playback_observed: bool,
    /// Stable catalogue/history identity; transport credentials stay in `source`.
    logical_source: Option<MediaSource>,
    /// A pause or a seek the user asked for, with the ticks it has waited
    /// for the kernel to show it.
    pause_wanted: Option<(bool, u8)>,
    seek_wanted: Option<(f64, u8)>,
    timeline: chapters::Timeline,
    queue: Vec<queue::Entry>,
    /// Pictures of the media asked of the kernel: the one awaited, and how
    /// many were asked in this run, which names each file anew.
    still_wanted: Option<std::path::PathBuf>,
    stills: u32,
    /// Where the media's first still is taken, past a fade-in.
    first_still_at: f64,
    /// What the app keeps: recent videos, and where each file stopped.
    db: erika_store::Db,
    /// The file playing, once its head was read, the picture taken of it,
    /// and where it was when its progress was last saved.
    file: Option<erika_store::FileId>,
    still_path: Option<std::path::PathBuf>,
    saved_at: f64,
    /// Names this run's pictures apart from earlier runs'.
    run: String,
    /// What signing in and renewing came back with on other threads.
    #[cfg(feature = "bern-module-account")]
    account_inbox: account::Inbox,
    #[cfg(feature = "bern-module-account")]
    bangumi: bangumi::Runtime,
    /// What matching the video playing came back with, and the dandanplay
    /// episode it was matched to.
    found: Arc<std::sync::Mutex<Vec<matching::Found>>>,
    episode_playing: Option<i64>,
    media_playing: Option<erika_catalog::MediaId>,
    catalog_playback: catalog_playback::Current,
    danmaku_binding: Option<erika_catalog::DanmakuBinding>,
    danmaku_generation: u64,
    danmaku_bridge_in_flight: std::collections::HashSet<erika_catalog::MediaId>,
    danmaku_bridge_attempted: std::collections::HashSet<(erika_store::FileId, erika_catalog::MediaId)>,
    metadata: erika_catalog::Client,
    match_revision: u64,
    search_revision: u64,
    danmaku_sources: std::collections::BTreeMap<String, usize>,
    catalog_picker: catalog_matching::Picker,
    match_details: Option<erika_dandanplay::Details>,
    match_previews: std::collections::BTreeMap<i64, erika_dandanplay::Details>,
    match_preview_queue: std::collections::VecDeque<i64>,
    match_previews_active: usize,
    online_danmaku_count: usize,
    pending_playback: Option<player::PendingPlayback>,
    preloaded_danmaku: Option<player::PreloadedDanmaku>,
    preload_revision: u64,
    notice_at: Option<web_time::Instant>,
    log_subscription: Option<bern::logs::LogSubscription>,
    observed_log_seq: u64,
    pub(crate) remote_sessions: std::collections::BTreeMap<String, session_scope::RemoteSession>,
    pub(crate) dirty_sessions: std::collections::BTreeSet<String>,
    pub(crate) extra_dirty_fields: Vec<usize>,
    pub(crate) active_remote: Option<String>,
}

/// Run `work` on another thread; what it returns waits in `inbox`, and the
/// engine is woken to take it in. The browser has no threads: there the
/// work runs at once and the engine takes it in right after.
pub(crate) fn in_background<T: Send + 'static>(
    inbox: &Arc<std::sync::Mutex<Vec<T>>>,
    work: impl FnOnce() -> Vec<T> + Send + 'static,
) {
    let inbox = Arc::clone(inbox);
    let waker = bern::wake::waker();
    let run = move || {
        let results = work();
        if results.is_empty() {
            return;
        }
        inbox
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .extend(results);
        if let Some(waker) = waker {
            waker.wake();
        }
    };
    if cfg!(target_arch = "wasm32") {
        run();
    } else {
        std::thread::spawn(run);
    }
}

/// This device's id with the recognition server, which keeps its
/// confirmations apart from other devices': made once, then kept.
fn device_id(db: &erika_store::Db) -> String {
    const DEVICE: &str = "device.id";
    if let Some(id) = db.setting(DEVICE).filter(|id| !id.is_empty()) {
        return id;
    }
    use std::hash::{BuildHasher, Hasher};
    let id: String = (0..2)
        .map(|_| {
            let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
            hasher.write_i64(erika_store::now());
            format!("{:016x}", hasher.finish())
        })
        .collect();
    db.set_setting(DEVICE, Some(&id));
    id
}

impl Default for ErikaEngine {
    fn default() -> Self {
        let _ = bern::logs::install_log_bridge();
        let db = erika_store::Db::open();
        let recents = history::recents(&db);
        // Saved module choices are restored before touching credentials.
        erika_dandanplay::set_token(None);
        // The recognition server is built in; the engine's tests ask none.
        erika_dandanplay::custom::set_device(&device_id(&db));
        erika_dandanplay::custom::set_server(
            (!cfg!(test)).then(|| erika_dandanplay::custom::BUILT_IN.to_string()),
        );
        // The browser has no process id.
        let process = if cfg!(target_arch = "wasm32") {
            0
        } else {
            std::process::id()
        };
        let run = format!("{}-{process}-", erika_store::now());
        let state = State {
            chat: assistant::initial(),
            onboarding: onboarding::initial(),
            preferences: settings::default_preferences(),
            features: settings::feature_selection(
                &settings::ALL_MODULES
                    .iter()
                    .map(|s| s.to_string())
                    .collect::<Vec<_>>(),
            ),
            module_count: settings::ALL_MODULES.len() as i64,
            feature_preview_revision: 0,
            preset: OnboardingPreset::All,
            notice: None,
            has_notice: false,
            notice_revision: 0,
            settings_page: SettingsPage::General,
            settings_open_revision: 0,
            plugins: Vec::new(),
            plugin_category: PluginCategory::All,
            plugin_tab: PluginTab::Market,
            installed_count: 0,
            plugins_loading: false,
            plugins_error: String::new(),
            plugin_panel: plugins::closed_panel(),
            plugin_settings: Vec::new(),
            plugin_settings_saved: 0,
            plugin_info: plugins::closed_info(),
            downloader_unlocked: false,
            downloads_hidden: settings::downloader_hidden(),
            plugins_starting: false,
            link_choosing: false,
            link_choice_title: String::new(),
            link_choices: Vec::new(),
            link_resolving: false,
            speeds: Vec::new(),
            download_quick_select: false,
            download_suggestions: Vec::new(),
            has_download_suggestions: false,
            has_resource_search: false,
            resource_search_sources: Vec::new(),
            resource_search: plugins::closed_resource_search(),
            peer_asking: None,
            lan_peers: LanPeersState::default(),

            accent: Accent::Crimson,
            appearance: Appearance::System,
            app_icon: AppIcon::Default,
            version: env!("CARGO_PKG_VERSION").into(),
            external_ai_available: bern::external_ai::available(),
            player: player::initial(),
            matching: matching::initial(),
            danmaku_settings: danmaku::initial(),
            danmaku_engines: vec![DanmakuEngineOption {
                id: String::new(),
                name: "默认（liberika 原生）".into(),
            }],
            has_danmaku_engines: false,
            danmaku_engine: String::new(),
            playing: false,
            expanded: false,
            paused: false,
            title: String::new(),
            subtitle: PlayingNote::LocalFile,
            still: still(),
            video: false,
            progress: 0.0,
            elapsed: 0.0,
            duration: LENGTH,
            remaining: LENGTH,
            has_recents: !recents.is_empty(),
            recents,
            link_prompt: false,
            link_invalid: false,
            open_key: if cfg!(any(target_os = "macos", target_os = "ios")) {
                "⌘O"
            } else {
                "Ctrl+O"
            }
            .into(),
            user_name: "本地用户".into(),
            user_account: ProfileAccount::Local,
            user_avatar: None,
            account_status: Account::default(),
            bangumi: BangumiAccount::default(),
            account_picker: false,
            about_dialog: false,
            help_dialog: false,
            keys: keys::defaults(),
            default_keys: keys::defaults(),
            keys_changed: false,
            runtime_log_revision: 0,
            runtime_log_level: runtime_logs::from_bern_level(bern::logs::level()),
        };
        let sync = state_sync::StateSync::new(&state);
        let mut engine = Self {
            db,
            file: None,
            still_path: None,
            saved_at: 0.0,
            run,
            #[cfg(feature = "bern-module-account")]
            account_inbox: Arc::default(),
            #[cfg(feature = "bern-module-account")]
            bangumi: bangumi::Runtime::default(),
            found: Arc::default(),
            episode_playing: None,
            media_playing: None,
            catalog_playback: Default::default(),
            danmaku_binding: None,
            danmaku_generation: 0,
            danmaku_bridge_in_flight: Default::default(),
            danmaku_bridge_attempted: Default::default(),
            metadata: erika_catalog::Client::built_in("zh-CN").expect("built-in metadata endpoint"),
            match_revision: 0,
            search_revision: 0,
            danmaku_sources: Default::default(),
            catalog_picker: Default::default(),
            match_details: None,
            match_previews: Default::default(),
            match_preview_queue: Default::default(),
            match_previews_active: 0,
            online_danmaku_count: 0,
            pending_playback: None,
            preloaded_danmaku: None,
            preload_revision: 0,
            notice_at: None,
            log_subscription: None,
            observed_log_seq: bern::logs::latest_seq(),
            remote_sessions: std::collections::BTreeMap::new(),
            dirty_sessions: std::collections::BTreeSet::new(),
            extra_dirty_fields: Vec::new(),
            active_remote: None,
            progress_strip_filled: None,
            feedback_remaining: 0.0,
            saved_modules: None,
            pending_modules: None,
            onboarding_completed: false,
            kernel: if cfg!(test) { None } else { kernel::start() },
            kernel_capabilities: kernel::KernelUpscalerCapabilities::default(),
            kernel_capabilities_probed: false,
            kernel_capabilities_probing: false,
            kernel_capabilities_inbox: Arc::default(),
            source: None,
            source_headers: Vec::new(),
            subtitle_font_bytes: None,
            audio_track_languages: std::collections::HashMap::new(),
            subtitle_track_languages: std::collections::HashMap::new(),
            subtitle_track_urls: std::collections::HashMap::new(),
            active_work_pref_key: None,
            active_manual_subtitle_keys: Vec::new(),
            observed_kernel_muted: None,
            observed_kernel_debug_hud: None,
            export_inbox: Arc::default(),
            playback_observed: false,
            logical_source: None,
            pause_wanted: None,
            seek_wanted: None,
            timeline: chapters::Timeline::default(),
            queue: Vec::new(),
            still_wanted: None,
            stills: 0,
            first_still_at: 0.0,
            plugins: plugins::Plugins::default(),
            rate_override: None,
            #[cfg(feature = "bern-agent")]
            chat: assistant::Runtime::default(),
            #[cfg(feature = "bern-agent")]
            peers: assistant::peers::PeerHost::default(),
            sync,
            state,
        };
        engine.restore_welcome_preferences();
        engine.restore_playback_preferences();
        // Defer GPU adapter enumeration (DXGI / UMD load on Windows) until
        // the user opens Settings › Playback (`visit_settings_page`).
        engine.restore_shortcuts();
        engine.state.app_icon = match engine.db.setting("appearance.icon").as_deref() {
            Some("Skin") => AppIcon::Skin,
            _ => AppIcon::Default,
        };
        engine.state.player.subtitle_supersampling =
            engine.db.setting("subtitle_supersampling").as_deref() != Some("false");
        engine.state.player.skip_intro =
            engine.db.setting("skip_segments").as_deref() != Some("false");
        engine.state.danmaku_settings.supersampling =
            engine.db.setting("danmaku_supersampling").as_deref() != Some("false");
        if let Some(enabled) = &engine.saved_modules {
            engine.state.features = settings::feature_selection(enabled);
            engine.state.module_count = settings::module_count(enabled);
            engine.state.preset = settings::preset_of(enabled);
        }
        engine.state.chat.enabled = engine.state.features.assistant;
        #[cfg(feature = "bern-agent")]
        if engine.state.chat.enabled {
            engine.restore_chat_history();
            engine.refresh_profile();
        }
        engine.show_speeds();
        engine.refresh_enhancements();
        #[cfg(feature = "bern-module-account")]
        if engine.state.features.account {
            engine.restore_account();
            engine.restore_bangumi();
        }
        engine.sync = state_sync::StateSync::new(&engine.state);
        engine
    }
}

/// The picture of the downloads' samples, which play on a simulated clock.
fn still() -> MediaSource {
    picture(STILL)
}

/// No picture: what a video shows until the kernel took one of it.
fn no_picture() -> MediaSource {
    MediaSource::new("")
}

/// A picture of `[resources]`, as the frame shows it.
fn picture(name: &str) -> MediaSource {
    MediaSource::resource(&Resources::host(), name).unwrap_or_else(|_| MediaSource::new(""))
}

/// The most videos 「最近播放」 lists.
const RECENT_COUNT: usize = 3;

/// A file's name without its extension, as the player titles it.
fn without_extension(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() && !extension.contains(' ') => stem.into(),
        _ => name.into(),
    }
}

impl ErikaEngine {
    fn start(&mut self, title: String, subtitle: PlayingNote, still: MediaSource, progress: f64) {
        // What played until now keeps where it was.
        if self.state.playing {
            self.save_history();
        }
        self.cancel_resolution();
        self.cancel_pending_preload();
        self.preloaded_danmaku = None;
        self.logical_source = None;
        self.file = None;
        self.still_path = None;
        self.saved_at = 0.0;
        self.episode_playing = None;
        self.media_playing = None;
        self.catalog_playback = Default::default();
        self.reset_file_danmaku();
        self.match_revision += 1;
        self.search_revision += 1;
        self.danmaku_sources.clear();
        self.catalog_picker = Default::default();
        self.match_details = None;
        self.match_previews.clear();
        self.match_preview_queue.clear();
        self.match_previews_active = 0;
        self.online_danmaku_count = 0;
        self.state.matching = matching::initial();
        let progress = if progress.is_finite() {
            progress.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.reset_player(match subtitle {
            PlayingNote::Episode { episode }
            | PlayingNote::SeasonEpisode { episode, .. }
            | PlayingNote::SeasonEpisodeTitled { episode, .. } => Some(episode),
            _ => None,
        });
        // The player comes in at once unless the caller says the frame
        // flies in; an open player keeps how it came, not to come in again.
        if !(self.state.playing && self.state.expanded) {
            self.state.player.flies_in = false;
            self.state.player.arriving = false;
        }
        self.state.playing = true;
        self.state.expanded = true;
        self.state.paused = false;
        self.state.title = title;
        self.state.subtitle = subtitle;
        self.state.still = still;
        self.state.progress = progress;
        self.state.elapsed = progress * LENGTH;
        self.state.duration = LENGTH;
        self.sync_remaining();
    }

    fn require_playing(&self) -> Result<(), CommandError> {
        if self.state.playing {
            Ok(())
        } else {
            Err(CommandError::new("nothing_playing", "nothing is playing"))
        }
    }

    fn normalize_player_tab(&mut self) {
        if !self.state.features.danmaku && self.state.player.tab == PlayerTab::Danmaku {
            self.state.player.tab = PlayerTab::Subtitles;
        }
        if !self.state.features.enhance && self.state.player.tab == PlayerTab::Picture {
            self.state.player.tab = PlayerTab::Subtitles;
        }
        if !self.state.player.episodes && self.state.player.tab == PlayerTab::Playlist {
            self.state.player.tab = PlayerTab::Playback;
        }
    }
}

mod commands_inner {
    use super::*;
    pub(super) trait ErikaCommandsInner {
        fn chat_save(
            &mut self,
            provider: erika::ChatProvider,
            endpoint: String,
            model: String,
            cli_command: String,
            key: String,
        ) -> Result<(), CommandError>;
        fn chat_test(
            &mut self,
            provider: erika::ChatProvider,
            endpoint: String,
            model: String,
            cli_command: String,
            key: String,
        ) -> Result<(), CommandError>;
        fn chat_clear_key(&mut self) -> Result<(), CommandError>;
        fn chat_ask(&mut self, prompt: String, context: String) -> Result<(), CommandError>;
        fn chat_cancel(&mut self) -> Result<(), CommandError>;
        fn chat_approve(&mut self, allow: bool) -> Result<(), CommandError>;
        fn chat_open_thread(&mut self, id: String) -> Result<(), CommandError>;
        fn chat_rename_thread(&mut self, id: String, title: String) -> Result<(), CommandError>;
        fn chat_delete_thread(&mut self, id: String) -> Result<(), CommandError>;
        fn chat_new_chat(&mut self) -> Result<(), CommandError>;
        fn chat_set_reasoning_open(&mut self, id: i64, expanded: bool) -> Result<(), CommandError>;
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
        fn set_rate(&mut self, rate: f64) -> Result<(), CommandError>;
        fn set_dial_rate(&mut self, rate: f64) -> Result<(), CommandError>;
        fn step_dial_rate(&mut self, delta: f64) -> Result<(), CommandError>;
        fn step_speed(&mut self, delta: i64) -> Result<(), CommandError>;
        fn reset_speed(&mut self) -> Result<(), CommandError>;
        fn set_danmaku_area(&mut self, value: DanmakuArea) -> Result<(), CommandError>;
        fn set_danmaku_engine(&mut self, id: String) -> Result<(), CommandError>;
        fn set_hdr_output(&mut self, mode: HdrOutputMode) -> Result<(), CommandError>;
        fn set_decode_backend(&mut self, backend: DecodeBackend) -> Result<(), CommandError>;
        fn set_renderer_backend(&mut self, backend: RendererBackend) -> Result<(), CommandError>;
        fn set_gpu_adapter(&mut self, adapter_id: String) -> Result<(), CommandError>;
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
        fn install_plugin(&mut self, id: String) -> Result<(), CommandError>;
        fn import_plugin(&mut self, source: MediaSource) -> Result<(), CommandError>;
        fn uninstall_plugin(&mut self, id: String) -> Result<(), CommandError>;
        fn set_plugin_enabled(&mut self, id: String, enabled: bool) -> Result<(), CommandError>;
        fn refresh_plugins(&mut self) -> Result<(), CommandError>;
        fn open_plugin_info(&mut self, id: String) -> Result<(), CommandError>;
        fn close_plugin_info(&mut self) -> Result<(), CommandError>;
        fn plugin_setting_toggle(
            &mut self,
            plugin_id: String,
            entry: String,
            checked: bool,
        ) -> Result<(), CommandError>;
        fn plugin_setting_select(
            &mut self,
            plugin_id: String,
            entry: String,
            value: String,
        ) -> Result<(), CommandError>;
        fn plugin_setting_text(
            &mut self,
            plugin_id: String,
            entry: String,
            value: String,
        ) -> Result<(), CommandError>;
        fn plugin_setting_action(
            &mut self,
            plugin_id: String,
            entry: String,
        ) -> Result<(), CommandError>;
        fn set_plugin_menu_switch(
            &mut self,
            plugin: String,
            entry: String,
            value: bool,
        ) -> Result<(), CommandError>;
        fn set_plugin_menu_color(
            &mut self,
            plugin: String,
            entry: String,
            color: PluginColor,
        ) -> Result<(), CommandError>;
        fn dismiss_plugin_message(&mut self) -> Result<(), CommandError>;
        fn open_resource_search(&mut self) -> Result<(), CommandError>;
        fn close_resource_search(&mut self) -> Result<(), CommandError>;
        fn set_resource_search_source(&mut self, source: String) -> Result<(), CommandError>;
        fn search_resources(&mut self, query: String, source: String) -> Result<(), CommandError>;
        fn preview_searched_resource(&mut self, magnet: String) -> Result<(), CommandError>;
        fn add_searched_resource(&mut self, magnet: String) -> Result<(), CommandError>;
        fn call_plugin_tool(
            &mut self,
            plugin_id: String,
            tool: String,
            args_json: String,
        ) -> Result<String, CommandError>;
        fn peer_set_enabled(&mut self, enabled: bool) -> Result<String, CommandError>;
        fn peer_status(&mut self) -> Result<String, CommandError>;
        fn peer_configure_server(
            &mut self,
            enabled: bool,
            port: i64,
            device_name: String,
            auth_token: String,
            auth_mode: String,
            discoverable: bool,
        ) -> Result<String, CommandError>;
        fn peer_reveal_token(&mut self) -> Result<String, CommandError>;
        fn peer_regenerate_token(&mut self) -> Result<String, CommandError>;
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
        fn peer_remove(&mut self, id: String) -> Result<String, CommandError>;
        fn peer_discover(&mut self, timeout_ms: i64) -> Result<String, CommandError>;
        fn peer_probe(&mut self, id: String) -> Result<String, CommandError>;
        fn peer_decide_inbound(&mut self, allow: bool) -> Result<(), CommandError>;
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
        fn plugins_tick(&mut self) -> Result<(), CommandError>;
        #[cfg(feature = "bern-module-downloads")]
        fn download_read(&mut self, name: String) -> Result<(), CommandError>;
        fn show_notice(&mut self, notice: Notice) -> Result<(), CommandError>;
        fn open_file(&mut self, source: MediaSource) -> Result<(), CommandError>;
        #[cfg(feature = "bern-module-library")]
        fn open_library_file(
            &mut self,
            source: MediaSource,
            title: String,
        ) -> Result<(), CommandError>;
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
        fn open_folder(&mut self, source: MediaSource) -> Result<(), CommandError>;
        fn show_link_prompt(&mut self, visible: bool) -> Result<(), CommandError>;
        fn show_about(&mut self, open: bool) -> Result<(), CommandError>;
        fn show_help(&mut self, open: bool) -> Result<(), CommandError>;
        fn open_link(&mut self, link: String) -> Result<(), CommandError>;
        fn choose_link(&mut self, id: String) -> Result<(), CommandError>;
        fn cancel_link(&mut self) -> Result<(), CommandError>;
        fn play_recent(&mut self, name: String) -> Result<(), CommandError>;
        fn continue_last(&mut self) -> Result<(), CommandError>;
        fn return_to_frame(&mut self) -> Result<(), CommandError>;
        fn play_media(
            &mut self,
            media: String,
            source: MediaSource,
            position: f64,
            from_stage: bool,
        ) -> Result<(), CommandError>;
        fn play_history(
            &mut self,
            source: MediaSource,
            title: String,
            position: f64,
        ) -> Result<(), CommandError>;
        fn history_removed(&mut self) -> Result<(), CommandError>;
        fn play(
            &mut self,
            title: String,
            episode: i64,
            still: MediaSource,
            progress: f64,
            source: MediaSource,
            from_stage: bool,
        ) -> Result<(), CommandError>;
        #[cfg(feature = "bern-module-downloads")]
        fn play_download(
            &mut self,
            title: String,
            source: MediaSource,
            downloading: bool,
        ) -> Result<(), CommandError>;
        #[cfg(feature = "bern-module-downloads")]
        fn download_finished(&mut self, folder: MediaSource) -> Result<(), CommandError>;
        #[cfg(feature = "bern-module-library")]
        fn open_library_show(&mut self, id: String, home: bool) -> Result<(), CommandError>;
        #[cfg(feature = "bern-module-library")]
        fn prefetch_library_show(&mut self, id: String) -> Result<(), CommandError>;
        #[cfg(feature = "bern-module-anime")]
        fn anime_catalog_changed(&mut self) -> Result<(), CommandError>;
        #[cfg(feature = "bern-module-library")]
        fn library_files_changed(&mut self) -> Result<(), CommandError>;
        #[cfg(feature = "bern-module-sync")]
        fn sync_restored(
            &mut self,
            settings: bool,
            accounts: bool,
            library: bool,
            history: bool,
            sources: Vec<i64>,
        ) -> Result<(), CommandError>;
        fn minimize(&mut self) -> Result<(), CommandError>;
        fn expand(&mut self) -> Result<(), CommandError>;
        fn arrive(&mut self) -> Result<(), CommandError>;
        fn close_player(&mut self) -> Result<(), CommandError>;
        fn toggle_pause(&mut self) -> Result<(), CommandError>;
        fn toggle_mute(&mut self) -> Result<(), CommandError>;
        fn set_muted(&mut self, muted: bool) -> Result<(), CommandError>;
        fn set_debug_hud(&mut self, enabled: bool) -> Result<(), CommandError>;
        fn toggle_debug_hud(&mut self) -> Result<(), CommandError>;
        fn player_tick(&mut self) -> Result<(), CommandError>;
        #[cfg(feature = "bern-module-remote")]
        fn remote_control(&mut self, action: String, args: String) -> Result<String, CommandError>;
        fn seek(&mut self, progress: f64) -> Result<(), CommandError>;
        fn skip(&mut self, seconds: f64) -> Result<(), CommandError>;
        fn seek_chapter(&mut self, id: i64) -> Result<(), CommandError>;
        fn skip_segment(&mut self) -> Result<(), CommandError>;
        fn select_episode(&mut self, episode: i64) -> Result<(), CommandError>;
        fn change_episode(&mut self, delta: i64) -> Result<(), CommandError>;
        fn player_panel(&mut self, visible: bool) -> Result<(), CommandError>;
        fn player_tab(&mut self, tab: PlayerTab) -> Result<(), CommandError>;
        fn select_subtitle_track(&mut self, id: i64) -> Result<(), CommandError>;
        fn select_audio_track(&mut self, id: i64) -> Result<(), CommandError>;
        fn set_enhancement(&mut self, value: String) -> Result<(), CommandError>;
        fn set_filter(&mut self, value: String) -> Result<(), CommandError>;
        fn set_enhancement_page(&mut self, page: String) -> Result<(), CommandError>;
        fn open_picture_plugins(&mut self) -> Result<(), CommandError>;
        fn set_subtitle_supersampling(&mut self, enabled: bool) -> Result<(), CommandError>;
        fn set_player_number(&mut self, key: String, value: f64) -> Result<(), CommandError>;
        fn preview_player_volume(&mut self, value: f64) -> Result<(), CommandError>;
        fn set_skip_intro(&mut self, value: bool) -> Result<(), CommandError>;
        fn screenshot(&mut self) -> Result<(), CommandError>;
        fn set_gif_duration(&mut self, seconds: i64) -> Result<(), CommandError>;
        fn set_gif_quality(&mut self, quality: GifQuality) -> Result<(), CommandError>;
        fn export_gif(&mut self) -> Result<(), CommandError>;
        fn export_diagnostics(&mut self) -> Result<(), CommandError>;
        fn show_matching(&mut self, open: bool) -> Result<(), CommandError>;
        fn set_matching_target(&mut self, target: MatchingTarget) -> Result<(), CommandError>;
        fn search_matching(&mut self, query: String) -> Result<(), CommandError>;
        fn choose_match_show(&mut self, id: String) -> Result<(), CommandError>;
        fn choose_match_season(&mut self, id: String) -> Result<(), CommandError>;
        fn back_to_match_results(&mut self) -> Result<(), CommandError>;
        fn confirm_match_episode(&mut self, id: String) -> Result<(), CommandError>;
        fn block_media_match(&mut self) -> Result<(), CommandError>;
        fn skip_danmaku_preload(&mut self) -> Result<(), CommandError>;
        fn cancel_danmaku_preload(&mut self) -> Result<(), CommandError>;
        fn send_danmaku(&mut self, text: String) -> Result<(), CommandError>;
        fn set_danmaku_number(&mut self, key: String, value: f64) -> Result<(), CommandError>;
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
        fn mount_danmaku(&mut self, source: MediaSource) -> Result<(), CommandError>;
        fn set_danmaku_offset(&mut self, seconds: f64) -> Result<(), CommandError>;
        fn shift_danmaku_offset(&mut self, seconds: f64) -> Result<(), CommandError>;
        fn set_danmaku_color(&mut self, rgb: i64) -> Result<(), CommandError>;
        fn set_danmaku_color_hex(&mut self, hex: String) -> Result<(), CommandError>;
        fn attach_subtitle(&mut self, source: MediaSource) -> Result<(), CommandError>;
        fn set_subtitle_delay(&mut self, seconds: f64) -> Result<(), CommandError>;
        fn shift_subtitle_delay(&mut self, seconds: f64) -> Result<(), CommandError>;
        fn remove_subtitle_track(&mut self, id: i64) -> Result<(), CommandError>;
        fn set_subtitle_color(&mut self, color: SubtitleColor) -> Result<(), CommandError>;
        fn set_subtitle_alignment(
            &mut self,
            alignment: SubtitleAlignment,
        ) -> Result<(), CommandError>;
        fn set_subtitle_style_number(
            &mut self,
            key: String,
            value: f64,
        ) -> Result<(), CommandError>;
        fn set_subtitle_style_switch(
            &mut self,
            key: String,
            value: bool,
        ) -> Result<(), CommandError>;
        fn set_subtitle_font(&mut self, family: String) -> Result<(), CommandError>;
        fn attach_subtitle_font(&mut self, source: MediaSource) -> Result<(), CommandError>;
        fn clear_subtitle_font(&mut self) -> Result<(), CommandError>;
        fn set_accent(&mut self, accent: Accent) -> Result<(), CommandError>;
        #[cfg(feature = "bern-module-account")]
        fn sign_in(&mut self, user: String, password: String) -> Result<(), CommandError>;
        #[cfg(feature = "bern-module-account")]
        fn sign_out(&mut self) -> Result<(), CommandError>;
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
        #[cfg(feature = "bern-module-account")]
        fn bangumi_update_collection(
            &mut self,
            subject_id: i64,
            status: Option<String>,
            score: Option<i64>,
            comment: Option<String>,
            tags: Option<String>,
            private: Option<bool>,
        ) -> Result<erika::BangumiCollectionResult, CommandError>;
        #[cfg(feature = "bern-module-account")]
        fn bangumi_mark_episodes(
            &mut self,
            subject_id: i64,
            episode_ids: Vec<i64>,
            watched: bool,
        ) -> Result<erika::BangumiCollectionResult, CommandError>;
        fn set_appearance(&mut self, appearance: Appearance) -> Result<(), CommandError>;
        fn set_app_icon(&mut self, icon: AppIcon) -> Result<(), CommandError>;
        fn expire_notice(&mut self) -> Result<(), CommandError>;
        fn open_settings_page(&mut self, page: SettingsPage) -> Result<(), CommandError>;
        fn visit_settings_page(&mut self, page: SettingsPage) -> Result<(), CommandError>;
        fn open_url(&mut self, url: String) -> Result<(), CommandError>;
        fn copy_external_ai_prompt(&mut self) -> Result<(), CommandError>;
        fn set_shortcut(&mut self, action: KeyAction, keys: String) -> Result<(), CommandError>;
        fn reset_shortcut(&mut self, action: KeyAction) -> Result<(), CommandError>;
        fn reset_shortcuts(&mut self) -> Result<(), CommandError>;
        fn set_runtime_log_level(&mut self, level: RuntimeLogLevel) -> Result<(), CommandError>;
        fn clear_runtime_logs(&mut self) -> Result<(), CommandError>;
        fn copy_runtime_logs(
            &mut self,
            level: RuntimeLogLevel,
            keyword: String,
        ) -> Result<(), CommandError>;
        fn copy_runtime_log_line(&mut self, line: String) -> Result<(), CommandError>;
        fn export_runtime_logs(
            &mut self,
            target: String,
            level: RuntimeLogLevel,
            keyword: String,
        ) -> Result<(), CommandError>;
    }
}

impl erika::Commands for ErikaEngine {
    fn chat_save(
        &mut self,
        provider: erika::ChatProvider,
        endpoint: String,
        model: String,
        cli_command: String,
        key: String,
    ) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::chat_save(
                this,
                provider,
                endpoint,
                model,
                cli_command,
                key,
            )
        })
    }
    fn chat_test(
        &mut self,
        provider: erika::ChatProvider,
        endpoint: String,
        model: String,
        cli_command: String,
        key: String,
    ) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::chat_test(
                this,
                provider,
                endpoint,
                model,
                cli_command,
                key,
            )
        })
    }
    fn chat_clear_key(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::chat_clear_key(this))
    }
    fn chat_ask(&mut self, prompt: String, context: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::chat_ask(this, prompt, context)
        })
    }
    fn chat_cancel(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::chat_cancel(this))
    }
    fn chat_approve(&mut self, allow: bool) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::chat_approve(this, allow)
        })
    }
    fn chat_open_thread(&mut self, id: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::chat_open_thread(this, id)
        })
    }
    fn chat_rename_thread(&mut self, id: String, title: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::chat_rename_thread(this, id, title)
        })
    }
    fn chat_delete_thread(&mut self, id: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::chat_delete_thread(this, id)
        })
    }
    fn chat_new_chat(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::chat_new_chat(this))
    }
    fn chat_set_reasoning_open(&mut self, id: i64, expanded: bool) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::chat_set_reasoning_open(this, id, expanded)
        })
    }
    fn open_onboarding(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::open_onboarding(this))
    }
    fn onboarding_next(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::onboarding_next(this))
    }
    fn onboarding_back(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::onboarding_back(this))
    }
    fn onboarding_skip(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::onboarding_skip(this))
    }
    fn onboarding_preset(&mut self, preset: OnboardingPreset) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::onboarding_preset(this, preset)
        })
    }
    fn onboarding_toggle(&mut self, id: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::onboarding_toggle(this, id)
        })
    }
    fn set_startup(&mut self, value: StartupPage) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_startup(this, value)
        })
    }
    fn set_playback_end(&mut self, value: PlaybackEnd) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_playback_end(this, value)
        })
    }
    fn set_player_back(&mut self, value: PlayerBackAction) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_player_back(this, value)
        })
    }
    fn set_language(&mut self, value: InterfaceLanguage) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_language(this, value)
        })
    }
    fn set_update_channel(&mut self, value: UpdateChannel) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_update_channel(this, value)
        })
    }
    fn set_speed(&mut self, value: PlaybackSpeed) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::set_speed(this, value))
    }
    fn set_rate(&mut self, rate: f64) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::set_rate(this, rate))
    }
    fn set_dial_rate(&mut self, rate: f64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_dial_rate(this, rate)
        })
    }
    fn step_dial_rate(&mut self, delta: f64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::step_dial_rate(this, delta)
        })
    }
    fn step_speed(&mut self, delta: i64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::step_speed(this, delta)
        })
    }
    fn reset_speed(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::reset_speed(this))
    }
    fn set_danmaku_area(&mut self, value: DanmakuArea) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_danmaku_area(this, value)
        })
    }
    fn set_danmaku_engine(&mut self, id: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_danmaku_engine(this, id)
        })
    }
    fn set_hdr_output(&mut self, mode: HdrOutputMode) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_hdr_output(this, mode)
        })
    }
    fn set_decode_backend(&mut self, backend: DecodeBackend) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_decode_backend(this, backend)
        })
    }
    fn set_renderer_backend(&mut self, backend: RendererBackend) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_renderer_backend(this, backend)
        })
    }
    fn set_gpu_adapter(&mut self, adapter_id: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_gpu_adapter(this, adapter_id)
        })
    }
    fn set_http_proxy(&mut self, proxy: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_http_proxy(this, proxy)
        })
    }
    fn set_http_buffers(
        &mut self,
        read_ahead_mb: i64,
        back_buffer_mb: i64,
    ) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_http_buffers(
                this,
                read_ahead_mb,
                back_buffer_mb,
            )
        })
    }
    fn set_preference(&mut self, key: String, value: bool) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_preference(this, key, value)
        })
    }
    fn set_module(&mut self, id: String, enabled: bool) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_module(this, id, enabled)
        })
    }
    fn apply_preset(&mut self, preset: FeaturePreset) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::apply_preset(this, preset)
        })
    }
    fn set_plugin_category(&mut self, category: PluginCategory) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_plugin_category(this, category)
        })
    }
    fn set_plugin_tab(&mut self, tab: PluginTab) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_plugin_tab(this, tab)
        })
    }
    fn install_plugin(&mut self, id: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::install_plugin(this, id)
        })
    }
    fn import_plugin(&mut self, source: MediaSource) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::import_plugin(this, source)
        })
    }
    fn uninstall_plugin(&mut self, id: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::uninstall_plugin(this, id)
        })
    }
    fn set_plugin_enabled(&mut self, id: String, enabled: bool) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_plugin_enabled(this, id, enabled)
        })
    }
    fn refresh_plugins(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::refresh_plugins(this))
    }
    fn open_plugin_info(&mut self, id: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::open_plugin_info(this, id)
        })
    }
    fn close_plugin_info(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::close_plugin_info(this)
        })
    }
    fn plugin_setting_toggle(
        &mut self,
        plugin_id: String,
        entry: String,
        checked: bool,
    ) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::plugin_setting_toggle(
                this, plugin_id, entry, checked,
            )
        })
    }
    fn plugin_setting_select(
        &mut self,
        plugin_id: String,
        entry: String,
        value: String,
    ) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::plugin_setting_select(this, plugin_id, entry, value)
        })
    }
    fn plugin_setting_text(
        &mut self,
        plugin_id: String,
        entry: String,
        value: String,
    ) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::plugin_setting_text(this, plugin_id, entry, value)
        })
    }
    fn plugin_setting_action(
        &mut self,
        plugin_id: String,
        entry: String,
    ) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::plugin_setting_action(this, plugin_id, entry)
        })
    }
    fn set_plugin_menu_switch(
        &mut self,
        plugin: String,
        entry: String,
        value: bool,
    ) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_plugin_menu_switch(this, plugin, entry, value)
        })
    }
    fn set_plugin_menu_color(
        &mut self,
        plugin: String,
        entry: String,
        color: PluginColor,
    ) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_plugin_menu_color(this, plugin, entry, color)
        })
    }
    fn dismiss_plugin_message(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::dismiss_plugin_message(this)
        })
    }
    fn open_resource_search(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::open_resource_search(this)
        })
    }
    fn close_resource_search(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::close_resource_search(this)
        })
    }
    fn set_resource_search_source(&mut self, source: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_resource_search_source(this, source)
        })
    }
    fn search_resources(&mut self, query: String, source: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::search_resources(this, query, source)
        })
    }
    fn preview_searched_resource(&mut self, magnet: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::preview_searched_resource(this, magnet)
        })
    }
    fn add_searched_resource(&mut self, magnet: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::add_searched_resource(this, magnet)
        })
    }
    fn call_plugin_tool(
        &mut self,
        plugin_id: String,
        tool: String,
        args_json: String,
    ) -> Result<String, CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::call_plugin_tool(this, plugin_id, tool, args_json)
        })
    }
    fn peer_set_enabled(&mut self, enabled: bool) -> Result<String, CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::peer_set_enabled(this, enabled)
        })
    }
    fn peer_status(&mut self) -> Result<String, CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::peer_status(this))
    }
    fn peer_configure_server(
        &mut self,
        enabled: bool,
        port: i64,
        device_name: String,
        auth_token: String,
        auth_mode: String,
        discoverable: bool,
    ) -> Result<String, CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::peer_configure_server(
                this,
                enabled,
                port,
                device_name,
                auth_token,
                auth_mode,
                discoverable,
            )
        })
    }
    fn peer_reveal_token(&mut self) -> Result<String, CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::peer_reveal_token(this)
        })
    }
    fn peer_regenerate_token(&mut self) -> Result<String, CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::peer_regenerate_token(this)
        })
    }
    fn peer_upsert(
        &mut self,
        id: String,
        name: String,
        base_url: String,
        token: String,
        enabled: bool,
        allow_delegate: bool,
        allow_cli: bool,
    ) -> Result<String, CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::peer_upsert(
                this,
                id,
                name,
                base_url,
                token,
                enabled,
                allow_delegate,
                allow_cli,
            )
        })
    }
    fn peer_remove(&mut self, id: String) -> Result<String, CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::peer_remove(this, id))
    }
    fn peer_discover(&mut self, timeout_ms: i64) -> Result<String, CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::peer_discover(this, timeout_ms)
        })
    }
    fn peer_probe(&mut self, id: String) -> Result<String, CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::peer_probe(this, id))
    }
    fn peer_decide_inbound(&mut self, allow: bool) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::peer_decide_inbound(this, allow)
        })
    }
    fn lan_peer_set_enabled(&mut self, enabled: bool) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::lan_peer_set_enabled(this, enabled)
        })
    }
    fn lan_peer_set_discoverable(&mut self, discoverable: bool) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::lan_peer_set_discoverable(this, discoverable)
        })
    }
    fn lan_peer_set_auth_mode(&mut self, mode: LanPeerAuthMode) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::lan_peer_set_auth_mode(this, mode)
        })
    }
    fn lan_peer_set_device_name(&mut self, name: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::lan_peer_set_device_name(this, name)
        })
    }
    fn lan_peer_set_port(&mut self, port: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::lan_peer_set_port(this, port)
        })
    }
    fn lan_peer_set_custom_token(&mut self, token: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::lan_peer_set_custom_token(this, token)
        })
    }
    fn lan_peer_copy_url(&mut self, url: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::lan_peer_copy_url(this, url)
        })
    }
    fn lan_peer_copy_token(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::lan_peer_copy_token(this)
        })
    }
    fn lan_peer_regenerate_token(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::lan_peer_regenerate_token(this)
        })
    }
    fn lan_peer_scan(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::lan_peer_scan(this))
    }
    fn lan_peer_upsert(
        &mut self,
        name: String,
        base_url: String,
        token: String,
        permissions: LanPeerPermissions,
    ) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::lan_peer_upsert(
                this,
                name,
                base_url,
                token,
                permissions,
            )
        })
    }
    fn lan_peer_probe(&mut self, id: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::lan_peer_probe(this, id)
        })
    }
    fn lan_peer_remove(&mut self, id: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::lan_peer_remove(this, id)
        })
    }
    fn plugins_tick(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::plugins_tick(this))
    }
    #[cfg(feature = "bern-module-downloads")]
    fn download_read(&mut self, name: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::download_read(this, name)
        })
    }
    fn show_notice(&mut self, notice: Notice) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::show_notice(this, notice)
        })
    }
    fn open_file(&mut self, source: MediaSource) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::open_file(this, source)
        })
    }
    #[cfg(feature = "bern-module-library")]
    fn open_library_file(
        &mut self,
        source: MediaSource,
        title: String,
    ) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::open_library_file(this, source, title)
        })
    }
    fn browser_file(
        &mut self,
        client: String,
        url: String,
        name: String,
    ) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::browser_file(this, client, url, name)
        })
    }
    fn browser_exchange(&mut self, client: String, packet: String) -> Result<String, CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::browser_exchange(this, client, packet)
        })
    }
    fn open_folder(&mut self, source: MediaSource) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::open_folder(this, source)
        })
    }
    fn show_link_prompt(&mut self, visible: bool) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::show_link_prompt(this, visible)
        })
    }
    fn show_about(&mut self, open: bool) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::show_about(this, open))
    }
    fn show_help(&mut self, open: bool) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::show_help(this, open))
    }
    fn open_link(&mut self, link: String) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::open_link(this, link))
    }
    fn choose_link(&mut self, id: String) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::choose_link(this, id))
    }
    fn cancel_link(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::cancel_link(this))
    }
    fn play_recent(&mut self, name: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::play_recent(this, name)
        })
    }
    fn continue_last(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::continue_last(this))
    }
    fn return_to_frame(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::return_to_frame(this))
    }
    fn play_media(
        &mut self,
        media: String,
        source: MediaSource,
        position: f64,
        from_stage: bool,
    ) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::play_media(
                this, media, source, position, from_stage,
            )
        })
    }
    fn play_history(
        &mut self,
        source: MediaSource,
        title: String,
        position: f64,
    ) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::play_history(this, source, title, position)
        })
    }
    fn history_removed(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::history_removed(this))
    }
    fn play(
        &mut self,
        title: String,
        episode: i64,
        still: MediaSource,
        progress: f64,
        source: MediaSource,
        from_stage: bool,
    ) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::play(
                this, title, episode, still, progress, source, from_stage,
            )
        })
    }
    #[cfg(feature = "bern-module-downloads")]
    fn play_download(
        &mut self,
        title: String,
        source: MediaSource,
        downloading: bool,
    ) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::play_download(this, title, source, downloading)
        })
    }
    #[cfg(feature = "bern-module-downloads")]
    fn download_finished(&mut self, folder: MediaSource) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::download_finished(this, folder)
        })
    }
    #[cfg(feature = "bern-module-library")]
    fn open_library_show(&mut self, id: String, home: bool) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::open_library_show(this, id, home)
        })
    }
    #[cfg(feature = "bern-module-library")]
    fn prefetch_library_show(&mut self, id: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::prefetch_library_show(this, id)
        })
    }
    #[cfg(feature = "bern-module-anime")]
    fn anime_catalog_changed(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::anime_catalog_changed(this)
        })
    }
    #[cfg(feature = "bern-module-library")]
    fn library_files_changed(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::library_files_changed(this)
        })
    }
    #[cfg(feature = "bern-module-sync")]
    fn sync_restored(
        &mut self,
        settings: bool,
        accounts: bool,
        library: bool,
        history: bool,
        sources: Vec<i64>,
    ) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::sync_restored(
                this, settings, accounts, library, history, sources,
            )
        })
    }
    fn minimize(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::minimize(this))
    }
    fn expand(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::expand(this))
    }
    fn arrive(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::arrive(this))
    }
    fn close_player(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::close_player(this))
    }
    fn toggle_pause(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::toggle_pause(this))
    }
    fn toggle_mute(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::toggle_mute(this))
    }
    fn set_muted(&mut self, muted: bool) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::set_muted(this, muted))
    }
    fn set_debug_hud(&mut self, enabled: bool) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_debug_hud(this, enabled)
        })
    }
    fn toggle_debug_hud(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::toggle_debug_hud(this))
    }
    fn player_tick(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::player_tick(this))
    }
    #[cfg(feature = "bern-module-remote")]
    fn remote_control(&mut self, action: String, args: String) -> Result<String, CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::remote_control(this, action, args)
        })
    }
    fn seek(&mut self, progress: f64) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::seek(this, progress))
    }
    fn skip(&mut self, seconds: f64) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::skip(this, seconds))
    }
    fn seek_chapter(&mut self, id: i64) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::seek_chapter(this, id))
    }
    fn skip_segment(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::skip_segment(this))
    }
    fn select_episode(&mut self, episode: i64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::select_episode(this, episode)
        })
    }
    fn change_episode(&mut self, delta: i64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::change_episode(this, delta)
        })
    }
    fn player_panel(&mut self, visible: bool) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::player_panel(this, visible)
        })
    }
    fn player_tab(&mut self, tab: PlayerTab) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::player_tab(this, tab))
    }
    fn select_subtitle_track(&mut self, id: i64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::select_subtitle_track(this, id)
        })
    }
    fn select_audio_track(&mut self, id: i64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::select_audio_track(this, id)
        })
    }
    fn set_enhancement(&mut self, value: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_enhancement(this, value)
        })
    }
    fn set_filter(&mut self, value: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_filter(this, value)
        })
    }
    fn set_enhancement_page(&mut self, page: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_enhancement_page(this, page)
        })
    }
    fn open_picture_plugins(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::open_picture_plugins(this)
        })
    }
    fn set_subtitle_supersampling(&mut self, enabled: bool) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_subtitle_supersampling(this, enabled)
        })
    }
    fn set_player_number(&mut self, key: String, value: f64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_player_number(this, key, value)
        })
    }
    fn preview_player_volume(&mut self, value: f64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::preview_player_volume(this, value)
        })
    }
    fn set_skip_intro(&mut self, value: bool) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_skip_intro(this, value)
        })
    }
    fn screenshot(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::screenshot(this))
    }
    fn set_gif_duration(&mut self, seconds: i64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_gif_duration(this, seconds)
        })
    }
    fn set_gif_quality(&mut self, quality: GifQuality) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_gif_quality(this, quality)
        })
    }
    fn export_gif(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::export_gif(this))
    }
    fn export_diagnostics(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::export_diagnostics(this)
        })
    }
    fn show_matching(&mut self, open: bool) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::show_matching(this, open)
        })
    }
    fn set_matching_target(&mut self, target: MatchingTarget) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_matching_target(this, target)
        })
    }
    fn search_matching(&mut self, query: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::search_matching(this, query)
        })
    }
    fn choose_match_show(&mut self, id: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::choose_match_show(this, id)
        })
    }
    fn choose_match_season(&mut self, id: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::choose_match_season(this, id)
        })
    }
    fn back_to_match_results(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::back_to_match_results(this)
        })
    }
    fn confirm_match_episode(&mut self, id: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::confirm_match_episode(this, id)
        })
    }
    fn block_media_match(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::block_media_match(this)
        })
    }
    fn skip_danmaku_preload(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::skip_danmaku_preload(this)
        })
    }
    fn cancel_danmaku_preload(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::cancel_danmaku_preload(this)
        })
    }
    fn send_danmaku(&mut self, text: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::send_danmaku(this, text)
        })
    }
    fn set_danmaku_number(&mut self, key: String, value: f64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_danmaku_number(this, key, value)
        })
    }
    fn set_danmaku_switch(&mut self, key: String, value: bool) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_danmaku_switch(this, key, value)
        })
    }
    fn set_danmaku_shadow_style(&mut self, style: DanmakuShadowStyle) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_danmaku_shadow_style(this, style)
        })
    }
    fn set_danmaku_limits(
        &mut self,
        max_quantity: i64,
        max_lines_per_mode: i64,
    ) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_danmaku_limits(
                this,
                max_quantity,
                max_lines_per_mode,
            )
        })
    }
    fn set_danmaku_font(&mut self, family: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_danmaku_font(this, family)
        })
    }
    fn attach_danmaku_font(&mut self, source: MediaSource) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::attach_danmaku_font(this, source)
        })
    }
    fn clear_danmaku_font(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::clear_danmaku_font(this)
        })
    }
    fn add_danmaku_block_word(&mut self, word: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::add_danmaku_block_word(this, word)
        })
    }
    fn remove_danmaku_block_word(&mut self, word: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::remove_danmaku_block_word(this, word)
        })
    }
    fn set_danmaku_track_enabled(&mut self, id: i64, enabled: bool) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_danmaku_track_enabled(this, id, enabled)
        })
    }
    fn shift_danmaku_track_offset(&mut self, id: i64, seconds: f64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::shift_danmaku_track_offset(this, id, seconds)
        })
    }
    fn remove_danmaku_track(&mut self, id: i64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::remove_danmaku_track(this, id)
        })
    }
    fn mount_danmaku(&mut self, source: MediaSource) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::mount_danmaku(this, source)
        })
    }
    fn set_danmaku_offset(&mut self, seconds: f64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_danmaku_offset(this, seconds)
        })
    }
    fn shift_danmaku_offset(&mut self, seconds: f64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::shift_danmaku_offset(this, seconds)
        })
    }
    fn set_danmaku_color(&mut self, rgb: i64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_danmaku_color(this, rgb)
        })
    }
    fn set_danmaku_color_hex(&mut self, hex: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_danmaku_color_hex(this, hex)
        })
    }
    fn attach_subtitle(&mut self, source: MediaSource) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::attach_subtitle(this, source)
        })
    }
    fn set_subtitle_delay(&mut self, seconds: f64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_subtitle_delay(this, seconds)
        })
    }
    fn shift_subtitle_delay(&mut self, seconds: f64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::shift_subtitle_delay(this, seconds)
        })
    }
    fn remove_subtitle_track(&mut self, id: i64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::remove_subtitle_track(this, id)
        })
    }
    fn set_subtitle_color(&mut self, color: SubtitleColor) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_subtitle_color(this, color)
        })
    }
    fn set_subtitle_alignment(&mut self, alignment: SubtitleAlignment) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_subtitle_alignment(this, alignment)
        })
    }
    fn set_subtitle_style_number(&mut self, key: String, value: f64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_subtitle_style_number(this, key, value)
        })
    }
    fn set_subtitle_style_switch(&mut self, key: String, value: bool) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_subtitle_style_switch(this, key, value)
        })
    }
    fn set_subtitle_font(&mut self, family: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_subtitle_font(this, family)
        })
    }
    fn attach_subtitle_font(&mut self, source: MediaSource) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::attach_subtitle_font(this, source)
        })
    }
    fn clear_subtitle_font(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::clear_subtitle_font(this)
        })
    }
    fn set_accent(&mut self, accent: Accent) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_accent(this, accent)
        })
    }
    #[cfg(feature = "bern-module-account")]
    fn sign_in(&mut self, user: String, password: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::sign_in(this, user, password)
        })
    }
    #[cfg(feature = "bern-module-account")]
    fn sign_out(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::sign_out(this))
    }
    #[cfg(feature = "bern-module-account")]
    fn show_account_picker(&mut self, open: bool) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::show_account_picker(this, open)
        })
    }
    #[cfg(feature = "bern-module-account")]
    fn open_account_login(&mut self, settings_window: bool) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::open_account_login(this, settings_window)
        })
    }
    #[cfg(feature = "bern-module-account")]
    fn close_account_login(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::close_account_login(this)
        })
    }
    #[cfg(feature = "bern-module-account")]
    fn cancel_account_login(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::cancel_account_login(this)
        })
    }
    #[cfg(feature = "bern-module-account")]
    fn submit_account_login(
        &mut self,
        bangumi: bool,
        user: String,
        password: String,
        captcha: String,
    ) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::submit_account_login(
                this, bangumi, user, password, captcha,
            )
        })
    }
    #[cfg(feature = "bern-module-account")]
    fn open_bangumi_login(&mut self, settings_window: bool) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::open_bangumi_login(this, settings_window)
        })
    }
    #[cfg(feature = "bern-module-account")]
    fn refresh_bangumi_captcha(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::refresh_bangumi_captcha(this)
        })
    }
    #[cfg(feature = "bern-module-account")]
    fn close_bangumi_login(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::close_bangumi_login(this)
        })
    }
    #[cfg(feature = "bern-module-account")]
    fn bangumi_sign_in(
        &mut self,
        email: String,
        password: String,
        captcha: String,
    ) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::bangumi_sign_in(this, email, password, captcha)
        })
    }
    #[cfg(feature = "bern-module-account")]
    fn bangumi_sign_out(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::bangumi_sign_out(this))
    }
    #[cfg(feature = "bern-module-account")]
    fn check_bangumi_session(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::check_bangumi_session(this)
        })
    }
    #[cfg(feature = "bern-module-account")]
    fn dismiss_bangumi_expired(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::dismiss_bangumi_expired(this)
        })
    }
    #[cfg(feature = "bern-module-account")]
    fn bangumi_update_collection(
        &mut self,
        subject_id: i64,
        status: Option<String>,
        score: Option<i64>,
        comment: Option<String>,
        tags: Option<String>,
        private: Option<bool>,
    ) -> Result<erika::BangumiCollectionResult, CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::bangumi_update_collection(
                this, subject_id, status, score, comment, tags, private,
            )
        })
    }
    #[cfg(feature = "bern-module-account")]
    fn bangumi_mark_episodes(
        &mut self,
        subject_id: i64,
        episode_ids: Vec<i64>,
        watched: bool,
    ) -> Result<erika::BangumiCollectionResult, CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::bangumi_mark_episodes(
                this,
                subject_id,
                episode_ids,
                watched,
            )
        })
    }
    fn set_appearance(&mut self, appearance: Appearance) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_appearance(this, appearance)
        })
    }
    fn set_app_icon(&mut self, icon: AppIcon) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_app_icon(this, icon)
        })
    }
    fn expire_notice(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::expire_notice(this))
    }
    fn open_settings_page(&mut self, page: SettingsPage) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::open_settings_page(this, page)
        })
    }
    fn visit_settings_page(&mut self, page: SettingsPage) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::visit_settings_page(this, page)
        })
    }
    fn open_url(&mut self, url: String) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::open_url(this, url))
    }
    fn copy_external_ai_prompt(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::copy_external_ai_prompt(this)
        })
    }
    fn set_shortcut(&mut self, action: KeyAction, keys: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_shortcut(this, action, keys)
        })
    }
    fn reset_shortcut(&mut self, action: KeyAction) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::reset_shortcut(this, action)
        })
    }
    fn reset_shortcuts(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| commands_inner::ErikaCommandsInner::reset_shortcuts(this))
    }
    fn set_runtime_log_level(&mut self, level: RuntimeLogLevel) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::set_runtime_log_level(this, level)
        })
    }
    fn clear_runtime_logs(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::clear_runtime_logs(this)
        })
    }
    fn copy_runtime_logs(
        &mut self,
        level: RuntimeLogLevel,
        keyword: String,
    ) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::copy_runtime_logs(this, level, keyword)
        })
    }
    fn copy_runtime_log_line(&mut self, line: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::copy_runtime_log_line(this, line)
        })
    }
    fn export_runtime_logs(
        &mut self,
        target: String,
        level: RuntimeLogLevel,
        keyword: String,
    ) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            commands_inner::ErikaCommandsInner::export_runtime_logs(this, target, level, keyword)
        })
    }
}

impl commands_inner::ErikaCommandsInner for ErikaEngine {
    fn chat_save(
        &mut self,
        provider: erika::ChatProvider,
        endpoint: String,
        model: String,
        cli_command: String,
        key: String,
    ) -> Result<(), CommandError> {
        self.assistant_save(provider, endpoint, model, cli_command, key)
    }
    fn chat_test(
        &mut self,
        provider: erika::ChatProvider,
        endpoint: String,
        model: String,
        cli_command: String,
        key: String,
    ) -> Result<(), CommandError> {
        self.assistant_test(provider, endpoint, model, cli_command, key)
    }
    fn chat_clear_key(&mut self) -> Result<(), CommandError> {
        self.assistant_clear_key()
    }
    fn chat_ask(&mut self, prompt: String, context: String) -> Result<(), CommandError> {
        self.assistant_ask(prompt, context)
    }
    fn chat_cancel(&mut self) -> Result<(), CommandError> {
        self.assistant_cancel()
    }
    fn chat_approve(&mut self, allow: bool) -> Result<(), CommandError> {
        self.assistant_approve(allow)
    }
    fn chat_open_thread(&mut self, id: String) -> Result<(), CommandError> {
        self.assistant_open_thread(id)
    }
    fn chat_rename_thread(&mut self, id: String, title: String) -> Result<(), CommandError> {
        self.assistant_rename_thread(id, title)
    }
    fn chat_delete_thread(&mut self, id: String) -> Result<(), CommandError> {
        self.assistant_delete_thread(id)
    }
    fn chat_new_chat(&mut self) -> Result<(), CommandError> {
        self.assistant_new_chat()
    }
    fn chat_set_reasoning_open(&mut self, id: i64, expanded: bool) -> Result<(), CommandError> {
        self.assistant_set_reasoning_open(id, expanded)
    }

    fn open_onboarding(&mut self) -> Result<(), CommandError> {
        self.state.onboarding = onboarding::initial();
        Ok(())
    }
    fn onboarding_next(&mut self) -> Result<(), CommandError> {
        self.advance_onboarding()
    }
    fn onboarding_back(&mut self) -> Result<(), CommandError> {
        self.state.onboarding.step = (self.state.onboarding.step - 1).max(0);
        Ok(())
    }
    fn onboarding_skip(&mut self) -> Result<(), CommandError> {
        self.select_onboarding_preset(OnboardingPreset::Pure);
        self.state.onboarding.step = 3;
        Ok(())
    }
    fn onboarding_preset(&mut self, preset: OnboardingPreset) -> Result<(), CommandError> {
        self.select_onboarding_preset(preset);
        self.state.onboarding.preview_revision += 1;
        Ok(())
    }
    fn onboarding_toggle(&mut self, id: String) -> Result<(), CommandError> {
        self.toggle_onboarding_module(&id)
    }

    fn set_startup(&mut self, value: StartupPage) -> Result<(), CommandError> {
        self.state.preferences.startup = value;
        Ok(())
    }
    fn set_playback_end(&mut self, value: PlaybackEnd) -> Result<(), CommandError> {
        self.db
            .set_setting("playback.end", Some(&format!("{value:?}")));
        if self.db.setting("autoplay").is_some() {
            self.db.set_setting("autoplay", None);
        }
        self.state.preferences.playback_end = value;
        Ok(())
    }
    fn set_player_back(&mut self, value: PlayerBackAction) -> Result<(), CommandError> {
        self.db
            .set_setting("playback.back", Some(&format!("{value:?}")));
        self.state.preferences.player_back = value;
        Ok(())
    }
    fn set_language(&mut self, value: InterfaceLanguage) -> Result<(), CommandError> {
        self.state.preferences.language = value;
        self.apply_engine_config();
        Ok(())
    }
    fn set_update_channel(&mut self, value: UpdateChannel) -> Result<(), CommandError> {
        self.state.preferences.update_channel = value;
        Ok(())
    }
    fn set_speed(&mut self, value: PlaybackSpeed) -> Result<(), CommandError> {
        self.db
            .set_setting("playback.speed", Some(&format!("{value:?}")));
        self.state.preferences.speed = value;
        self.rate_override = None;
        self.apply_speed();
        self.show_speeds();
        Ok(())
    }
    fn set_rate(&mut self, rate: f64) -> Result<(), CommandError> {
        self.play_at(rate)
    }
    fn set_dial_rate(&mut self, rate: f64) -> Result<(), CommandError> {
        self.set_dial_rate_value(rate)
    }
    fn step_dial_rate(&mut self, delta: f64) -> Result<(), CommandError> {
        self.step_dial_rate_by(delta)
    }
    fn step_speed(&mut self, delta: i64) -> Result<(), CommandError> {
        self.step_speed_by(delta)
    }
    fn reset_speed(&mut self) -> Result<(), CommandError> {
        self.reset_playback_speed()
    }
    fn set_danmaku_area(&mut self, value: DanmakuArea) -> Result<(), CommandError> {
        self.db
            .set_setting("danmaku.area", Some(&format!("{value:?}")));
        self.state.preferences.danmaku_area = value;
        self.apply_danmaku();
        if self.active_danmaku_engine().is_some() {
            self.reapply_active_danmaku_engine();
        }
        Ok(())
    }
    fn set_danmaku_engine(&mut self, id: String) -> Result<(), CommandError> {
        self.set_danmaku_engine_command(id)
    }
    fn set_hdr_output(&mut self, mode: HdrOutputMode) -> Result<(), CommandError> {
        self.set_hdr_output_mode(mode);
        Ok(())
    }
    fn set_decode_backend(&mut self, backend: DecodeBackend) -> Result<(), CommandError> {
        self.set_decode_backend_mode(backend);
        Ok(())
    }
    fn set_renderer_backend(&mut self, backend: RendererBackend) -> Result<(), CommandError> {
        self.set_renderer_backend_mode(backend);
        Ok(())
    }
    fn set_gpu_adapter(&mut self, adapter_id: String) -> Result<(), CommandError> {
        self.set_gpu_adapter_id(adapter_id)
    }
    fn set_http_proxy(&mut self, proxy: String) -> Result<(), CommandError> {
        self.set_http_proxy_url(proxy)
    }
    fn set_http_buffers(
        &mut self,
        read_ahead_mb: i64,
        back_buffer_mb: i64,
    ) -> Result<(), CommandError> {
        self.set_http_buffer_sizes(read_ahead_mb, back_buffer_mb);
        Ok(())
    }
    fn set_preference(&mut self, key: String, value: bool) -> Result<(), CommandError> {
        match key.as_str() {
            "auto_updates" => self.state.preferences.auto_updates = value,
            "reduce_motion" => self.state.preferences.reduce_motion = value,
            "remember_position" => self.state.preferences.remember_position = value,
            "hardware_decode" => {
                self.state.preferences.hardware_decode = value;
                if let Some(kernel) = self.kernel.as_ref() {
                    kernel.set_hardware_decode(value);
                }
            }
            "screenshot_with_danmaku" => {
                self.state.preferences.screenshot_with_danmaku = value;
            }
            "show_danmaku" => {
                self.state.preferences.show_danmaku = value;
                self.apply_danmaku();
            }
            "auto_match" => self.state.preferences.auto_match = value,
            "load_danmaku_before_play" => self.state.preferences.load_danmaku_before_play = value,
            "sync_storage" => self.state.preferences.sync_storage = value,
            "merge_seasons" => self.state.preferences.merge_seasons = value,
            "library_sources_only" => self.state.preferences.library_sources_only = value,
            _ => {
                return Err(CommandError::new(
                    "unknown_preference",
                    "unknown preference",
                ));
            }
        }
        self.db
            .set_setting(&key, Some(if value { "true" } else { "false" }));
        if key == "merge_seasons" {
            #[cfg(feature = "bern-module-library")]
            erika_library_protocol::library::calls::history_changed();
            #[cfg(feature = "bern-module-anime")]
            erika_anime_protocol::anime::calls::history_changed();
        } else if key == "library_sources_only" {
            #[cfg(feature = "bern-module-library")]
            erika_library_protocol::library::calls::history_changed();
        }
        self.plugin_event(
            "settingsChanged",
            serde_json::json!({ "key": key, "value": value }),
        );
        Ok(())
    }
    fn set_module(&mut self, id: String, enabled: bool) -> Result<(), CommandError> {
        if !settings::ALL_MODULES.contains(&id.as_str()) {
            return Err(CommandError::new("unknown_module", "unknown module"));
        }
        let previous = self.saved_modules.clone().unwrap_or_else(|| {
            settings::ALL_MODULES
                .iter()
                .map(|id| (*id).into())
                .collect()
        });
        let mut selected = previous.clone();
        settings::change_feature(&mut selected, &id, enabled);
        let mut affected = settings::ALL_MODULES
            .iter()
            .filter(|other| **other != id)
            .filter(|other| {
                previous.iter().any(|old| old == *other) != selected.iter().any(|new| new == *other)
            })
            .map(|id| settings::feature_module(id));
        match (enabled, affected.next(), affected.next()) {
            (_, None, _) => {}
            (true, Some(module), None) => self.notify(Notice::AlsoOn { module }),
            (true, Some(first), Some(second)) => self.notify(Notice::AlsoOnBoth { first, second }),
            (false, Some(module), None) => self.notify(Notice::AlsoOff { module }),
            (false, Some(first), Some(second)) => {
                self.notify(Notice::AlsoOffBoth { first, second })
            }
        }
        self.apply_feature_selection(selected)
    }
    fn apply_preset(&mut self, preset: FeaturePreset) -> Result<(), CommandError> {
        self.state.feature_preview_revision += 1;
        let wanted: &[&str] = match preset {
            FeaturePreset::Pure => &[],
            FeaturePreset::Anime => settings::ANIME_MODULES,
            FeaturePreset::All => settings::ALL_MODULES,
        };
        self.apply_feature_selection(wanted.iter().map(|id| (*id).into()).collect())
    }
    fn set_plugin_category(&mut self, category: PluginCategory) -> Result<(), CommandError> {
        self.state.plugin_category = category;
        self.show_plugins();
        Ok(())
    }
    fn set_plugin_tab(&mut self, tab: PluginTab) -> Result<(), CommandError> {
        self.state.plugin_tab = tab;
        self.ensure_plugins_market();
        self.show_plugins();
        Ok(())
    }
    fn install_plugin(&mut self, id: String) -> Result<(), CommandError> {
        self.install_plugin_command(id)
    }
    fn import_plugin(&mut self, source: MediaSource) -> Result<(), CommandError> {
        self.import_plugin_command(source)
    }
    fn uninstall_plugin(&mut self, id: String) -> Result<(), CommandError> {
        self.uninstall_plugin_command(id)
    }
    fn set_plugin_enabled(&mut self, id: String, enabled: bool) -> Result<(), CommandError> {
        self.set_plugin_enabled_command(id, enabled)
    }
    fn refresh_plugins(&mut self) -> Result<(), CommandError> {
        self.refresh_plugins_command()
    }
    fn open_plugin_info(&mut self, id: String) -> Result<(), CommandError> {
        self.open_plugin_info_command(id)
    }
    fn close_plugin_info(&mut self) -> Result<(), CommandError> {
        self.close_plugin_info_command()
    }
    fn plugin_setting_toggle(
        &mut self,
        plugin_id: String,
        entry: String,
        checked: bool,
    ) -> Result<(), CommandError> {
        self.plugin_setting_toggle_command(plugin_id, entry, checked)
    }
    fn plugin_setting_select(
        &mut self,
        plugin_id: String,
        entry: String,
        value: String,
    ) -> Result<(), CommandError> {
        self.plugin_setting_select_command(plugin_id, entry, value)
    }
    fn plugin_setting_text(
        &mut self,
        plugin_id: String,
        entry: String,
        value: String,
    ) -> Result<(), CommandError> {
        self.plugin_setting_text_command(plugin_id, entry, value)
    }
    fn plugin_setting_action(
        &mut self,
        plugin_id: String,
        entry: String,
    ) -> Result<(), CommandError> {
        self.plugin_setting_action_command(plugin_id, entry)
    }
    fn set_plugin_menu_switch(
        &mut self,
        plugin: String,
        entry: String,
        value: bool,
    ) -> Result<(), CommandError> {
        self.set_plugin_menu_switch_command(plugin, entry, value)
    }
    fn set_plugin_menu_color(
        &mut self,
        plugin: String,
        entry: String,
        color: PluginColor,
    ) -> Result<(), CommandError> {
        self.set_plugin_menu_color_command(plugin, entry, color)
    }
    fn dismiss_plugin_message(&mut self) -> Result<(), CommandError> {
        self.dismiss_plugin_message_command()
    }
    fn open_resource_search(&mut self) -> Result<(), CommandError> {
        self.open_resource_search_command()
    }
    fn close_resource_search(&mut self) -> Result<(), CommandError> {
        self.close_resource_search_command()
    }
    fn set_resource_search_source(&mut self, source: String) -> Result<(), CommandError> {
        self.set_resource_search_source_command(source)
    }
    fn search_resources(&mut self, query: String, source: String) -> Result<(), CommandError> {
        self.search_resources_command(query, source)
    }
    fn preview_searched_resource(&mut self, magnet: String) -> Result<(), CommandError> {
        self.preview_searched_resource_command(magnet)
    }
    fn add_searched_resource(&mut self, magnet: String) -> Result<(), CommandError> {
        self.add_searched_resource_command(magnet)
    }
    fn call_plugin_tool(
        &mut self,
        plugin_id: String,
        tool: String,
        args_json: String,
    ) -> Result<String, CommandError> {
        self.call_plugin_tool_command(plugin_id, tool, args_json)
    }
    fn peer_set_enabled(&mut self, enabled: bool) -> Result<String, CommandError> {
        self.peer_set_enabled_command(enabled)
    }
    fn peer_status(&mut self) -> Result<String, CommandError> {
        self.peer_status_command()
    }
    fn peer_configure_server(
        &mut self,
        enabled: bool,
        port: i64,
        device_name: String,
        auth_token: String,
        auth_mode: String,
        discoverable: bool,
    ) -> Result<String, CommandError> {
        self.peer_configure_server_command(
            enabled,
            port,
            device_name,
            auth_token,
            auth_mode,
            discoverable,
        )
    }
    fn peer_reveal_token(&mut self) -> Result<String, CommandError> {
        self.peer_reveal_token_command()
    }
    fn peer_regenerate_token(&mut self) -> Result<String, CommandError> {
        self.peer_regenerate_token_command()
    }
    fn peer_upsert(
        &mut self,
        id: String,
        name: String,
        base_url: String,
        token: String,
        enabled: bool,
        allow_delegate: bool,
        allow_cli: bool,
    ) -> Result<String, CommandError> {
        self.peer_upsert_command(
            id,
            name,
            base_url,
            token,
            enabled,
            allow_delegate,
            allow_cli,
        )
    }
    fn peer_remove(&mut self, id: String) -> Result<String, CommandError> {
        self.peer_remove_command(id)
    }
    fn peer_discover(&mut self, timeout_ms: i64) -> Result<String, CommandError> {
        self.peer_discover_command(timeout_ms)
    }
    fn peer_probe(&mut self, id: String) -> Result<String, CommandError> {
        self.peer_probe_command(id)
    }
    fn peer_decide_inbound(&mut self, allow: bool) -> Result<(), CommandError> {
        self.peer_decide_inbound_command(allow)
    }
    fn lan_peer_set_enabled(&mut self, enabled: bool) -> Result<(), CommandError> {
        self.lan_peer_set_enabled_command(enabled)
    }
    fn lan_peer_set_discoverable(&mut self, discoverable: bool) -> Result<(), CommandError> {
        self.lan_peer_set_discoverable_command(discoverable)
    }
    fn lan_peer_set_auth_mode(&mut self, mode: LanPeerAuthMode) -> Result<(), CommandError> {
        self.lan_peer_set_auth_mode_command(mode)
    }
    fn lan_peer_set_device_name(&mut self, name: String) -> Result<(), CommandError> {
        self.lan_peer_set_device_name_command(name)
    }
    fn lan_peer_set_port(&mut self, port: String) -> Result<(), CommandError> {
        self.lan_peer_set_port_command(port)
    }
    fn lan_peer_set_custom_token(&mut self, token: String) -> Result<(), CommandError> {
        self.lan_peer_set_custom_token_command(token)
    }
    fn lan_peer_copy_url(&mut self, url: String) -> Result<(), CommandError> {
        self.lan_peer_copy_url_command(url)
    }
    fn lan_peer_copy_token(&mut self) -> Result<(), CommandError> {
        self.lan_peer_copy_token_command()
    }
    fn lan_peer_regenerate_token(&mut self) -> Result<(), CommandError> {
        self.lan_peer_regenerate_token_command()
    }
    fn lan_peer_scan(&mut self) -> Result<(), CommandError> {
        self.lan_peer_scan_command()
    }
    fn lan_peer_upsert(
        &mut self,
        name: String,
        base_url: String,
        token: String,
        permissions: LanPeerPermissions,
    ) -> Result<(), CommandError> {
        self.lan_peer_upsert_command(name, base_url, token, permissions)
    }
    fn lan_peer_probe(&mut self, id: String) -> Result<(), CommandError> {
        self.lan_peer_probe_command(id)
    }
    fn lan_peer_remove(&mut self, id: String) -> Result<(), CommandError> {
        self.lan_peer_remove_command(id)
    }
    fn plugins_tick(&mut self) -> Result<(), CommandError> {
        self.plugins_wake();
        Ok(())
    }
    #[cfg(feature = "bern-module-downloads")]
    fn download_read(&mut self, name: String) -> Result<(), CommandError> {
        self.suggest_download_folders(&name);
        Ok(())
    }
    fn show_notice(&mut self, notice: Notice) -> Result<(), CommandError> {
        self.notify(notice);
        Ok(())
    }

    fn open_file(&mut self, source: MediaSource) -> Result<(), CommandError> {
        self.open_file_from(source, bern::current_entry());
        Ok(())
    }

    #[cfg(feature = "bern-module-library")]
    fn open_library_file(
        &mut self,
        source: MediaSource,
        title: String,
    ) -> Result<(), CommandError> {
        self.open_file_named(source, Some(title), bern::current_entry());
        Ok(())
    }

    fn browser_file(
        &mut self,
        client: String,
        url: String,
        name: String,
    ) -> Result<(), CommandError> {
        self.kernel
            .as_ref()
            .ok_or_else(|| CommandError::new("no_kernel", "Playback is unavailable"))?
            .browser_file(&client, &url, &name)
            .map_err(|e| CommandError::new("browser_file", e))
    }

    fn browser_exchange(&mut self, client: String, packet: String) -> Result<String, CommandError> {
        self.kernel
            .as_ref()
            .ok_or_else(|| CommandError::new("no_kernel", "Playback is unavailable"))?
            .browser_exchange(&client, &packet)
            .map_err(|e| CommandError::new("browser_exchange", e))
    }

    fn open_folder(&mut self, source: MediaSource) -> Result<(), CommandError> {
        let entries = if let Some(path) = bern::files::file_path(&source.url) {
            queue::folder(&path)?
        } else {
            queue::folder_url(&source.url).map_err(|e| match e.code.as_str() {
                "invalid_url" | "not_a_folder" | "unreadable_source" => {
                    CommandError::new("invalid_folder", "请选择本地文件夹")
                }
                _ => e,
            })?
        };
        if entries.is_empty() {
            return Err(CommandError::new(
                "empty_folder",
                "文件夹中没有可播放的视频",
            ));
        }
        self.queue = entries;
        self.play_queue(1, true)
    }

    fn show_link_prompt(&mut self, visible: bool) -> Result<(), CommandError> {
        self.state.link_prompt = visible;
        self.state.link_invalid = false;
        Ok(())
    }

    fn show_about(&mut self, open: bool) -> Result<(), CommandError> {
        self.state.about_dialog = open;
        if open {
            self.state.help_dialog = false;
            self.state.account_picker = false;
        }
        Ok(())
    }

    fn show_help(&mut self, open: bool) -> Result<(), CommandError> {
        self.state.help_dialog = open;
        if open {
            self.state.about_dialog = false;
            self.state.account_picker = false;
        }
        Ok(())
    }

    fn open_link(&mut self, link: String) -> Result<(), CommandError> {
        let link = link.trim();
        let web = link.starts_with("http://") || link.starts_with("https://");
        if !web && !link.starts_with("magnet:") {
            // The prompt stays and says what a link looks like.
            self.state.link_invalid = true;
            return Ok(());
        }
        if link.starts_with("magnet:") {
            #[cfg(not(feature = "bern-module-downloads"))]
            return Err(CommandError::new(
                "module_unavailable",
                "此版本未包含下载模块",
            ));
            #[cfg(feature = "bern-module-downloads")]
            {
                if !self.state.features.downloads {
                    return Err(CommandError::new(
                        "downloads_disabled",
                        "请先在可选功能中启用下载，再打开磁力链接",
                    ));
                }
                self.state.link_prompt = false;
                self.state.link_invalid = false;
                erika_downloads_protocol::downloads::calls::open_add();
                erika_downloads_protocol::downloads::calls::read_link(link.to_string());
                return Ok(());
            }
        }
        // The last part of the address names it, or the whole link.
        let path = link.split(['?', '#']).next().unwrap_or(link);
        let name = path
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .filter(|name| web && !name.is_empty() && !name.contains(':'));
        let title = name
            .map(without_extension)
            .unwrap_or_else(|| link.to_string());
        self.state.link_prompt = false;
        self.state.link_invalid = false;
        // A plugin that resolves links may take it first.
        if web && self.resolve_link(link, &title) {
            return Ok(());
        }
        self.play_link(link, title);
        Ok(())
    }

    fn choose_link(&mut self, id: String) -> Result<(), CommandError> {
        self.link_chosen(id);
        Ok(())
    }

    fn cancel_link(&mut self) -> Result<(), CommandError> {
        self.cancel_resolution();
        Ok(())
    }

    fn play_recent(&mut self, name: String) -> Result<(), CommandError> {
        let recent = self
            .state
            .recents
            .iter()
            .find(|recent| recent.name == name)
            .cloned()
            .ok_or_else(|| CommandError::new("no_such_recent", "no recent video has this name"))?;
        // Where its file stopped, or what the list says of a web address.
        let (file, fingerprint) = recent
            .source
            .as_ref()
            .map(|source| self.identify(source))
            .unwrap_or((None, None));
        let (start, progress) = if file.is_some() {
            self.saved_position(file)
        } else if self.state.preferences.remember_position && recent.progress < 1.0 {
            (
                recent.remaining / (1.0 - recent.progress) * recent.progress,
                recent.progress,
            )
        } else {
            (0.0, 0.0)
        };
        self.launch_playback(player::PlaybackLaunch {
            title: without_extension(&recent.name),
            subtitle: recent
                .source
                .as_ref()
                .map(player::source_note)
                .unwrap_or(PlayingNote::LocalFile),
            still: recent.still,
            progress,
            source: recent.source,
            start,
            entry: bern::current_entry(),
            file,
            fingerprint,
            recognize: true,
            from_stage: false,
            media_playing: None,
            from_queue: false,
            preserve_start_elapsed: false,
        });
        Ok(())
    }

    fn continue_last(&mut self) -> Result<(), CommandError> {
        let name = self
            .state
            .recents
            .first()
            .map(|recent| recent.name.clone())
            .ok_or_else(|| CommandError::new("no_such_recent", "nothing played yet"))?;
        commands_inner::ErikaCommandsInner::play_recent(self, name)
    }

    fn return_to_frame(&mut self) -> Result<(), CommandError> {
        self.require_playing()?;
        self.save_history();
        self.show_recents();
        self.state.playing = false;
        self.state.expanded = false;
        self.state.paused = false;
        self.state.player.panel = false;
        self.cancel_pending_preload();
        self.preloaded_danmaku = None;
        self.unload();
        self.recycle_playback_plugins();
        Ok(())
    }

    fn play_media(
        &mut self,
        media: String,
        source: MediaSource,
        position: f64,
        from_stage: bool,
    ) -> Result<(), CommandError> {
        if !position.is_finite() || position < 0. {
            return Err(CommandError::new("invalid_time", "播放位置不正确"));
        }
        let (file, fingerprint) = self.identify(&source);
        let file = file.ok_or_else(|| CommandError::new("unknown_file", "没有这条媒体文件"))?;
        let binding = self
            .db
            .catalog_binding(file)
            .map_err(|e| CommandError::new(e.code, e.message))?
            .ok_or_else(|| CommandError::new("stale_binding", "文件的作品关联已更改"))?;
        let mut start = position;
        if !media.is_empty() {
            let id = erika_catalog::MediaId::parse(&media)
                .map_err(|e| CommandError::new("invalid_media", e.message))?;
            let node = self
                .db
                .catalog_node(&id)
                .map_err(|e| CommandError::new(e.code, e.message))?
                .ok_or_else(|| CommandError::new("unknown_media", "没有这条影片或分集"))?;
            let item = binding
                .items
                .iter()
                .find(|i| i.media == node.id)
                .filter(|_| binding.has_item_positions())
                .ok_or_else(|| CommandError::new("stale_binding", "文件的分集关联已更改"))?;
            let begin = item.start_seconds.unwrap_or(0.);
            if start < begin || binding.item_end(item).is_some_and(|end| start >= end) {
                start = begin;
            }
        } else if binding.items.is_empty() {
            return Err(CommandError::new("stale_binding", "文件的作品关联已更改"));
        }
        // The caller selected a canonical chapter. Saved progress must never
        // replace its absolute timestamp (including when duration is unknown).
        self.launch_playback(player::PlaybackLaunch {
            title: self.source_name(&source),
            subtitle: player::source_note(&source),
            still: no_picture(),
            progress: 0.,
            source: Some(source),
            start,
            entry: bern::current_entry(),
            file: Some(file),
            fingerprint,
            recognize: true,
            from_stage,
            media_playing: None,
            from_queue: false,
            preserve_start_elapsed: true,
        });
        Ok(())
    }

    fn play_history(
        &mut self,
        source: MediaSource,
        title: String,
        position: f64,
    ) -> Result<(), CommandError> {
        if !position.is_finite() || position < 0.0 {
            return Err(CommandError::new("invalid_time", "播放位置不正确"));
        }
        if source.url.trim().is_empty() {
            return Err(CommandError::new("invalid_source", "播放地址为空"));
        }
        let trimmed = title.trim();
        let display_title = if !trimmed.is_empty() {
            without_extension(trimmed)
        } else {
            self.source_name(&source)
        };
        let (file, fingerprint) = self.identify(&source);
        let (start, progress) = if !self.state.preferences.remember_position {
            (0.0, 0.0)
        } else if let Some(file_id) = file
            && self.db.progress(file_id).is_some()
        {
            self.saved_position(Some(file_id))
        } else {
            (history::resume_point(position, 0.0), 0.0)
        };
        self.launch_playback(player::PlaybackLaunch {
            title: display_title,
            subtitle: player::source_note(&source),
            still: no_picture(),
            progress,
            source: Some(source),
            start,
            entry: bern::current_entry(),
            file,
            fingerprint,
            recognize: true,
            from_stage: false,
            media_playing: None,
            from_queue: false,
            preserve_start_elapsed: false,
        });
        Ok(())
    }

    fn history_removed(&mut self) -> Result<(), CommandError> {
        self.show_recents();
        Ok(())
    }

    fn play(
        &mut self,
        title: String,
        episode: i64,
        still: MediaSource,
        progress: f64,
        source: MediaSource,
        from_stage: bool,
    ) -> Result<(), CommandError> {
        if source.url.is_empty() {
            self.notify(Notice::NoEpisodeFile);
            return Ok(());
        }
        let (file, fingerprint) = self.identify(&source);
        let (start, saved) = self.saved_position(file);
        self.launch_playback(player::PlaybackLaunch {
            title,
            subtitle: PlayingNote::Episode { episode },
            still,
            progress: if file.is_some() { saved } else { progress },
            source: Some(source),
            start,
            entry: bern::current_entry(),
            file,
            fingerprint,
            recognize: true,
            from_stage,
            media_playing: None,
            from_queue: false,
            preserve_start_elapsed: false,
        });
        Ok(())
    }

    #[cfg(feature = "bern-module-downloads")]
    fn play_download(
        &mut self,
        title: String,
        source: MediaSource,
        downloading: bool,
    ) -> Result<(), CommandError> {
        // A finished file is read like any other, so it is recognized and
        // its danmaku come; a stream is played as it arrives.
        let (file, fingerprint) = if downloading {
            (None, None)
        } else {
            self.identify(&source)
        };
        let (start, progress) = self.saved_position(file);
        self.launch_playback(player::PlaybackLaunch {
            title,
            subtitle: if downloading {
                PlayingNote::Downloading
            } else {
                PlayingNote::Downloaded
            },
            still: no_picture(),
            progress,
            source: Some(source),
            start,
            entry: bern::current_entry(),
            file,
            fingerprint,
            recognize: !downloading,
            from_stage: false,
            media_playing: None,
            from_queue: false,
            preserve_start_elapsed: false,
        });
        Ok(())
    }

    #[cfg(feature = "bern-module-downloads")]
    fn download_finished(&mut self, folder: MediaSource) -> Result<(), CommandError> {
        self.invalidate_plugin_library_cache();
        // Downloads are anime until the user says otherwise in the sources.
        #[cfg(feature = "bern-module-library")]
        erika_library_protocol::library::calls::add_folder(
            folder,
            erika_library_protocol::library::SourceContent::Anime,
        );
        Ok(())
    }

    #[cfg(feature = "bern-module-library")]
    fn open_library_show(&mut self, id: String, home: bool) -> Result<(), CommandError> {
        #[cfg(feature = "bern-module-anime")]
        if home {
            erika_anime_protocol::anime::calls::open(id);
        } else {
            erika_anime_protocol::anime::calls::open_from_library(id);
        }
        Ok(())
    }

    #[cfg(feature = "bern-module-library")]
    fn prefetch_library_show(&mut self, id: String) -> Result<(), CommandError> {
        #[cfg(feature = "bern-module-anime")]
        erika_anime_protocol::anime::calls::prefetch(id);
        Ok(())
    }

    #[cfg(feature = "bern-module-anime")]
    fn anime_catalog_changed(&mut self) -> Result<(), CommandError> {
        self.invalidate_plugin_library_cache();
        #[cfg(feature = "bern-module-library")]
        erika_library_protocol::library::calls::history_changed();
        Ok(())
    }

    #[cfg(feature = "bern-module-library")]
    fn library_files_changed(&mut self) -> Result<(), CommandError> {
        self.invalidate_plugin_library_cache();
        #[cfg(feature = "bern-module-anime")]
        erika_anime_protocol::anime::calls::history_changed();
        Ok(())
    }

    #[cfg(feature = "bern-module-sync")]
    fn sync_restored(
        &mut self,
        settings: bool,
        accounts: bool,
        library: bool,
        history: bool,
        sources: Vec<i64>,
    ) -> Result<(), CommandError> {
        self.take_synced(settings, accounts, library, history, sources);
        Ok(())
    }

    fn minimize(&mut self) -> Result<(), CommandError> {
        self.require_playing()?;
        self.capture_still_now();
        self.state.expanded = false;
        self.state.player.panel = false;
        self.state.player.arriving = false;
        Ok(())
    }

    fn expand(&mut self) -> Result<(), CommandError> {
        self.require_playing()?;
        // The mini player's picture flies into the frame.
        if !self.state.expanded {
            self.capture_still_now();
            self.state.player.flies_in = true;
            self.state.player.arriving = true;
        }
        self.state.expanded = true;
        Ok(())
    }

    fn arrive(&mut self) -> Result<(), CommandError> {
        self.state.player.arriving = false;
        Ok(())
    }

    fn close_player(&mut self) -> Result<(), CommandError> {
        self.close_player_now();
        Ok(())
    }

    fn toggle_pause(&mut self) -> Result<(), CommandError> {
        self.require_playing()?;
        self.toggle();
        self.state.player.feedback = true;
        self.feedback_remaining = 0.5;
        Ok(())
    }

    fn toggle_mute(&mut self) -> Result<(), CommandError> {
        let next = !self.state.player.muted;
        self.set_muted_state(next);
        Ok(())
    }

    fn set_muted(&mut self, muted: bool) -> Result<(), CommandError> {
        self.set_muted_state(muted);
        Ok(())
    }

    fn set_debug_hud(&mut self, enabled: bool) -> Result<(), CommandError> {
        self.set_debug_hud_state(enabled);
        Ok(())
    }

    fn toggle_debug_hud(&mut self) -> Result<(), CommandError> {
        let next = !self.state.player.debug_hud;
        self.set_debug_hud_state(next);
        Ok(())
    }

    fn player_tick(&mut self) -> Result<(), CommandError> {
        self.tick_player();
        Ok(())
    }
    #[cfg(feature = "bern-module-remote")]
    fn remote_control(&mut self, action: String, args: String) -> Result<String, CommandError> {
        Ok(self.remote_control_request(&action, &args))
    }
    fn seek(&mut self, progress: f64) -> Result<(), CommandError> {
        self.require_playing()?;
        if !progress.is_finite() {
            return Err(CommandError::new(
                "invalid_progress",
                "progress must be finite",
            ));
        }
        let length = if self.state.video {
            self.state.duration
        } else {
            LENGTH
        };
        self.update_position(progress.clamp(0.0, 1.0) * length);
        Ok(())
    }
    fn skip(&mut self, seconds: f64) -> Result<(), CommandError> {
        self.require_playing()?;
        if !seconds.is_finite() {
            return Err(CommandError::new("invalid_time", "time must be finite"));
        }
        self.update_position(self.state.elapsed + seconds);
        Ok(())
    }
    fn seek_chapter(&mut self, id: i64) -> Result<(), CommandError> {
        self.jump_to_chapter(id)
    }
    fn skip_segment(&mut self) -> Result<(), CommandError> {
        self.skip_current_segment()
    }
    fn select_episode(&mut self, episode: i64) -> Result<(), CommandError> {
        self.player_episode(episode)
    }
    fn change_episode(&mut self, delta: i64) -> Result<(), CommandError> {
        self.player_episode(self.state.player.queue_index.saturating_add(delta))
    }
    fn player_panel(&mut self, visible: bool) -> Result<(), CommandError> {
        self.require_playing()?;
        self.state.player.panel = visible;
        self.normalize_player_tab();
        if !visible {
            self.set_enhancement_page(String::new());
        }
        Ok(())
    }
    fn player_tab(&mut self, tab: PlayerTab) -> Result<(), CommandError> {
        self.require_playing()?;
        self.state.player.tab = tab;
        self.normalize_player_tab();
        self.state.player.panel = true;
        self.set_enhancement_page(String::new());
        Ok(())
    }
    fn select_subtitle_track(&mut self, id: i64) -> Result<(), CommandError> {
        self.select_subtitle(id)
    }
    fn select_audio_track(&mut self, id: i64) -> Result<(), CommandError> {
        self.select_audio(id)
    }
    fn set_enhancement(&mut self, value: String) -> Result<(), CommandError> {
        let id = enhance::normalize_id(&value);
        self.db.set_setting("player.enhancement", Some(&id));
        self.state.player.enhancement = id;
        self.refresh_enhancements();
        self.apply_enhancement();
        Ok(())
    }
    fn set_filter(&mut self, value: String) -> Result<(), CommandError> {
        let id = enhance::normalize_id(&value);
        self.db.set_setting("player.filter", Some(&id));
        self.state.player.filter = id;
        self.refresh_enhancements();
        self.apply_filter();
        Ok(())
    }
    fn set_enhancement_page(&mut self, page: String) -> Result<(), CommandError> {
        ErikaEngine::set_enhancement_page(self, page);
        Ok(())
    }
    fn open_picture_plugins(&mut self) -> Result<(), CommandError> {
        self.state.plugin_category = PluginCategory::Picture;
        self.state.plugin_tab = PluginTab::Market;
        self.show_plugins();
        commands_inner::ErikaCommandsInner::open_settings_page(self, SettingsPage::Plugins)
    }
    fn set_subtitle_supersampling(&mut self, enabled: bool) -> Result<(), CommandError> {
        self.state.player.subtitle_supersampling = enabled;
        self.db.set_setting(
            "subtitle_supersampling",
            Some(if enabled { "true" } else { "false" }),
        );
        if let Some(kernel) = self.kernel() {
            kernel.set_subtitle_supersampling(enabled);
        }
        Ok(())
    }
    fn set_player_number(&mut self, key: String, value: f64) -> Result<(), CommandError> {
        self.player_number(&key, value)
    }
    fn preview_player_volume(&mut self, value: f64) -> Result<(), CommandError> {
        self.preview_volume(value)
    }
    fn set_skip_intro(&mut self, value: bool) -> Result<(), CommandError> {
        self.state.player.skip_intro = value;
        self.db
            .set_setting("skip_segments", Some(if value { "true" } else { "false" }));
        self.update_chapter_position();
        Ok(())
    }
    fn screenshot(&mut self) -> Result<(), CommandError> {
        self.require_playing()?;
        self.save_screenshot()
    }
    fn set_gif_duration(&mut self, seconds: i64) -> Result<(), CommandError> {
        self.set_gif_duration_seconds(seconds);
        Ok(())
    }
    fn set_gif_quality(&mut self, quality: GifQuality) -> Result<(), CommandError> {
        self.set_gif_quality_mode(quality);
        Ok(())
    }
    fn export_gif(&mut self) -> Result<(), CommandError> {
        self.start_export_gif()
    }
    fn export_diagnostics(&mut self) -> Result<(), CommandError> {
        self.start_export_diagnostics()
    }
    fn show_matching(&mut self, open: bool) -> Result<(), CommandError> {
        self.require_playing()?;
        if open {
            self.capture_match_revisions()?;
        }
        self.state.matching.open = open;
        Ok(())
    }
    fn set_matching_target(&mut self, target: MatchingTarget) -> Result<(), CommandError> {
        self.require_playing()?;
        self.reset_match_picker(target);
        self.capture_match_revisions()
    }
    fn search_matching(&mut self, query: String) -> Result<(), CommandError> {
        self.search_match(query)
    }
    fn choose_match_show(&mut self, id: String) -> Result<(), CommandError> {
        self.choose_show(id)
    }
    fn choose_match_season(&mut self, id: String) -> Result<(), CommandError> {
        self.choose_catalog_season(id)
    }
    fn back_to_match_results(&mut self) -> Result<(), CommandError> {
        self.search_revision += 1;
        self.match_previews_active = 0;
        self.match_preview_queue.clear();
        self.state.matching.selected = None;
        self.state.matching.episodes.clear();
        self.state.matching.seasons.clear();
        self.state.matching.season.clear();
        self.state.matching.error.clear();
        self.state.matching.loading = false;
        self.catalog_picker.work = None;
        self.catalog_picker.season = None;
        self.match_details = None;
        Ok(())
    }
    fn confirm_match_episode(&mut self, id: String) -> Result<(), CommandError> {
        self.confirm_episode(id)
    }
    fn block_media_match(&mut self) -> Result<(), CommandError> {
        self.block_catalog_match()
    }
    fn skip_danmaku_preload(&mut self) -> Result<(), CommandError> {
        if self.pending_playback.is_some() {
            self.finish_pending_playback();
        } else if self.state.player.loading.active {
            self.cancel_pending_preload();
        }
        Ok(())
    }
    fn cancel_danmaku_preload(&mut self) -> Result<(), CommandError> {
        self.cancel_pending_preload();
        Ok(())
    }
    fn send_danmaku(&mut self, text: String) -> Result<(), CommandError> {
        self.require_playing()?;
        if !self.state.features.danmaku {
            return Err(CommandError::new(
                "feature_disabled",
                "danmaku must be enabled",
            ));
        }
        self.send_online_danmaku(text)
    }
    fn set_danmaku_number(&mut self, key: String, value: f64) -> Result<(), CommandError> {
        self.danmaku_number(&key, value)
    }
    fn set_danmaku_switch(&mut self, key: String, value: bool) -> Result<(), CommandError> {
        self.danmaku_switch(&key, value)
    }
    fn set_danmaku_shadow_style(&mut self, style: DanmakuShadowStyle) -> Result<(), CommandError> {
        self.set_danmaku_shadow(style);
        Ok(())
    }
    fn set_danmaku_limits(
        &mut self,
        max_quantity: i64,
        max_lines_per_mode: i64,
    ) -> Result<(), CommandError> {
        self.set_danmaku_density_limits(max_quantity, max_lines_per_mode);
        Ok(())
    }
    fn set_danmaku_font(&mut self, family: String) -> Result<(), CommandError> {
        self.set_danmaku_font_family(family);
        Ok(())
    }
    fn attach_danmaku_font(&mut self, source: MediaSource) -> Result<(), CommandError> {
        self.attach_danmaku_font_file(&source);
        Ok(())
    }
    fn clear_danmaku_font(&mut self) -> Result<(), CommandError> {
        self.clear_danmaku_custom_font();
        Ok(())
    }
    fn add_danmaku_block_word(&mut self, word: String) -> Result<(), CommandError> {
        self.add_block_word(word);
        Ok(())
    }
    fn remove_danmaku_block_word(&mut self, word: String) -> Result<(), CommandError> {
        self.remove_block_word(word);
        Ok(())
    }
    fn set_danmaku_track_enabled(&mut self, id: i64, enabled: bool) -> Result<(), CommandError> {
        self.danmaku_track_enabled(id, enabled);
        Ok(())
    }
    fn shift_danmaku_track_offset(&mut self, id: i64, seconds: f64) -> Result<(), CommandError> {
        self.danmaku_track_shift_offset(id, seconds)
    }
    fn remove_danmaku_track(&mut self, id: i64) -> Result<(), CommandError> {
        self.danmaku_track_remove(id);
        Ok(())
    }
    fn mount_danmaku(&mut self, source: MediaSource) -> Result<(), CommandError> {
        self.mount_danmaku_file(&source);
        Ok(())
    }
    fn set_danmaku_offset(&mut self, seconds: f64) -> Result<(), CommandError> {
        self.set_offset(seconds)
    }
    fn shift_danmaku_offset(&mut self, seconds: f64) -> Result<(), CommandError> {
        self.shift_offset(seconds)
    }
    fn set_danmaku_color(&mut self, rgb: i64) -> Result<(), CommandError> {
        self.set_send_color(rgb)
    }
    fn set_danmaku_color_hex(&mut self, hex: String) -> Result<(), CommandError> {
        self.set_send_color_hex(&hex)
    }
    fn attach_subtitle(&mut self, source: MediaSource) -> Result<(), CommandError> {
        self.require_playing()?;
        if !self.state.video {
            return Err(CommandError::new("no_video", "请先打开视频"));
        }
        self.add_subtitle(&source);
        Ok(())
    }
    fn set_subtitle_delay(&mut self, seconds: f64) -> Result<(), CommandError> {
        self.set_subtitle_delay_seconds(seconds)
    }
    fn shift_subtitle_delay(&mut self, seconds: f64) -> Result<(), CommandError> {
        self.shift_subtitle_delay_seconds(seconds)
    }
    fn remove_subtitle_track(&mut self, id: i64) -> Result<(), CommandError> {
        self.remove_external_subtitle(id)
    }
    fn set_subtitle_color(&mut self, color: SubtitleColor) -> Result<(), CommandError> {
        self.set_subtitle_style_color(color);
        Ok(())
    }
    fn set_subtitle_alignment(&mut self, alignment: SubtitleAlignment) -> Result<(), CommandError> {
        self.set_subtitle_style_alignment(alignment);
        Ok(())
    }
    fn set_subtitle_style_number(&mut self, key: String, value: f64) -> Result<(), CommandError> {
        self.subtitle_style_number(&key, value)
    }
    fn set_subtitle_style_switch(&mut self, key: String, value: bool) -> Result<(), CommandError> {
        self.subtitle_style_switch(&key, value)
    }
    fn set_subtitle_font(&mut self, family: String) -> Result<(), CommandError> {
        self.set_subtitle_font_family(family);
        Ok(())
    }
    fn attach_subtitle_font(&mut self, source: MediaSource) -> Result<(), CommandError> {
        self.attach_subtitle_font_file(&source)
    }
    fn clear_subtitle_font(&mut self) -> Result<(), CommandError> {
        self.clear_subtitle_custom_font();
        Ok(())
    }

    fn set_accent(&mut self, accent: Accent) -> Result<(), CommandError> {
        self.state.accent = accent;
        self.save_welcome_preferences()?;
        Ok(())
    }

    #[cfg(feature = "bern-module-account")]
    fn sign_in(&mut self, user: String, password: String) -> Result<(), CommandError> {
        self.require_account()?;
        self.sign_in_started(user, password);
        Ok(())
    }

    #[cfg(feature = "bern-module-account")]
    fn sign_out(&mut self) -> Result<(), CommandError> {
        self.require_account()?;
        self.sign_out_now();
        Ok(())
    }

    #[cfg(feature = "bern-module-account")]
    fn show_account_picker(&mut self, open: bool) -> Result<(), CommandError> {
        self.require_account()?;
        self.state.account_picker = open;
        Ok(())
    }

    #[cfg(feature = "bern-module-account")]
    fn open_account_login(&mut self, settings_window: bool) -> Result<(), CommandError> {
        self.require_account()?;
        self.state.account_picker = false;
        self.open_account_prompt(settings_window);
        Ok(())
    }
    #[cfg(feature = "bern-module-account")]
    fn close_account_login(&mut self) -> Result<(), CommandError> {
        self.require_account()?;
        self.close_account_prompt();
        Ok(())
    }

    #[cfg(feature = "bern-module-account")]
    fn cancel_account_login(&mut self) -> Result<(), CommandError> {
        self.require_account()?;
        self.close_account_prompt();
        self.close_bangumi();
        Ok(())
    }
    #[cfg(feature = "bern-module-account")]
    fn submit_account_login(
        &mut self,
        bangumi: bool,
        user: String,
        password: String,
        captcha: String,
    ) -> Result<(), CommandError> {
        self.require_account()?;
        if bangumi && self.state.bangumi.prompt {
            self.submit_bangumi(user, password, captcha);
        } else if !bangumi && self.state.account_status.prompt {
            self.sign_in_started(user, password);
        }
        Ok(())
    }

    #[cfg(feature = "bern-module-account")]
    fn open_bangumi_login(&mut self, settings_window: bool) -> Result<(), CommandError> {
        self.require_account()?;
        self.state.account_picker = false;
        self.close_account_prompt();
        self.open_bangumi(settings_window);
        Ok(())
    }
    #[cfg(feature = "bern-module-account")]
    fn refresh_bangumi_captcha(&mut self) -> Result<(), CommandError> {
        self.require_account()?;
        self.prepare_bangumi();
        Ok(())
    }
    #[cfg(feature = "bern-module-account")]
    fn close_bangumi_login(&mut self) -> Result<(), CommandError> {
        self.require_account()?;
        self.close_bangumi();
        Ok(())
    }
    #[cfg(feature = "bern-module-account")]
    fn bangumi_sign_in(
        &mut self,
        email: String,
        password: String,
        captcha: String,
    ) -> Result<(), CommandError> {
        self.require_account()?;
        self.submit_bangumi(email, password, captcha);
        Ok(())
    }
    #[cfg(feature = "bern-module-account")]
    fn bangumi_sign_out(&mut self) -> Result<(), CommandError> {
        self.require_account()?;
        self.forget_bangumi()
    }
    #[cfg(feature = "bern-module-account")]
    fn check_bangumi_session(&mut self) -> Result<(), CommandError> {
        self.require_account()?;
        self.check_bangumi();
        Ok(())
    }
    #[cfg(feature = "bern-module-account")]
    fn dismiss_bangumi_expired(&mut self) -> Result<(), CommandError> {
        self.require_account()?;
        self.state.bangumi.expired = false;
        Ok(())
    }
    #[cfg(feature = "bern-module-account")]
    fn bangumi_update_collection(
        &mut self,
        subject_id: i64,
        status: Option<String>,
        score: Option<i64>,
        comment: Option<String>,
        tags: Option<String>,
        private: Option<bool>,
    ) -> Result<erika::BangumiCollectionResult, CommandError> {
        self.require_account()?;
        self.bangumi_update_collection(subject_id, status, score, comment, tags, private)
    }
    #[cfg(feature = "bern-module-account")]
    fn bangumi_mark_episodes(
        &mut self,
        subject_id: i64,
        episode_ids: Vec<i64>,
        watched: bool,
    ) -> Result<erika::BangumiCollectionResult, CommandError> {
        self.require_account()?;
        self.bangumi_mark_episodes(subject_id, episode_ids, watched)
    }

    fn set_appearance(&mut self, appearance: Appearance) -> Result<(), CommandError> {
        self.state.appearance = appearance;
        self.save_welcome_preferences()?;
        Ok(())
    }
    fn set_app_icon(&mut self, icon: AppIcon) -> Result<(), CommandError> {
        self.db
            .set_setting("appearance.icon", Some(&format!("{icon:?}")));
        self.state.app_icon = icon;
        Ok(())
    }
    fn expire_notice(&mut self) -> Result<(), CommandError> {
        if self
            .notice_at
            .is_some_and(|at| at.elapsed() >= std::time::Duration::from_secs(3))
        {
            self.state.notice = None;
            self.state.has_notice = false;
            self.notice_at = None;
        }
        Ok(())
    }
    fn open_settings_page(&mut self, page: SettingsPage) -> Result<(), CommandError> {
        self.state.settings_page = page.clone();
        self.state.settings_open_revision += 1;
        commands_inner::ErikaCommandsInner::visit_settings_page(self, page)
    }
    fn visit_settings_page(&mut self, page: SettingsPage) -> Result<(), CommandError> {
        match page {
            SettingsPage::Plugins => self.ensure_plugins_market(),
            SettingsPage::Enhance => self.ensure_enhancements_probed(),
            SettingsPage::Player => self.refresh_gpu_adapters(),
            #[cfg(feature = "bern-agent")]
            SettingsPage::Remote => self.sync_lan_peers_state(),
            SettingsPage::Logs => self.sync_runtime_logs_on_visit(),
            _ => {}
        }
        self.ensure_settings_plugins_for(page);
        Ok(())
    }
    fn open_url(&mut self, url: String) -> Result<(), CommandError> {
        links::open(&url)
    }

    fn copy_external_ai_prompt(&mut self) -> Result<(), CommandError> {
        match bern::external_ai::copy_prompt() {
            Ok(_) => {
                self.notify(Notice::ExternalAiPromptCopied);
            }
            Err(error) => {
                if error.code == "skill_unavailable" {
                    self.notify(Notice::ExternalAiUnavailable);
                } else {
                    self.notify(Notice::OperationFailed {
                        reason: error.message,
                    });
                }
            }
        }
        Ok(())
    }

    fn set_shortcut(&mut self, action: KeyAction, keys: String) -> Result<(), CommandError> {
        self.change_shortcut(action, keys)
    }

    fn reset_shortcut(&mut self, action: KeyAction) -> Result<(), CommandError> {
        self.reset_shortcut_of(action)
    }

    fn reset_shortcuts(&mut self) -> Result<(), CommandError> {
        self.reset_all_shortcuts();
        Ok(())
    }

    fn set_runtime_log_level(&mut self, level: RuntimeLogLevel) -> Result<(), CommandError> {
        self.set_runtime_log_level_command(level)
    }

    fn clear_runtime_logs(&mut self) -> Result<(), CommandError> {
        self.clear_runtime_logs_command()
    }

    fn copy_runtime_logs(
        &mut self,
        level: RuntimeLogLevel,
        keyword: String,
    ) -> Result<(), CommandError> {
        self.copy_runtime_logs_command(level, keyword)
    }

    fn copy_runtime_log_line(&mut self, line: String) -> Result<(), CommandError> {
        self.copy_runtime_log_line_command(line)
    }

    fn export_runtime_logs(
        &mut self,
        target: String,
        level: RuntimeLogLevel,
        keyword: String,
    ) -> Result<(), CommandError> {
        self.export_runtime_logs_command(target, level, keyword)
    }
}

impl ErikaEngine {
    pub(crate) fn close_player_now(&mut self) {
        if self.state.playing {
            self.save_history();
            self.show_recents();
        }
        self.state.playing = false;
        self.state.expanded = false;
        self.state.paused = false;
        self.state.player.arriving = false;
        self.state.player.panel = false;
        self.state.player.feedback = false;
        self.feedback_remaining = 0.0;
        self.cancel_pending_preload();
        self.preloaded_danmaku = None;
        self.unload();
        self.plugins_new_video();
        self.recycle_playback_plugins();
        self.file = None;
        self.still_path = None;
        self.saved_at = 0.0;
        self.episode_playing = None;
        self.media_playing = None;
        self.catalog_playback = Default::default();
        self.danmaku_binding = None;
        self.match_revision += 1;
        self.search_revision += 1;
        self.danmaku_sources.clear();
        self.catalog_picker = Default::default();
        self.match_details = None;
        self.match_previews.clear();
        self.match_preview_queue.clear();
        self.match_preview_queue.shrink_to_fit();
        self.match_previews_active = 0;
        self.online_danmaku_count = 0;
        self.queue.clear();
        self.queue.shrink_to_fit();
        self.state.matching = matching::initial();
        self.progress_strip_filled = None;
        let player = &mut self.state.player;
        player.episode_list.clear();
        player.episode_list.shrink_to_fit();
        player.episodes = false;
        if player.tab == PlayerTab::Playlist {
            player.tab = PlayerTab::Playback;
        }
        player.has_previous = false;
        player.has_next = false;
        player.queue_index = 1;
        player.subtitle_tracks.clear();
        player.subtitle_tracks.shrink_to_fit();
        player.audio_tracks.clear();
        player.audio_tracks.shrink_to_fit();
        player.subtitle_track = -1;
        player.audio_track = -1;
        player.subtitle_name.clear();
        player.audio_name.clear();
        player.video_info.clear();
        player.subtitle_file.clear();
        player.subtitle_delay = 0.0;
        player.subtitle_delay_text = "0.0s".into();
        player.subtitle_now.clear();
        player.container_info.clear();
        player.diagnostics_summary.clear();
        player.danmaku_tracks.clear();
        player.danmaku_tracks.shrink_to_fit();
        player.has_danmaku_tracks = false;
        player.danmaku_source.clear();
        player.danmaku_count = 0;
        player.sending_danmaku = false;
        player.chapters.clear();
        player.chapters.shrink_to_fit();
        player.has_chapters = false;
        player.current_chapter = -1;
        player.skip_kind = SkipKind::None;
        player.progress_strip.clear();
        player.progress_strip.shrink_to_fit();
        player.progress_strip_shown = false;
        player.danmaku_density.clear();
        player.danmaku_density.shrink_to_fit();
        player.danmaku_density_shown = false;
        self.db.shrink_memory();
    }

    /// Play the web address `link` under `title`.
    pub(crate) fn play_link(&mut self, link: &str, title: String) {
        self.play_link_from(link, title, Vec::new(), bern::current_entry());
    }

    pub(crate) fn play_link_from(
        &mut self,
        link: &str,
        title: String,
        headers: Vec<(String, String)>,
        entry: Option<bern::Entry>,
    ) {
        self.start(title, PlayingNote::Link, no_picture(), 0.0);
        let source = MediaSource::new(link);
        self.prepare_queue(&source);
        self.load_transport(Some(source), 0.0, headers, entry);
    }
}

impl erika::Engine for ErikaEngine {
    /// Work done on other threads comes back; once as the app starts, the
    /// account's token is renewed when it is old.
    fn wake(&mut self) {
        self.runtime_logs_wake();
        #[cfg(feature = "bern-agent")]
        {
            self.chat_wake();
            self.peers_wake();
        }
        self.take_probed_capabilities();
        self.take_kernel_results();
        self.take_export_results();
        self.plugins_wake();
        #[cfg(feature = "bern-module-account")]
        {
            self.take_account_results();
            self.take_bangumi_results();
            self.check_bangumi();
        }
        self.refresh_playing_catalog();
        self.take_found();
        self.wake_remote_sessions();
        #[cfg(feature = "bern-module-account")]
        self.renew_when_old();
        self.sync.record_wake(&self.state);
    }

    fn take_dirty_fields(&mut self) -> Option<Vec<usize>> {
        let mut dirty = self.sync.take_dirty(&self.state);
        for field in std::mem::take(&mut self.extra_dirty_fields) {
            if !dirty.contains(&field) {
                dirty.push(field);
            }
        }
        Some(dirty)
    }

    fn quiet(&self) -> bool {
        self.sync.quiet() && self.dirty_sessions.is_empty() && self.extra_dirty_fields.is_empty()
    }

    fn session_state(&self, session_id: &str) -> Option<&erika::SessionState> {
        self.remote_sessions.get(session_id).map(|slot| &slot.state)
    }

    fn session_opened(&mut self, session_id: &str) {
        self.open_remote_session(session_id);
    }

    fn session_closed(&mut self, session_id: &str) {
        self.close_remote_session(session_id);
    }

    fn take_dirty_sessions(&mut self) -> Option<Vec<String>> {
        Some(
            std::mem::take(&mut self.dirty_sessions)
                .into_iter()
                .collect(),
        )
    }

    fn initial_modules(&self) -> Option<Vec<String>> {
        self.saved_modules.as_deref().map(settings::runtime_modules)
    }
    fn modules_changed(&mut self, enabled: &[String]) {
        if let Some(wanted) = &self.pending_modules {
            if wanted.len() == enabled.len() && wanted.iter().all(|id| enabled.contains(id)) {
                self.pending_modules = None;
            }
            // Runtime anime can be on solely for library details; callbacks
            // must not turn the user's New Shows switch back on.
            return;
        }
        // The modules say nothing of features Erika runs itself.
        let mut enabled = enabled.to_vec();
        if self.state.features.plugins {
            enabled.push("plugins".into());
        }
        if self.state.features.assistant {
            enabled.push("assistant".into());
        }
        self.publish_feature_selection(&enabled);
        if let Err(error) = self.save_welcome_preferences() {
            self.notify(Notice::SaveFailed {
                reason: error.message,
            });
        }
    }

    fn state(&self) -> &State {
        &self.state
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erika::Commands;

    #[test]
    fn the_player_shrinks_into_the_mini_player_and_grows_back() {
        let mut engine = ErikaEngine::default();
        assert_eq!(engine.minimize().unwrap_err().code, "nothing_playing");
        engine
            .play(
                "葬送的芙莉莲".into(),
                4,
                still(),
                0.35,
                MediaSource::new("file:///Videos/frieren-04.mkv"),
                false,
            )
            .unwrap();
        assert!(engine.state.playing && engine.state.expanded);
        assert!(!engine.state.player.flies_in);
        assert_eq!(engine.state.elapsed.floor(), 8.0 * 60.0 + 29.0);
        assert_eq!(engine.state.subtitle, PlayingNote::Episode { episode: 4 });
        engine.minimize().unwrap();
        assert!(engine.state.playing && !engine.state.expanded);
        // The mini player's picture flies back into the frame, and the
        // player keeps coming in that way while it is open.
        engine.expand().unwrap();
        assert!(engine.state.expanded && engine.state.player.flies_in);
        // The page keeps its bars and the mini player its place until the
        // frame has landed.
        assert!(engine.state.player.arriving);
        engine.arrive().unwrap();
        assert!(!engine.state.player.arriving);
        engine
            .play(
                "葬送的芙莉莲".into(),
                5,
                still(),
                0.0,
                MediaSource::new("file:///Videos/frieren-05.mkv"),
                false,
            )
            .unwrap();
        assert!(engine.state.player.flies_in);
        engine.close_player().unwrap();
        assert!(!engine.state.playing);
    }

    #[test]
    fn links_play_and_invalid_folders_do_not_replace_playback() {
        let mut engine = ErikaEngine::default();
        engine.show_link_prompt(true).unwrap();
        engine.open_link("ftp://example.com/a.mkv".into()).unwrap();
        assert!(engine.state.link_prompt && engine.state.link_invalid && !engine.state.playing);
        engine
            .open_link(" https://example.com/videos/Kyoto.mp4?t=3 ".into())
            .unwrap();
        assert_eq!(engine.state.title, "Kyoto");
        assert_eq!(engine.state.subtitle, PlayingNote::Link);
        assert!(!engine.state.link_prompt && !engine.state.link_invalid);
        engine.open_link("magnet:?xt=urn:btih:abc".into()).unwrap();
        assert_eq!(engine.state.title, "Kyoto");
        assert!(
            engine
                .open_folder(MediaSource::new("file:///definitely-missing-erika-folder/"))
                .is_err()
        );
        assert_eq!(engine.state.title, "Kyoto");
    }

    #[test]
    fn files_play_under_their_names() {
        let mut engine = ErikaEngine::default();
        engine
            .open_file(MediaSource::new("file:///Videos/%E5%BD%B1.mkv"))
            .unwrap();
        assert_eq!(engine.state.title, "影.mkv");
        assert_eq!(engine.state.subtitle, PlayingNote::LocalFile);
    }

    #[test]
    fn close_player_releases_transient_collections_while_minimize_keeps_playing() {
        let mut engine = ErikaEngine::default();
        engine
            .play(
                "葬送的芙莉莲".into(),
                4,
                still(),
                0.35,
                MediaSource::new("file:///Videos/frieren-04.mkv"),
                false,
            )
            .unwrap();
        engine.state.player.progress_strip = vec![1.0; 401];
        engine.state.player.progress_strip_shown = true;
        engine.state.player.danmaku_density = vec![2.0; 150];
        engine.state.player.danmaku_density_shown = true;
        engine.state.player.chapters.push(MediaChapter {
            id: 0,
            title: "OP".into(),
            start: 0.0,
            end: 90.0,
            at: 0.0,
            end_at: 0.1,
            label_width: 80.0,
            kind: SkipKind::Opening,
        });
        engine.state.matching.shows.push(MatchingShow {
            id: "dandanplay:1".into(),
            name: "葬送的芙莉莲".into(),
            poster: no_picture(),
            summary: String::new(),
            kind: String::new(),
            episode_count: 28,
            loading: false,
        });

        // Minimizing into the mini-player must keep playback and transient state intact.
        engine.minimize().unwrap();
        assert!(engine.state.playing && !engine.state.expanded);
        assert!(!engine.queue.is_empty());
        assert!(!engine.state.player.progress_strip.is_empty());

        // Closing the player frees transient collections and shrinks their capacities.
        engine.close_player().unwrap();
        assert!(!engine.state.playing);
        assert!(engine.queue.is_empty() && engine.queue.capacity() == 0);
        assert!(engine.state.matching.shows.is_empty());
        assert!(
            engine.state.player.chapters.is_empty() && engine.state.player.chapters.capacity() == 0
        );
        assert!(
            engine.state.player.episode_list.is_empty()
                && engine.state.player.episode_list.capacity() == 0
        );
        assert!(
            engine.state.player.progress_strip.is_empty()
                && engine.state.player.progress_strip.capacity() == 0
        );
        assert!(
            engine.state.player.danmaku_density.is_empty()
                && engine.state.player.danmaku_density.capacity() == 0
        );
        assert!(!engine.state.player.progress_strip_shown);
        assert!(!engine.state.player.danmaku_density_shown);
        assert!(engine.progress_strip_filled.is_none());
    }
}
