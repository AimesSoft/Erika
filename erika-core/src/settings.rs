//! View state for the first-phase settings prototype. Playback, updates,
//! accounts and the plugin catalogue do not perform external operations.
use super::*;

/// Erika's unified credential store wrapper over `bern::secrets`, using a
/// process-local in-memory store during unit tests so tests never touch the
/// host OS keychain.
#[cfg(feature = "bern-agent")]
pub(crate) mod secrets {
    use bern::CommandError;

    #[cfg(test)]
    fn test_store() -> &'static std::sync::Mutex<std::collections::HashMap<String, String>> {
        static STORE: std::sync::OnceLock<
            std::sync::Mutex<std::collections::HashMap<String, String>>,
        > = std::sync::OnceLock::new();
        STORE.get_or_init(Default::default)
    }

    pub(crate) fn read(key: &str) -> Result<Option<String>, CommandError> {
        #[cfg(test)]
        {
            return Ok(test_store()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(key)
                .cloned());
        }
        #[cfg(not(test))]
        {
            bern::secrets::read(key)
        }
    }

    pub(crate) fn write(key: &str, value: &str) -> Result<(), CommandError> {
        #[cfg(test)]
        {
            test_store()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(key.to_string(), value.to_string());
            return Ok(());
        }
        #[cfg(not(test))]
        {
            bern::secrets::write(key, value)
        }
    }

    pub(crate) fn delete(key: &str) -> Result<(), CommandError> {
        #[cfg(test)]
        {
            test_store()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(key);
            return Ok(());
        }
        #[cfg(not(test))]
        {
            bern::secrets::delete(key)
        }
    }
}

pub const ALL_MODULES: &[&str] = &[
    #[cfg(feature = "bern-module-account")]
    "account",
    #[cfg(feature = "bern-module-danmaku")]
    "danmaku",
    #[cfg(feature = "bern-module-enhance")]
    "enhance",
    #[cfg(feature = "bern-module-library")]
    "library",
    #[cfg(feature = "bern-module-anime")]
    "anime",
    #[cfg(feature = "bern-module-sync")]
    "sync",
    #[cfg(feature = "bern-module-sources")]
    "sources",
    #[cfg(feature = "bern-module-remote")]
    "remote",
    #[cfg(feature = "bern-module-downloads")]
    "downloads",
    // Not a module: Erika runs the plugins itself.
    "plugins",
    // Built-in assistant: available only when built with `bern-agent`.
    #[cfg(feature = "bern-agent")]
    "assistant",
];

/// Whether a plugin turned the downloader on where Erika hides it.
static DOWNLOADER_UNLOCKED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// iOS hides the downloader, as NipaPlay does there, until a plugin with
/// `system.override` turns it on (`system.setDownloaderEnabled`).
pub(crate) fn downloader_hidden() -> bool {
    cfg!(target_os = "ios") && !DOWNLOADER_UNLOCKED.load(std::sync::atomic::Ordering::Relaxed)
}

pub(crate) fn set_downloader_unlocked(unlocked: bool) {
    DOWNLOADER_UNLOCKED.store(unlocked, std::sync::atomic::Ordering::Relaxed);
}

/// The Anime preset includes only modules present in this build.
pub const ANIME_MODULES: &[&str] = &[
    #[cfg(feature = "bern-module-account")]
    "account",
    #[cfg(feature = "bern-module-danmaku")]
    "danmaku",
    #[cfg(feature = "bern-module-library")]
    "library",
    #[cfg(feature = "bern-module-anime")]
    "anime",
];

/// The module `id` names, by its label.
pub fn feature_module(id: &str) -> FeatureModule {
    match id {
        "account" => FeatureModule::Account,
        "danmaku" => FeatureModule::Danmaku,
        "enhance" => FeatureModule::Enhance,
        "library" => FeatureModule::Library,
        "anime" => FeatureModule::Anime,
        "sync" => FeatureModule::Sync,
        "sources" => FeatureModule::Sources,
        "remote" => FeatureModule::Remote,
        "plugins" => FeatureModule::Plugins,
        "assistant" => FeatureModule::Assistant,
        _ => FeatureModule::Downloads,
    }
}

