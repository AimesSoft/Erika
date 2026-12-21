//! Exact field-level dirty tracking for `ErikaEngine`.
//!
//! Compares `ErikaEngine::state` against the last published snapshot via an
//! exhaustive destructuring of `erika_protocol::erika::State`, so newly added
//! protocol fields cannot be silently omitted from `Engine::take_dirty_fields`.
//! Unchanged heavy fields (`chat`, `plugins`, `plugin_info`, `player`,
//! `matching`, `keys`, etc.) are never re-serialized into `bern_protocol::Value`
//! on 250 ms playback ticks or idle wakes.

use erika_protocol::erika::{PlayerMatching, PlayerState, State, field_index as F};

pub(crate) struct StateSync {
    published: State,
    pending: Vec<usize>,
    wake_quiet: bool,
}

impl StateSync {
    pub(crate) fn new(initial: &State) -> Self {
        Self {
            published: initial.clone(),
            pending: Vec::new(),
            wake_quiet: true,
        }
    }

    /// Diff changes made during `Engine::wake`, recording any modified field
    /// indices for `take_dirty_fields()` and updating `quiet()`.
    pub(crate) fn record_wake(&mut self, current: &State) {
        let before = self.pending.len();
        diff_state(&mut self.published, current, &mut self.pending);
        self.wake_quiet = self.pending.len() == before && self.pending.is_empty();
    }

    pub(crate) fn quiet(&self) -> bool {
        self.wake_quiet
    }

