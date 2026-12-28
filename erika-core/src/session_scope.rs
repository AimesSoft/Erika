//! Per-session runtime and state isolation for `ErikaEngine`.
//!
//! The desktop/native primary session lives directly in `ErikaEngine`'s fields
//! and owns the native playback kernel (`liberika`). Each connected remote
//! WebUI session receives an isolated [`RemoteSession`] holding its own
//! `erika::SessionState` (all `#[per_session]` fields), its own browser
//! playback kernel (`Web::install()`), and its own playback queue, matching,
//! subtitle/danmaku, preload, and notice runtime state.
//!
//! Commands and wake callbacks targeting a remote session swap that session's
//! slot into `ErikaEngine` for the duration of the call (with panic-safe
//! restoration) and record the exact changed `#[per_session]` field indices so
//! Bern's `Host` delivers updates strictly to the owning session without
//! disturbing the primary desktop client or other browser tabs.

use crate::{
    ErikaEngine, catalog_matching, catalog_playback, chapters, kernel, matching, player, queue,
};
use bern::prelude::MediaSource;
use erika_protocol::erika::{
    LinkChoice, Notice, PlayerMatching, PlayerState, PlayingNote, PluginCategory, PluginInfo,
    PluginPanel, PluginTab, ResourceSearchState, SessionState, SettingsPage, field_index as F,
};
use std::collections::{BTreeMap, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub(crate) struct RemoteSession {
    pub(crate) state: SessionState,
    last_published: SessionState,
    progress_strip_filled: Option<usize>,
    feedback_remaining: f64,
    rate_override: Option<f64>,
    kernel: Option<Arc<dyn kernel::Kernel>>,
    kernel_capabilities: kernel::KernelUpscalerCapabilities,
    kernel_capabilities_probed: bool,
    kernel_capabilities_probing: bool,
    kernel_capabilities_inbox: Arc<Mutex<Option<kernel::KernelUpscalerCapabilities>>>,
    source: Option<MediaSource>,
    source_headers: Vec<(String, String)>,
    audio_track_languages: std::collections::HashMap<i64, Option<String>>,
    subtitle_track_languages: std::collections::HashMap<i64, Option<String>>,
    subtitle_track_urls: std::collections::HashMap<i64, String>,
    active_work_pref_key: Option<String>,
    active_manual_subtitle_keys: Vec<String>,
    observed_kernel_muted: Option<bool>,
    observed_kernel_debug_hud: Option<bool>,
    export_inbox: Arc<Mutex<Vec<player::ExportDone>>>,
    playback_observed: bool,
    logical_source: Option<MediaSource>,
    pause_wanted: Option<(bool, u8)>,
    seek_wanted: Option<(f64, u8)>,
    timeline: chapters::Timeline,
    queue: Vec<queue::Entry>,
    still_wanted: Option<PathBuf>,
    stills: u32,
    first_still_at: f64,
    file: Option<erika_store::FileId>,
    still_path: Option<PathBuf>,
    saved_at: f64,
    found: Arc<Mutex<Vec<matching::Found>>>,
    episode_playing: Option<i64>,
    media_playing: Option<erika_catalog::MediaId>,
    catalog_playback: catalog_playback::Current,
    danmaku_binding: Option<erika_catalog::DanmakuBinding>,
    danmaku_generation: u64,
    match_revision: u64,
    search_revision: u64,
    danmaku_sources: BTreeMap<String, usize>,
    catalog_picker: catalog_matching::Picker,
    match_details: Option<erika_dandanplay::Details>,
    match_previews: BTreeMap<i64, erika_dandanplay::Details>,
    match_preview_queue: VecDeque<i64>,
    match_previews_active: usize,
    online_danmaku_count: usize,
    pending_playback: Option<player::PendingPlayback>,
    preloaded_danmaku: Option<player::PreloadedDanmaku>,
    preload_revision: u64,
    notice_at: Option<web_time::Instant>,
}

impl RemoteSession {
    fn new(engine: &ErikaEngine) -> Self {
        let mut player_state = player::initial();
        // Inherit read-only playback preferences & available plugin lists from
        // the host so the new browser session starts with matching defaults,
        // while keeping playback completely idle.
        player_state.volume = engine.state.player.volume;
        player_state.volume_percent = engine.state.player.volume_percent;
        player_state.muted = engine.state.player.muted;
        player_state.rate = engine.state.player.rate;
        player_state.rate_dial_position = engine.state.player.rate_dial_position;
        player_state.rate_label = engine.state.player.rate_label.clone();
        player_state.subtitle_size = engine.state.player.subtitle_size;
        player_state.subtitle_scale_percent = engine.state.player.subtitle_scale_percent;
        player_state.subtitle_supersampling = engine.state.player.subtitle_supersampling;
        player_state.skip_intro = engine.state.player.skip_intro;
        player_state.subtitle_style = engine.state.player.subtitle_style.clone();
        player_state.enhancements = engine.state.player.enhancements.clone();
        player_state.enhancement_groups = engine.state.player.enhancement_groups.clone();
        player_state.has_enhancements = engine.state.player.has_enhancements;
        player_state.enhancement = engine.state.player.enhancement.clone();
        player_state.enhancement_name = engine.state.player.enhancement_name.clone();
        player_state.filters = engine.state.player.filters.clone();
        player_state.filter_groups = engine.state.player.filter_groups.clone();
        player_state.has_filters = engine.state.player.has_filters;
        player_state.filter = engine.state.player.filter.clone();
        player_state.filter_name = engine.state.player.filter_name.clone();
        player_state.picture_plugin_count = engine.state.player.picture_plugin_count;
        player_state.progress_strip_shown = engine.state.player.progress_strip_shown;
        player_state.progress_strip_color = engine.state.player.progress_strip_color.clone();
        player_state.danmaku_density_shown = engine.state.player.danmaku_density_shown;
        player_state.danmaku_density_color = engine.state.player.danmaku_density_color.clone();
        player_state.hud_layout = engine.state.player.hud_layout.clone();
        player_state.window_drag_anywhere = engine.state.player.window_drag_anywhere;
        player_state.browser = true;

        let state = SessionState {
            notice: None,
            has_notice: false,
            notice_revision: 0,
            settings_page: SettingsPage::General,
            settings_open_revision: 0,
            plugin_category: PluginCategory::All,
            plugin_tab: PluginTab::Installed,
            plugin_panel: PluginPanel {
                has_message: false,
                message_title: String::new(),
                message: String::new(),
            },
            plugin_info: PluginInfo {
                open: false,
                plugin: None,
                loading: false,
                error: String::new(),
                blocks: Vec::new(),
            },
            link_choosing: false,
            link_choice_title: String::new(),
            link_choices: Vec::new(),
            link_resolving: false,
            resource_search: ResourceSearchState {
                open: false,
                query: String::new(),
                source: String::new(),
                searching: false,
                error: String::new(),
                items: Vec::new(),
                has_items: false,
            },
            player: player_state,
            matching: matching::initial(),
            playing: false,
            expanded: false,
            paused: false,
            title: String::new(),
            subtitle: PlayingNote::LocalFile,
            still: crate::still(),
            video: false,
            progress: 0.0,
            elapsed: 0.0,
            duration: crate::LENGTH,
            remaining: crate::LENGTH,
            link_prompt: false,
            link_invalid: false,
            account_picker: false,
            about_dialog: false,
            help_dialog: false,
        };
        let last_published = state.clone();
        Self {
            state,
            last_published,
            progress_strip_filled: None,
            feedback_remaining: 0.0,
            rate_override: None,
            kernel: if cfg!(test) {
                None
            } else {
                Some(kernel::start_web())
            },
            kernel_capabilities: kernel::KernelUpscalerCapabilities::default(),
            kernel_capabilities_probed: false,
            kernel_capabilities_probing: false,
            kernel_capabilities_inbox: Arc::default(),
            source: None,
            source_headers: Vec::new(),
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
            file: None,
            still_path: None,
            saved_at: 0.0,
            found: Arc::default(),
            episode_playing: None,
            media_playing: None,
            catalog_playback: Default::default(),
            danmaku_binding: None,
            danmaku_generation: 0,
            match_revision: 0,
            search_revision: 0,
            danmaku_sources: BTreeMap::new(),
            catalog_picker: Default::default(),
            match_details: None,
            match_previews: BTreeMap::new(),
            match_preview_queue: VecDeque::new(),
            match_previews_active: 0,
            online_danmaku_count: 0,
            pending_playback: None,
            preloaded_danmaku: None,
            preload_revision: 0,
            notice_at: None,
        }
    }

    fn swap_with(&mut self, engine: &mut ErikaEngine) {
        std::mem::swap(&mut self.state.notice, &mut engine.state.notice);
        std::mem::swap(&mut self.state.has_notice, &mut engine.state.has_notice);
        std::mem::swap(
            &mut self.state.notice_revision,
            &mut engine.state.notice_revision,
        );
        std::mem::swap(
            &mut self.state.settings_page,
            &mut engine.state.settings_page,
        );
        std::mem::swap(
            &mut self.state.settings_open_revision,
            &mut engine.state.settings_open_revision,
        );
        std::mem::swap(
            &mut self.state.plugin_category,
            &mut engine.state.plugin_category,
        );
        std::mem::swap(&mut self.state.plugin_tab, &mut engine.state.plugin_tab);
        std::mem::swap(&mut self.state.plugin_panel, &mut engine.state.plugin_panel);
        std::mem::swap(&mut self.state.plugin_info, &mut engine.state.plugin_info);
        std::mem::swap(
            &mut self.state.link_choosing,
            &mut engine.state.link_choosing,
        );
        std::mem::swap(
            &mut self.state.link_choice_title,
            &mut engine.state.link_choice_title,
        );
        std::mem::swap(&mut self.state.link_choices, &mut engine.state.link_choices);
        std::mem::swap(
            &mut self.state.link_resolving,
            &mut engine.state.link_resolving,
        );
        std::mem::swap(
            &mut self.state.resource_search,
            &mut engine.state.resource_search,
        );
        std::mem::swap(&mut self.state.player, &mut engine.state.player);
        std::mem::swap(&mut self.state.matching, &mut engine.state.matching);
        std::mem::swap(&mut self.state.playing, &mut engine.state.playing);
        std::mem::swap(&mut self.state.expanded, &mut engine.state.expanded);
        std::mem::swap(&mut self.state.paused, &mut engine.state.paused);
        std::mem::swap(&mut self.state.title, &mut engine.state.title);
        std::mem::swap(&mut self.state.subtitle, &mut engine.state.subtitle);
        std::mem::swap(&mut self.state.still, &mut engine.state.still);
        std::mem::swap(&mut self.state.video, &mut engine.state.video);
        std::mem::swap(&mut self.state.progress, &mut engine.state.progress);
        std::mem::swap(&mut self.state.elapsed, &mut engine.state.elapsed);
        std::mem::swap(&mut self.state.duration, &mut engine.state.duration);
        std::mem::swap(&mut self.state.remaining, &mut engine.state.remaining);
        std::mem::swap(&mut self.state.link_prompt, &mut engine.state.link_prompt);
        std::mem::swap(&mut self.state.link_invalid, &mut engine.state.link_invalid);
        std::mem::swap(
            &mut self.state.account_picker,
            &mut engine.state.account_picker,
        );
        std::mem::swap(&mut self.state.about_dialog, &mut engine.state.about_dialog);
        std::mem::swap(&mut self.state.help_dialog, &mut engine.state.help_dialog);

        std::mem::swap(
            &mut self.progress_strip_filled,
            &mut engine.progress_strip_filled,
        );
        std::mem::swap(&mut self.feedback_remaining, &mut engine.feedback_remaining);
        std::mem::swap(&mut self.rate_override, &mut engine.rate_override);
        std::mem::swap(&mut self.kernel, &mut engine.kernel);
        std::mem::swap(
            &mut self.kernel_capabilities,
            &mut engine.kernel_capabilities,
        );
        std::mem::swap(
            &mut self.kernel_capabilities_probed,
            &mut engine.kernel_capabilities_probed,
        );
        std::mem::swap(
            &mut self.kernel_capabilities_probing,
            &mut engine.kernel_capabilities_probing,
        );
        std::mem::swap(
            &mut self.kernel_capabilities_inbox,
            &mut engine.kernel_capabilities_inbox,
        );
        std::mem::swap(&mut self.source, &mut engine.source);
        std::mem::swap(&mut self.source_headers, &mut engine.source_headers);
        std::mem::swap(
            &mut self.audio_track_languages,
            &mut engine.audio_track_languages,
        );
        std::mem::swap(
            &mut self.subtitle_track_languages,
            &mut engine.subtitle_track_languages,
        );
        std::mem::swap(
            &mut self.subtitle_track_urls,
            &mut engine.subtitle_track_urls,
        );
        std::mem::swap(
            &mut self.active_work_pref_key,
            &mut engine.active_work_pref_key,
        );
        std::mem::swap(
            &mut self.active_manual_subtitle_keys,
            &mut engine.active_manual_subtitle_keys,
        );
        std::mem::swap(
            &mut self.observed_kernel_muted,
            &mut engine.observed_kernel_muted,
        );
        std::mem::swap(
            &mut self.observed_kernel_debug_hud,
            &mut engine.observed_kernel_debug_hud,
        );
        std::mem::swap(&mut self.export_inbox, &mut engine.export_inbox);
        std::mem::swap(&mut self.playback_observed, &mut engine.playback_observed);
        std::mem::swap(&mut self.logical_source, &mut engine.logical_source);
        std::mem::swap(&mut self.pause_wanted, &mut engine.pause_wanted);
        std::mem::swap(&mut self.seek_wanted, &mut engine.seek_wanted);
        std::mem::swap(&mut self.timeline, &mut engine.timeline);
        std::mem::swap(&mut self.queue, &mut engine.queue);
        std::mem::swap(&mut self.still_wanted, &mut engine.still_wanted);
        std::mem::swap(&mut self.stills, &mut engine.stills);
        std::mem::swap(&mut self.first_still_at, &mut engine.first_still_at);
        std::mem::swap(&mut self.file, &mut engine.file);
        std::mem::swap(&mut self.still_path, &mut engine.still_path);
        std::mem::swap(&mut self.saved_at, &mut engine.saved_at);
        std::mem::swap(&mut self.found, &mut engine.found);
        std::mem::swap(&mut self.episode_playing, &mut engine.episode_playing);
        std::mem::swap(&mut self.media_playing, &mut engine.media_playing);
        std::mem::swap(&mut self.catalog_playback, &mut engine.catalog_playback);
        std::mem::swap(&mut self.danmaku_binding, &mut engine.danmaku_binding);
        std::mem::swap(&mut self.danmaku_generation, &mut engine.danmaku_generation);
        std::mem::swap(&mut self.match_revision, &mut engine.match_revision);
        std::mem::swap(&mut self.search_revision, &mut engine.search_revision);
        std::mem::swap(&mut self.danmaku_sources, &mut engine.danmaku_sources);
        std::mem::swap(&mut self.catalog_picker, &mut engine.catalog_picker);
        std::mem::swap(&mut self.match_details, &mut engine.match_details);
        std::mem::swap(&mut self.match_previews, &mut engine.match_previews);
        std::mem::swap(
            &mut self.match_preview_queue,
            &mut engine.match_preview_queue,
        );
        std::mem::swap(
            &mut self.match_previews_active,
            &mut engine.match_previews_active,
        );
        std::mem::swap(
            &mut self.online_danmaku_count,
            &mut engine.online_danmaku_count,
        );
        std::mem::swap(&mut self.pending_playback, &mut engine.pending_playback);
        std::mem::swap(&mut self.preloaded_danmaku, &mut engine.preloaded_danmaku);
        std::mem::swap(&mut self.preload_revision, &mut engine.preload_revision);
        std::mem::swap(&mut self.notice_at, &mut engine.notice_at);
    }

    fn record_diff(&mut self, dirty: &mut Vec<usize>) -> bool {
        let before = dirty.len();
        diff_session_state(&mut self.last_published, &self.state, dirty);
        dirty.len() > before
    }
}

#[inline]
fn push_dirty(dirty: &mut Vec<usize>, field: usize) {
    if !dirty.contains(&field) {
        dirty.push(field);
    }
}

#[inline]
fn sync_copy<T: PartialEq + Copy>(dst: &mut T, src: T, field: usize, dirty: &mut Vec<usize>) {
    if *dst != src {
        *dst = src;
        push_dirty(dirty, field);
    }
}

#[inline]
fn sync_f64(dst: &mut f64, src: f64, field: usize, dirty: &mut Vec<usize>) {
    if dst.to_bits() != src.to_bits() {
        *dst = src;
        push_dirty(dirty, field);
    }
}

#[inline]
fn sync_eq<T: PartialEq + Clone>(dst: &mut T, src: &T, field: usize, dirty: &mut Vec<usize>) {
    if dst != src {
        dst.clone_from(src);
        push_dirty(dirty, field);
    }
}

/// Exhaustive diff of `erika::SessionState` so any new `#[per_session]` field
/// fails to compile here until tracked.
fn diff_session_state(
    published: &mut SessionState,
    current: &SessionState,
    dirty: &mut Vec<usize>,
) {
    let SessionState {
        notice,
        has_notice,
        notice_revision,
        settings_page,
        settings_open_revision,
        plugin_category,
        plugin_tab,
        plugin_panel,
        plugin_info,
        link_choosing,
        link_choice_title,
        link_choices,
        link_resolving,
        resource_search,
        player,
        matching,
        playing,
        expanded,
        paused,
        title,
        subtitle,
        still,
        video,
        progress,
        elapsed,
        duration,
        remaining,
        link_prompt,
        link_invalid,
        account_picker,
        about_dialog,
        help_dialog,
    } = current;

    sync_eq::<Option<Notice>>(&mut published.notice, notice, F::NOTICE, dirty);
    sync_copy(&mut published.has_notice, *has_notice, F::HAS_NOTICE, dirty);
    sync_copy(
        &mut published.notice_revision,
        *notice_revision,
        F::NOTICE_REVISION,
        dirty,
    );
    sync_eq::<SettingsPage>(
        &mut published.settings_page,
        settings_page,
        F::SETTINGS_PAGE,
        dirty,
    );
    sync_copy(
        &mut published.settings_open_revision,
        *settings_open_revision,
        F::SETTINGS_OPEN_REVISION,
        dirty,
    );
    sync_eq::<PluginCategory>(
        &mut published.plugin_category,
        plugin_category,
        F::PLUGIN_CATEGORY,
        dirty,
    );
    sync_eq::<PluginTab>(&mut published.plugin_tab, plugin_tab, F::PLUGIN_TAB, dirty);
    sync_eq::<PluginPanel>(
        &mut published.plugin_panel,
        plugin_panel,
        F::PLUGIN_PANEL,
        dirty,
    );
    sync_eq::<PluginInfo>(
        &mut published.plugin_info,
        plugin_info,
        F::PLUGIN_INFO,
        dirty,
    );
    sync_copy(
        &mut published.link_choosing,
        *link_choosing,
        F::LINK_CHOOSING,
        dirty,
    );
    sync_eq(
        &mut published.link_choice_title,
        link_choice_title,
        F::LINK_CHOICE_TITLE,
        dirty,
    );
    sync_eq::<Vec<LinkChoice>>(
        &mut published.link_choices,
        link_choices,
        F::LINK_CHOICES,
        dirty,
    );
    sync_copy(
        &mut published.link_resolving,
        *link_resolving,
        F::LINK_RESOLVING,
        dirty,
    );
    sync_eq::<ResourceSearchState>(
        &mut published.resource_search,
        resource_search,
        F::RESOURCE_SEARCH,
        dirty,
    );
    sync_eq::<PlayerState>(&mut published.player, player, F::PLAYER, dirty);
    sync_eq::<PlayerMatching>(&mut published.matching, matching, F::MATCHING, dirty);
    sync_copy(&mut published.playing, *playing, F::PLAYING, dirty);
    sync_copy(&mut published.expanded, *expanded, F::EXPANDED, dirty);
    sync_copy(&mut published.paused, *paused, F::PAUSED, dirty);
    sync_eq(&mut published.title, title, F::TITLE, dirty);
    sync_eq::<PlayingNote>(&mut published.subtitle, subtitle, F::SUBTITLE, dirty);
    sync_eq(&mut published.still, still, F::STILL, dirty);
    sync_copy(&mut published.video, *video, F::VIDEO, dirty);
    sync_f64(&mut published.progress, *progress, F::PROGRESS, dirty);
    sync_f64(&mut published.elapsed, *elapsed, F::ELAPSED, dirty);
    sync_f64(&mut published.duration, *duration, F::DURATION, dirty);
    sync_f64(&mut published.remaining, *remaining, F::REMAINING, dirty);
    sync_copy(
        &mut published.link_prompt,
        *link_prompt,
        F::LINK_PROMPT,
        dirty,
    );
    sync_copy(
        &mut published.link_invalid,
        *link_invalid,
        F::LINK_INVALID,
        dirty,
    );
    sync_copy(
        &mut published.account_picker,
        *account_picker,
        F::ACCOUNT_PICKER,
        dirty,
    );
    sync_copy(
        &mut published.about_dialog,
        *about_dialog,
        F::ABOUT_DIALOG,
        dirty,
    );
    sync_copy(
        &mut published.help_dialog,
        *help_dialog,
        F::HELP_DIALOG,
        dirty,
    );
}

impl ErikaEngine {
    pub(crate) fn current_remote_session_id(&self) -> Option<String> {
        if let Some(active) = &self.active_remote {
            return Some(active.clone());
        }
        (!bern::current_is_primary_session())
            .then(bern::current_session)
            .flatten()
    }

    pub(crate) fn open_remote_session(&mut self, session_id: &str) {
        if bern::current_is_primary_session() || self.remote_sessions.contains_key(session_id) {
            return;
        }
        let slot = RemoteSession::new(self);
        self.remote_sessions.insert(session_id.to_string(), slot);
    }

    pub(crate) fn close_remote_session(&mut self, session_id: &str) {
        self.dirty_sessions.remove(session_id);
        if let Some(mut slot) = self.remote_sessions.remove(session_id) {
            if let Some(kernel) = slot.kernel.take() {
                kernel.close();
            }
            slot.pending_playback = None;
        }
    }

    /// Run `body` against the currently invoking session (primary desktop
    /// session directly, or the invoking remote WebUI session via swap-in).
    pub(crate) fn with_current_session<R>(&mut self, body: impl FnOnce(&mut Self) -> R) -> R {
        if bern::current_is_primary_session() {
            return body(self);
        }
        let sid = bern::current_session();
        self.with_session(sid.as_deref(), body)
    }

    /// Run `body` against `session_id` (`None` = primary session).
    pub(crate) fn with_session<R>(
        &mut self,
        session_id: Option<&str>,
        body: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let Some(sid) = session_id else {
            return body(self);
        };
        if self.active_remote.as_deref() == Some(sid) {
            return body(self);
        }
        let mut slot = self
            .remote_sessions
            .remove(sid)
            .unwrap_or_else(|| RemoteSession::new(self));
        slot.swap_with(self);
        let prev_active = self.active_remote.replace(sid.to_string());
        let outcome = catch_unwind(AssertUnwindSafe(|| body(self)));
        self.active_remote = prev_active;
        slot.swap_with(self);
        if slot.record_diff(&mut self.extra_dirty_fields) {
            self.dirty_sessions.insert(sid.to_string());
        }
        self.remote_sessions.insert(sid.to_string(), slot);
        match outcome {
            Ok(value) => value,
            Err(payload) => resume_unwind(payload),
        }
    }

    /// Drain per-session background work (matching, exports, kernel results,
    /// capability probes, catalog playback refresh) for every connected remote
    /// WebUI session during `Engine::wake`.
    pub(crate) fn wake_remote_sessions(&mut self) {
        let ids: Vec<String> = self.remote_sessions.keys().cloned().collect();
        for sid in ids {
            self.with_session(Some(&sid), |engine| {
                engine.take_probed_capabilities();
                engine.take_kernel_results();
                engine.take_export_results();
                engine.refresh_playing_catalog();
                engine.take_found();
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bern::{CallContext, Entry, Host, Invocation, Value};
    use erika_protocol::erika;
    use std::sync::{Arc, Mutex};

    #[test]
    fn web_session_playback_does_not_affect_primary_or_other_web_sessions() {
        let host = Host::start_local(erika::Adapter(ErikaEngine::default()));
        let primary_id = format!("{}-ui", host.engine_id());
        let web1_id = format!("{}-web1", host.engine_id());
        let web2_id = format!("{}-web2", host.engine_id());
        host.set_primary_session(primary_id.clone());
        host.open_session(primary_id.clone());
        host.open_session(web1_id.clone());
        host.open_session(web2_id.clone());

        let primary_updates = Arc::new(Mutex::new(Vec::new()));
        let web1_updates = Arc::new(Mutex::new(Vec::new()));
        let web2_updates = Arc::new(Mutex::new(Vec::new()));

        let p_log = Arc::clone(&primary_updates);
        let _sub_p = host.subscribe_session(Some(primary_id.clone()), move |u| {
            p_log.lock().unwrap().push(u.clone());
        });
        let w1_log = Arc::clone(&web1_updates);
        let _sub_w1 = host.subscribe_session(Some(web1_id.clone()), move |u| {
            w1_log.lock().unwrap().push(u.clone());
        });
        let w2_log = Arc::clone(&web2_updates);
        let _sub_w2 = host.subscribe_session(Some(web2_id.clone()), move |u| {
            w2_log.lock().unwrap().push(u.clone());
        });

        let play_cmd = host.resolve("erika.play").expect("erika.play command");
        let empty_still = Value::Record(vec![Value::Text(String::new())]);
        let web_source = Value::Record(vec![Value::Text("file:///Videos/web-ep3.mkv".into())]);
        let desktop_source =
            Value::Record(vec![Value::Text("file:///Videos/desktop-ep1.mkv".into())]);
        let outcome = host.dispatch_blocking(
            Invocation {
                command: play_cmd,
                params: vec![
                    Value::Text("WebUI 正在看的剧".into()),
                    Value::Int(3),
                    empty_still.clone(),
                    Value::Float(0.25),
                    web_source,
                    Value::Bool(false),
                ],
            },
            CallContext::new(Entry::Web, "w1-play").with_session(&web1_id),
        );
        assert!(outcome.result.is_ok(), "{:?}", outcome.result);

        let web1_state = host.snapshot_for(Some(&web1_id)).1;
        let primary_state = host.snapshot_for(Some(&primary_id)).1;
        let web2_state = host.snapshot_for(Some(&web2_id)).1;

        assert_eq!(web1_state[F::PLAYING], Value::Bool(true));
        assert_eq!(web1_state[F::EXPANDED], Value::Bool(true));
        assert_eq!(web1_state[F::TITLE], Value::Text("WebUI 正在看的剧".into()));

        // Primary desktop client and second browser tab stay completely idle.
        assert_eq!(primary_state[F::PLAYING], Value::Bool(false));
        assert_eq!(primary_state[F::EXPANDED], Value::Bool(false));
        assert_eq!(web2_state[F::PLAYING], Value::Bool(false));
        assert_eq!(web2_state[F::EXPANDED], Value::Bool(false));
        assert!(
            primary_updates.lock().unwrap().iter().all(|u| u
                .changes
                .iter()
                .all(|(idx, _)| *idx != F::PLAYING && *idx != F::EXPANDED)),
            "primary desktop must never receive WebUI playing/expanded changes"
        );
        assert!(
            web2_updates.lock().unwrap().iter().all(|u| u
                .changes
                .iter()
                .all(|(idx, _)| *idx != F::PLAYING && *idx != F::EXPANDED)),
            "second WebUI tab must never receive web1 playing/expanded changes"
        );

        // Primary desktop starts playing its own show independently.
        let outcome = host.dispatch_blocking(
            Invocation {
                command: play_cmd,
                params: vec![
                    Value::Text("桌面端本地剧集".into()),
                    Value::Int(1),
                    empty_still,
                    Value::Float(0.0),
                    desktop_source,
                    Value::Bool(false),
                ],
            },
            CallContext::new(Entry::Ui, "ui-play").with_session(&primary_id),
        );
        assert!(outcome.result.is_ok(), "{:?}", outcome.result);

        let primary_state = host.snapshot_for(Some(&primary_id)).1;
        let web1_state = host.snapshot_for(Some(&web1_id)).1;
        let web2_state = host.snapshot_for(Some(&web2_id)).1;
        assert_eq!(primary_state[F::PLAYING], Value::Bool(true));
        assert_eq!(
            primary_state[F::TITLE],
            Value::Text("桌面端本地剧集".into())
        );
        assert_eq!(web1_state[F::TITLE], Value::Text("WebUI 正在看的剧".into()));
        assert_eq!(web2_state[F::PLAYING], Value::Bool(false));

        // Closing web1 releases its session while primary keeps playing.
        host.close_session(&web1_id);
        let primary_after = host.snapshot_for(Some(&primary_id)).1;
        assert_eq!(primary_after[F::PLAYING], Value::Bool(true));
        assert_eq!(
            primary_after[F::TITLE],
            Value::Text("桌面端本地剧集".into())
        );
    }
}