/// Whether the module `id` is offered here: the downloader is kept in the
/// saved choices where it is hidden, for when a plugin turns it on.
fn shown(id: &&str) -> bool {
    *id != "downloads" || !downloader_hidden()
}

/// How many of the enabled modules are offered here.
pub fn module_count(enabled: &[String]) -> i64 {
    enabled.iter().map(String::as_str).filter(shown).count() as i64
}

/// The preset the enabled modules are exactly, or `Custom`.
pub fn preset_of(enabled: &[String]) -> OnboardingPreset {
    // Where the downloader is hidden, every module offered is all of them.
    let enabled: Vec<&str> = enabled.iter().map(String::as_str).filter(shown).collect();
    if enabled.is_empty() {
        OnboardingPreset::Pure
    } else if enabled.len() == ALL_MODULES.iter().copied().filter(shown).count() {
        OnboardingPreset::All
    } else if enabled.len() == ANIME_MODULES.len()
        && ANIME_MODULES.iter().all(|id| enabled.contains(id))
    {
        OnboardingPreset::Anime
    } else {
        OnboardingPreset::Custom
    }
}

pub fn default_preferences() -> Preferences {
    Preferences {
        auto_updates: true,
        reduce_motion: false,
        remember_position: true,
        autoplay: true,
        hardware_decode: true,
        show_danmaku: true,
        auto_match: true,
        load_danmaku_before_play: false,
        sync_storage: true,
        merge_seasons: false,
        library_sources_only: false,
        startup: StartupPage::Home,
        playback_end: PlaybackEnd::Next,
        player_back: PlayerBackAction::Minimize,
        language: InterfaceLanguage::System,
        update_channel: UpdateChannel::Stable,
        speed: PlaybackSpeed::Normal,
        danmaku_area: DanmakuArea::Half,
        hdr_output: HdrOutputMode::Auto,
        decode_backend: DecodeBackend::Auto,
        renderer_backend: RendererBackend::Auto,
        screenshot_with_danmaku: false,
        gpu_adapter: "0".into(),
        gpu_adapters: Vec::new(),
        has_gpu_adapters: false,
        http_proxy: String::new(),
        http_read_ahead_mb: 0,
        http_back_buffer_mb: 0,
        is_windows: cfg!(target_os = "windows"),
        is_linux: cfg!(all(target_os = "linux", not(target_env = "ohos"))),
        is_android: cfg!(target_os = "android"),
        is_web: cfg!(target_arch = "wasm32"),
    }
}
pub fn feature_selection(enabled: &[String]) -> FeatureSelection {
    FeatureSelection {
        account: cfg!(feature = "bern-module-account") && enabled.iter().any(|id| id == "account"),
        danmaku: cfg!(feature = "bern-module-danmaku") && enabled.iter().any(|id| id == "danmaku"),
        enhance: cfg!(feature = "bern-module-enhance") && enabled.iter().any(|id| id == "enhance"),
        library: cfg!(feature = "bern-module-library") && enabled.iter().any(|id| id == "library"),
        anime: cfg!(feature = "bern-module-anime") && enabled.iter().any(|id| id == "anime"),
        sync: cfg!(feature = "bern-module-sync") && enabled.iter().any(|id| id == "sync"),
        sources: cfg!(feature = "bern-module-sources") && enabled.iter().any(|id| id == "sources"),
        remote: cfg!(feature = "bern-module-remote") && enabled.iter().any(|id| id == "remote"),
        downloads: cfg!(feature = "bern-module-downloads")
            && !downloader_hidden()
            && enabled.iter().any(|id| id == "downloads"),
        plugins: enabled.iter().any(|id| id == "plugins"),
        assistant: cfg!(feature = "bern-agent") && enabled.iter().any(|id| id == "assistant"),
    }
}

/// `anime` in saved feature choices means New Shows. The runtime anime
/// module also supplies library details, even when New Shows is off.
pub(crate) fn runtime_modules(selected: &[String]) -> Vec<String> {
    let mut enabled = selected.to_vec();
    // Erika runs plugins and the assistant itself; no module stands for them.
    enabled.retain(|id| id != "plugins" && id != "assistant");
    if downloader_hidden() {
        enabled.retain(|id| id != "downloads");
    }
    if cfg!(feature = "bern-module-anime")
        && selected.iter().any(|id| id == "library")
        && !enabled.iter().any(|id| id == "anime")
    {
        enabled.push("anime".into());
    }
    enabled
}