    /// Return every `erika::field_index::*` whose value changed since the last
    /// published snapshot, consuming any pending wake diffs as well.
    pub(crate) fn take_dirty(&mut self, current: &State) -> Vec<usize> {
        diff_state(&mut self.published, current, &mut self.pending);
        std::mem::take(&mut self.pending)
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

#[inline]
fn sync_vec<T: PartialEq + Clone>(
    dst: &mut Vec<T>,
    src: &Vec<T>,
    field: usize,
    dirty: &mut Vec<usize>,
) {
    if dst != src {
        if src.is_empty() {
            *dst = Vec::new();
        } else {
            dst.clone_from(src);
        }
        push_dirty(dirty, field);
    }
}

fn shrink_if_empty<T>(vec: &mut Vec<T>) {
    if vec.is_empty() && vec.capacity() > 0 {
        vec.shrink_to_fit();
    }
}

fn sync_player(dst: &mut PlayerState, src: &PlayerState, dirty: &mut Vec<usize>) {
    if dst != src {
        dst.clone_from(src);
        shrink_if_empty(&mut dst.episode_list);
        shrink_if_empty(&mut dst.subtitle_tracks);
        shrink_if_empty(&mut dst.audio_tracks);
        shrink_if_empty(&mut dst.chapters);
        shrink_if_empty(&mut dst.progress_strip);
        shrink_if_empty(&mut dst.danmaku_density);
        shrink_if_empty(&mut dst.danmaku_tracks);
        push_dirty(dirty, F::PLAYER);
    }
}

fn sync_matching(dst: &mut PlayerMatching, src: &PlayerMatching, dirty: &mut Vec<usize>) {
    if dst != src {
        dst.clone_from(src);
        shrink_if_empty(&mut dst.shows);
        shrink_if_empty(&mut dst.seasons);
        shrink_if_empty(&mut dst.episodes);
        push_dirty(dirty, F::MATCHING);
    }
}

/// Exhaustive field-by-field diff: destructuring `State` guarantees at compile
/// time that newly added protocol fields cannot be silently skipped.
fn diff_state(dst: &mut State, src: &State, dirty: &mut Vec<usize>) {
    let State {
        chat,
        onboarding,
        preferences,
        features,
        module_count,
        feature_preview_revision,
        preset,
        notice,
        has_notice,
        notice_revision,
        settings_page,
        settings_open_revision,
        plugins,
        plugin_category,
        plugin_tab,
        installed_count,
        plugins_loading,
        plugins_error,
        plugin_panel,
        plugin_settings,
        plugin_settings_saved,
        plugin_info,
        downloader_unlocked,
        downloads_hidden,
        plugins_starting,
        link_choosing,
        link_choice_title,
        link_choices,
        link_resolving,
        speeds,
        download_quick_select,
        download_suggestions,
        has_download_suggestions,
        has_resource_search,
        resource_search_sources,
        resource_search,
        peer_asking,
        lan_peers,
        accent,
        appearance,
        app_icon,
        version,
        external_ai_available,
        player,
        matching,
        danmaku_settings,
        danmaku_engines,
        has_danmaku_engines,
        danmaku_engine,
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
        recents,
        has_recents,
        link_prompt,
        link_invalid,
        open_key,
        user_name,
        user_account,
        user_avatar,
        account_status,
        bangumi,
        account_picker,
        about_dialog,
        help_dialog,
        keys,
        default_keys,
        keys_changed,
        runtime_log_revision,
        runtime_log_level,
    } = dst;

    // Hot playback clock scalars first.
    sync_f64(progress, src.progress, F::PROGRESS, dirty);
    sync_f64(elapsed, src.elapsed, F::ELAPSED, dirty);
    sync_f64(duration, src.duration, F::DURATION, dirty);
    sync_f64(remaining, src.remaining, F::REMAINING, dirty);
    sync_copy(playing, src.playing, F::PLAYING, dirty);
    sync_copy(expanded, src.expanded, F::EXPANDED, dirty);
    sync_copy(paused, src.paused, F::PAUSED, dirty);
    sync_copy(video, src.video, F::VIDEO, dirty);

    // Other lightweight scalars, enums, strings, and small structs.
    sync_eq(preferences, &src.preferences, F::PREFERENCES, dirty);
    sync_eq(features, &src.features, F::FEATURES, dirty);
    sync_copy(module_count, src.module_count, F::MODULE_COUNT, dirty);
    sync_copy(
        feature_preview_revision,
        src.feature_preview_revision,
        F::FEATURE_PREVIEW_REVISION,
        dirty,
    );
    sync_eq(preset, &src.preset, F::PRESET, dirty);
    sync_eq(notice, &src.notice, F::NOTICE, dirty);
    sync_copy(has_notice, src.has_notice, F::HAS_NOTICE, dirty);
    sync_copy(
        notice_revision,
        src.notice_revision,
        F::NOTICE_REVISION,
        dirty,
    );
    sync_eq(settings_page, &src.settings_page, F::SETTINGS_PAGE, dirty);
    sync_copy(
        settings_open_revision,
        src.settings_open_revision,
        F::SETTINGS_OPEN_REVISION,
        dirty,
    );
    sync_eq(
        plugin_category,
        &src.plugin_category,
        F::PLUGIN_CATEGORY,
        dirty,
    );
    sync_eq(plugin_tab, &src.plugin_tab, F::PLUGIN_TAB, dirty);
    sync_copy(
        installed_count,
        src.installed_count,
        F::INSTALLED_COUNT,
        dirty,
    );
    sync_copy(
        plugins_loading,
        src.plugins_loading,
        F::PLUGINS_LOADING,
        dirty,
    );
    sync_eq(plugins_error, &src.plugins_error, F::PLUGINS_ERROR, dirty);
    sync_copy(
        downloader_unlocked,
        src.downloader_unlocked,
        F::DOWNLOADER_UNLOCKED,
        dirty,
    );
    sync_copy(
        downloads_hidden,
        src.downloads_hidden,
        F::DOWNLOADS_HIDDEN,
        dirty,
    );
    sync_copy(
        plugins_starting,
        src.plugins_starting,
        F::PLUGINS_STARTING,
        dirty,
    );
    sync_copy(link_choosing, src.link_choosing, F::LINK_CHOOSING, dirty);
    sync_eq(
        link_choice_title,
        &src.link_choice_title,
        F::LINK_CHOICE_TITLE,
        dirty,
    );
    sync_copy(link_resolving, src.link_resolving, F::LINK_RESOLVING, dirty);
    sync_copy(
        download_quick_select,
        src.download_quick_select,
        F::DOWNLOAD_QUICK_SELECT,
        dirty,
    );
    sync_copy(
        has_download_suggestions,
        src.has_download_suggestions,
        F::HAS_DOWNLOAD_SUGGESTIONS,
        dirty,
    );
    sync_copy(
        has_resource_search,
        src.has_resource_search,
        F::HAS_RESOURCE_SEARCH,
        dirty,
    );
    sync_eq(peer_asking, &src.peer_asking, F::PEER_ASKING, dirty);
    sync_eq(lan_peers, &src.lan_peers, F::LAN_PEERS, dirty);
    sync_copy(
        plugin_settings_saved,
        src.plugin_settings_saved,
        F::PLUGIN_SETTINGS_SAVED,
        dirty,
    );
    sync_eq(accent, &src.accent, F::ACCENT, dirty);
    sync_eq(appearance, &src.appearance, F::APPEARANCE, dirty);
    sync_eq(app_icon, &src.app_icon, F::APP_ICON, dirty);
    sync_eq(version, &src.version, F::VERSION, dirty);
    sync_copy(
        external_ai_available,
        src.external_ai_available,
        F::EXTERNAL_AI_AVAILABLE,
        dirty,
    );
    sync_eq(
        danmaku_settings,
        &src.danmaku_settings,
        F::DANMAKU_SETTINGS,
        dirty,
    );
    sync_vec(
        danmaku_engines,
        &src.danmaku_engines,
        F::DANMAKU_ENGINES,
        dirty,
    );
    sync_copy(
        has_danmaku_engines,
        src.has_danmaku_engines,
        F::HAS_DANMAKU_ENGINES,
        dirty,
    );
    sync_eq(danmaku_engine, &src.danmaku_engine, F::DANMAKU_ENGINE, dirty);
    sync_eq(title, &src.title, F::TITLE, dirty);
    sync_eq(subtitle, &src.subtitle, F::SUBTITLE, dirty);
    sync_eq(still, &src.still, F::STILL, dirty);
    sync_copy(has_recents, src.has_recents, F::HAS_RECENTS, dirty);
    sync_copy(link_prompt, src.link_prompt, F::LINK_PROMPT, dirty);
    sync_copy(link_invalid, src.link_invalid, F::LINK_INVALID, dirty);
    sync_eq(open_key, &src.open_key, F::OPEN_KEY, dirty);
    sync_eq(user_name, &src.user_name, F::USER_NAME, dirty);
    sync_eq(user_account, &src.user_account, F::USER_ACCOUNT, dirty);
    sync_eq(user_avatar, &src.user_avatar, F::USER_AVATAR, dirty);
    sync_eq(
        account_status,
        &src.account_status,
        F::ACCOUNT_STATUS,
        dirty,
    );
    sync_eq(bangumi, &src.bangumi, F::BANGUMI, dirty);
    sync_copy(account_picker, src.account_picker, F::ACCOUNT_PICKER, dirty);
    sync_copy(about_dialog, src.about_dialog, F::ABOUT_DIALOG, dirty);
    sync_copy(help_dialog, src.help_dialog, F::HELP_DIALOG, dirty);
    sync_eq(keys, &src.keys, F::KEYS, dirty);
    sync_eq(default_keys, &src.default_keys, F::DEFAULT_KEYS, dirty);
    sync_copy(keys_changed, src.keys_changed, F::KEYS_CHANGED, dirty);

    // Heavier composite structs & Vec collections.
    sync_player(player, &src.player, dirty);
    sync_matching(matching, &src.matching, dirty);
    sync_eq(chat, &src.chat, F::CHAT, dirty);
    sync_eq(onboarding, &src.onboarding, F::ONBOARDING, dirty);
    sync_vec(plugins, &src.plugins, F::PLUGINS, dirty);
    sync_eq(plugin_panel, &src.plugin_panel, F::PLUGIN_PANEL, dirty);
    sync_vec(
        plugin_settings,
        &src.plugin_settings,
        F::PLUGIN_SETTINGS,
        dirty,
    );
    sync_eq(plugin_info, &src.plugin_info, F::PLUGIN_INFO, dirty);
    sync_vec(link_choices, &src.link_choices, F::LINK_CHOICES, dirty);
    sync_vec(speeds, &src.speeds, F::SPEEDS, dirty);
    sync_vec(
        download_suggestions,
        &src.download_suggestions,
        F::DOWNLOAD_SUGGESTIONS,
        dirty,
    );
    sync_vec(
        resource_search_sources,
        &src.resource_search_sources,
        F::RESOURCE_SEARCH_SOURCES,
        dirty,
    );
    sync_eq(
        resource_search,
        &src.resource_search,
        F::RESOURCE_SEARCH,
        dirty,
    );
    sync_copy(
        runtime_log_revision,
        src.runtime_log_revision,
        F::RUNTIME_LOG_REVISION,
        dirty,
    );
    sync_eq(
        runtime_log_level,
        &src.runtime_log_level,
        F::RUNTIME_LOG_LEVEL,
        dirty,
    );
    sync_vec(recents, &src.recents, F::RECENTS, dirty);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ErikaEngine;
    use erika_protocol::erika::{Accent, Commands, Engine};

    #[test]
    fn dirty_fields_report_only_exact_changes_and_empty_when_unchanged() {
        let mut engine = ErikaEngine::default();
        assert_eq!(engine.take_dirty_fields(), Some(Vec::new()));

        engine.set_accent(Accent::Neon).unwrap();
        assert_eq!(engine.take_dirty_fields(), Some(vec![F::ACCENT]));
        assert_eq!(engine.take_dirty_fields(), Some(Vec::new()));

        engine.state.elapsed = 12.5;
        engine.state.progress = 0.25;
        assert_eq!(
            engine.take_dirty_fields(),
            Some(vec![F::PROGRESS, F::ELAPSED])
        );
        assert_eq!(engine.take_dirty_fields(), Some(Vec::new()));
    }

    #[test]
    fn quiet_tracks_whether_wake_modified_state() {
        let mut engine = ErikaEngine::default();
        assert!(engine.quiet());

        // Prevent the first wake from kicking off a background plugin market scan.
        engine.plugins.started = true;
        engine.wake();
        assert!(engine.quiet());
        assert_eq!(engine.take_dirty_fields(), Some(Vec::new()));

        // A wake that leaves new state changes sets quiet() = false and surfaces the exact index.
        engine.state.plugins_loading = true;
        engine.sync.record_wake(&engine.state);
        assert!(!engine.quiet());
        assert_eq!(engine.take_dirty_fields(), Some(vec![F::PLUGINS_LOADING]));

        // Subsequent no-op wake returns to quiet() = true.
        engine.sync.record_wake(&engine.state);
        assert!(engine.quiet());
        assert_eq!(engine.take_dirty_fields(), Some(Vec::new()));
    }
}