pub(crate) fn change_feature(selected: &mut Vec<String>, id: &str, enabled: bool) {
    let set = |selected: &mut Vec<String>, id: &str, enabled: bool| {
        selected.retain(|other| other != id);
        if enabled && ALL_MODULES.contains(&id) {
            selected.push(id.into());
        }
    };
    set(selected, id, enabled);
    match (id, enabled) {
        ("sources" | "remote", true) => set(selected, "library", true),
        ("library", false) => {
            set(selected, "sources", false);
            set(selected, "remote", false);
        }
        ("account", false) => set(selected, "sync", false),
        ("sync", true) => {
            set(selected, "account", true);
            if !selected.iter().any(|id| id == "library" || id == "anime") {
                set(selected, "anime", true);
            }
        }
        _ => {}
    }
    if !selected.iter().any(|id| id == "library" || id == "anime") {
        set(selected, "sync", false);
    }
    // Keep presets and persistence in a stable feature order.
    selected.sort_by_key(|id| ALL_MODULES.iter().position(|other| other == id));
}

impl ErikaEngine {
    pub(crate) fn apply_feature_selection(
        &mut self,
        selected: Vec<String>,
    ) -> Result<(), CommandError> {
        let previous = runtime_modules(
            self.saved_modules.as_deref().unwrap_or(
                &ALL_MODULES
                    .iter()
                    .map(|id| (*id).into())
                    .collect::<Vec<_>>(),
            ),
        );
        let wanted = runtime_modules(&selected);
        if self.onboarding_completed {
            self.write_welcome_preferences(&selected)?;
        }
        self.publish_feature_selection(&selected);
        self.pending_modules = (previous.len() != wanted.len()
            || previous.iter().any(|id| !wanted.contains(id)))
        .then(|| wanted.clone());
        // Stop dependents first. Start anime before the library so library
        // events can immediately reach the shared detail implementation.
        for id in ALL_MODULES.iter().rev() {
            if previous.iter().any(|old| old == id) && !wanted.iter().any(|new| new == id) {
                bern::modules::set_enabled(id, false);
            }
        }
        if wanted.iter().any(|id| id == "anime") && !previous.iter().any(|id| id == "anime") {
            bern::modules::set_enabled("anime", true);
        }
        for id in ALL_MODULES.iter().filter(|id| **id != "anime") {
            if wanted.iter().any(|new| new == id) && !previous.iter().any(|old| old == id) {
                bern::modules::set_enabled(id, true);
            }
        }
        Ok(())
    }

    pub(crate) fn publish_feature_selection(&mut self, selected: &[String]) {
        self.saved_modules = Some(selected.to_vec());
        #[cfg(feature = "bern-module-account")]
        let account_was_enabled = self.state.features.account;
        let plugins_were_running = self.state.features.plugins;
        let assistant_was_enabled = self.state.features.assistant;
        self.state.features = feature_selection(selected);
        self.state.chat.enabled = self.state.features.assistant;
        if plugins_were_running != self.state.features.plugins {
            self.set_plugins_running(self.state.features.plugins);
        }
        if assistant_was_enabled != self.state.features.assistant {
            self.set_assistant_enabled(self.state.features.assistant);
        }
        #[cfg(feature = "bern-module-account")]
        if account_was_enabled != self.state.features.account {
            self.set_account_enabled(self.state.features.account);
        }
        self.state.module_count = module_count(selected);
        self.state.preset = preset_of(selected);
        self.apply_enhancement();
        self.apply_filter();
        self.apply_danmaku();
    }
}
impl ErikaEngine {
    pub(crate) fn notify(&mut self, notice: Notice) {
        self.state.notice = Some(notice);
        self.state.has_notice = true;
        self.state.notice_revision += 1;
        self.notice_at = Some(web_time::Instant::now());
    }
}
impl erika::Queries for ErikaEngine {
    fn chat_history(
        &self,
        text: String,
        recent: bool,
        _revision: i64,
        answer: Answer<erika::ChatHistory>,
    ) {
        if !self.state.chat.enabled {
            answer.ok(erika::ChatHistory {
                rows: Vec::new(),
                empty: true,
            });
            return;
        }
        answer.ok(crate::assistant::history_rows(&self.state.chat, &text, recent));
    }

    fn search_actions(&self, text: String, answer: bern::prelude::Answer<erika::SearchActions>) {
        answer.ok(crate::search::actions(&text, &self.state.features));
    }

    fn find_settings(&self, text: String, answer: Answer<Vec<SettingResult>>) {
        answer.ok(crate::search::settings(&text, &self.state.features));
    }

    fn bangumi_search(&self, keyword: String, answer: Answer<Vec<erika::BangumiSubject>>) {
        let keyword = keyword.trim().to_string();
        if keyword.is_empty() {
            answer.ok(Vec::new());
            return;
        }
        #[cfg(target_arch = "wasm32")]
        {
            answer.fail(CommandError::new(
                "platform_unavailable",
                "纯网页版无法直接搜索 Bangumi，请使用桌面版、手机版或 WebUI",
            ));
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            std::thread::spawn(move || {
                if answer.is_cancelled() {
                    return;
                }
                let result = erika_dandanplay::bangumi::search_subjects_blocking(&keyword)
                    .map(|subjects| {
                        subjects
                            .into_iter()
                            .map(|s| erika::BangumiSubject {
                                id: s.id,
                                name: s.name,
                                name_cn: s.name_cn,
                                date: s.date,
                                rating: s.rating,
                                summary: s.summary,
                            })
                            .collect()
                    })
                    .map_err(|error| CommandError::new("bangumi_failed", error.message));
                answer.send(result);
            });
        }
    }

    fn bangumi_subject(&self, subject_id: i64, answer: Answer<erika::BangumiSubjectDetail>) {
        if subject_id <= 0 {
            answer.fail(CommandError::new(
                "invalid_arguments",
                "Bangumi subject_id 必须为正整数",
            ));
            return;
        }
        #[cfg(target_arch = "wasm32")]
        {
            answer.fail(CommandError::new(
                "platform_unavailable",
                "纯网页版无法直接读取 Bangumi 条目，请使用桌面版、手机版或 WebUI",
            ));
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            #[cfg(feature = "bern-module-account")]
            let signed_in = self.state.bangumi.signed_in;
            #[cfg(not(feature = "bern-module-account"))]
            let signed_in = false;
            let session = if signed_in {
                erika_dandanplay::bangumi::site::account_session()
            } else {
                None
            };
            std::thread::spawn(move || {
                if answer.is_cancelled() {
                    return;
                }
                let subject = match erika_dandanplay::bangumi::subject_blocking(subject_id) {
                    Ok(subject) => subject,
                    Err(error) => {
                        answer.fail(CommandError::new("bangumi_failed", error.message));
                        return;
                    }
                };
                let public_episodes =
                    erika_dandanplay::bangumi::subject_episodes_blocking(subject_id)
                        .unwrap_or_default();
                let collection = match session {
                    Some(ref session) => {
                        match erika_dandanplay::bangumi::site::collection_with(session, subject_id)
                        {
                            Ok(collection) => Some(collection),
                            Err(error) if error.sign_in => {
                                answer.fail(CommandError::new("bangumi_required", error.message));
                                return;
                            }
                            Err(error) => {
                                answer.fail(CommandError::new("bangumi_failed", error.message));
                                return;
                            }
                        }
                    }
                    None => None,
                };
                let episode_kind = |kind: erika_dandanplay::bangumi::site::EpisodeKind| match kind {
                    erika_dandanplay::bangumi::site::EpisodeKind::Main => "main",
                    erika_dandanplay::bangumi::site::EpisodeKind::Special => "special",
                    erika_dandanplay::bangumi::site::EpisodeKind::Other => "other",
                };
                let watched_ids: std::collections::HashSet<i64> = collection
                    .as_ref()
                    .map(|c| {
                        c.episodes
                            .iter()
                            .filter(|ep| ep.watched)
                            .map(|ep| ep.id)
                            .collect()
                    })
                    .unwrap_or_default();
                let mut episodes: Vec<erika::BangumiEpisode> = public_episodes
                    .into_iter()
                    .map(|ep| erika::BangumiEpisode {
                        id: ep.id,
                        number: ep.number,
                        name: ep.name,
                        air_date: ep.air_date,
                        kind: episode_kind(ep.kind).into(),
                        watched: watched_ids.contains(&ep.id),
                    })
                    .collect();
                if let Some(ref c) = collection {
                    for ep in &c.episodes {
                        if !episodes.iter().any(|item| item.id == ep.id) {
                            episodes.push(erika::BangumiEpisode {
                                id: ep.id,
                                number: ep.number as f64,
                                name: String::new(),
                                air_date: ep.air_date.clone().unwrap_or_default(),
                                kind: episode_kind(ep.kind).into(),
                                watched: ep.watched,
                            });
                        }
                    }
                }
                let interest_key = |interest: Option<erika_dandanplay::bangumi::site::Interest>| {
                    use erika_dandanplay::bangumi::site::Interest;
                    match interest {
                        Some(Interest::Wish) => "wish".into(),
                        Some(Interest::Collect) => "collect".into(),
                        Some(Interest::Do) => "do".into(),
                        Some(Interest::OnHold) => "on_hold".into(),
                        Some(Interest::Dropped) => "dropped".into(),
                        None => String::new(),
                    }
                };
                let (status, score, comment, tags, private) = match collection {
                    Some(c) => (
                        interest_key(c.interest),
                        c.rating,
                        c.comment,
                        c.tags,
                        c.private,
                    ),
                    None => (String::new(), 0, String::new(), String::new(), false),
                };
                answer.ok(erika::BangumiSubjectDetail {
                    id: subject.id,
                    name: subject.name,
                    name_cn: subject.name_cn,
                    date: subject.date,
                    rating: subject.rating,
                    summary: subject.summary,
                    signed_in: session.is_some(),
                    status,
                    score,
                    comment,
                    tags,
                    private,
                    episodes,
                });
            });
        }
    }

    fn plugin_tools(&self, answer: Answer<String>) {
        answer.ok(self.plugin_tools_json());
    }

    fn runtime_logs(
        &self,
        level: erika::RuntimeLogLevel,
        keyword: String,
        limit: i64,
        answer: Answer<erika::RuntimeLogSnapshot>,
    ) {
        answer.ok(crate::runtime_logs::query_snapshot(level, &keyword, limit));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erika::{Commands, Engine};

    /// An engine with Erika's own non-module features turned off: the modules'
    /// callbacks then decide the whole choice.
    fn without_plugins() -> ErikaEngine {
        let mut engine = ErikaEngine::default();
        engine.set_module("plugins".into(), false).unwrap();
        #[cfg(feature = "bern-agent")]
        engine.set_module("assistant".into(), false).unwrap();
        engine
    }

    #[test]
    fn plugins_are_a_choice_no_module_reports() {
        let mut engine = without_plugins();
        engine.set_module("plugins".into(), true).unwrap();
        assert!(engine.state.features.plugins);
        // Erika runs them: no module starts for them, and the modules'
        // callbacks keep the choice.
        assert!(
            !engine
                .initial_modules()
                .unwrap()
                .iter()
                .any(|id| id == "plugins")
        );
        engine.modules_changed(&[]);
        assert!(engine.state.features.plugins);
        assert_eq!(engine.state.preset, OnboardingPreset::Custom);
        engine.set_module("plugins".into(), false).unwrap();
        assert!(!engine.state.features.plugins);
        assert_eq!(engine.state.preset, OnboardingPreset::Pure);
    }

    #[cfg(feature = "bern-agent")]
    #[test]
    fn assistant_is_a_choice_no_module_reports() {
        let mut engine = without_plugins();
        assert!(!engine.state.features.assistant);
        assert!(!engine.state.chat.enabled);
        assert!(engine.assistant_ask("hello".into(), String::new()).is_err());
        engine.set_module("assistant".into(), true).unwrap();
        assert!(engine.state.features.assistant);
        assert!(engine.state.chat.enabled);
        assert!(
            !engine
                .initial_modules()
                .unwrap()
                .iter()
                .any(|id| id == "assistant")
        );
        engine.modules_changed(&[]);
        assert!(engine.state.features.assistant);
        assert!(engine.state.chat.enabled);
        assert_eq!(engine.state.preset, OnboardingPreset::Custom);
        engine.set_module("assistant".into(), false).unwrap();
        assert!(!engine.state.features.assistant);
        assert!(!engine.state.chat.enabled);
        assert_eq!(engine.state.preset, OnboardingPreset::Pure);
    }

    #[test]
    fn module_callbacks_keep_the_preview_in_sync() {
        let mut engine = without_plugins();
        engine.modules_changed(&[]);
        assert_eq!(engine.state.module_count, 0);
        assert_eq!(engine.state.preset, OnboardingPreset::Pure);
        assert!(!engine.state.features.account);
        assert!(!engine.state.features.library);
        engine.modules_changed(
            &ANIME_MODULES
                .iter()
                .map(|id| (*id).into())
                .collect::<Vec<_>>(),
        );
        assert_eq!(engine.state.preset, OnboardingPreset::Anime);
        assert_eq!(
            engine.state.features.account,
            cfg!(feature = "bern-module-account")
        );
        assert!(engine.state.features.anime && engine.state.features.library);
        assert!(!engine.state.features.sources);
        assert!(engine.set_module("missing".into(), true).is_err());
    }

    #[test]
    fn new_shows_and_library_keep_details_until_both_are_off() {
        for library in [false, true] {
            for new_shows in [false, true] {
                let mut engine = without_plugins();
                engine.modules_changed(&[]);
                engine.set_module("library".into(), library).unwrap();
                if engine.pending_modules.is_some() {
                    engine.modules_changed(&engine.initial_modules().unwrap());
                }
                engine.set_module("anime".into(), new_shows).unwrap();
                let runtime = engine.initial_modules().unwrap();
                assert_eq!(runtime.iter().any(|id| id == "anime"), library || new_shows);
                if engine.pending_modules.is_some() {
                    engine.modules_changed(&runtime);
                }
                assert_eq!(engine.state.features.library, library);
                assert_eq!(engine.state.features.anime, new_shows);
                assert_eq!(
                    engine.state.module_count,
                    i64::from(library) + i64::from(new_shows)
                );
            }
        }
    }

    #[test]
    fn toggling_new_shows_with_library_running_does_not_restart_details() {
        let mut engine = ErikaEngine::default();
        engine.modules_changed(&["library".into(), "anime".into()]);
        engine.set_module("anime".into(), false).unwrap();
        assert!(!engine.state.features.anime);
        assert!(engine.pending_modules.is_none());
        assert!(
            engine
                .initial_modules()
                .unwrap()
                .iter()
                .any(|id| id == "anime")
        );
        engine.set_module("anime".into(), true).unwrap();
        assert!(engine.state.features.anime);
        assert!(engine.pending_modules.is_none());
        engine.set_module("anime".into(), false).unwrap();
        engine.set_module("library".into(), false).unwrap();
        assert!(engine.initial_modules().unwrap().is_empty());
    }

    #[test]
    fn intermediate_runtime_callbacks_do_not_overwrite_feature_choices() {
        let mut engine = without_plugins();
        engine.modules_changed(&[]);
        engine.set_module("library".into(), true).unwrap();
        engine.modules_changed(&["anime".into()]);
        assert!(engine.state.features.library);
        assert!(!engine.state.features.anime);
        engine.modules_changed(&["anime".into(), "library".into()]);
        assert!(engine.pending_modules.is_none());
        assert_eq!(engine.saved_modules.as_deref().unwrap(), ["library"]);
    }

    #[test]
    fn library_alone_satisfies_sync_and_disabling_the_last_content_feature_stops_it() {
        let mut selected = vec!["library".into()];
        change_feature(&mut selected, "sync", true);
        assert!(selected.iter().any(|id| id == "account"));
        assert!(selected.iter().any(|id| id == "sync"));
        assert!(!selected.iter().any(|id| id == "anime"));
        change_feature(&mut selected, "anime", true);
        change_feature(&mut selected, "anime", false);
        assert!(selected.iter().any(|id| id == "sync"));
        change_feature(&mut selected, "library", false);
        assert!(!selected.iter().any(|id| id == "sync"));
    }
}
