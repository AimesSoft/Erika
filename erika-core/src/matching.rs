//! Which episode a video is. Once its file is known, dandanplay matches it
//! by its name and fingerprint, on another thread; the file is then linked
//! to the episode in the database, the player names the anime and the
//! episode, and dandanplay's danmaku of the episode come along. A file
//! matched before needs no request.

use super::*;
use erika_store::{FileId, Fingerprint};

/// What came back for the video playing.
pub(super) fn initial() -> PlayerMatching {
    PlayerMatching {
        open: false,
        target: MatchingTarget::Content,
        seasons: Vec::new(),
        season: String::new(),
        loading: false,
        error: String::new(),
        selected: None,
        shows: Vec::new(),
        episodes: Vec::new(),
    }
}

pub(super) fn danmaku_key(id: i64) -> String {
    if id < 0 {
        format!("misaka:{}", id.unsigned_abs())
    } else {
        format!("dandanplay:{id}")
    }
}

fn danmaku_id(key: &str) -> Result<i64, CommandError> {
    let (provider, value) = key
        .split_once(':')
        .ok_or_else(|| CommandError::new("invalid_id", "弹幕标识不正确"))?;
    let id = value
        .parse::<i64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(|| CommandError::new("invalid_id", "弹幕标识不正确"))?;
    match provider {
        "dandanplay" => Ok(id),
        "misaka" => Ok(-id),
        _ => Err(CommandError::new("invalid_id", "弹幕来源不正确")),
    }
}

fn search_show(show: erika_dandanplay::Found) -> MatchingShow {
    MatchingShow {
        id: danmaku_key(show.anime_id),
        name: show.anime_title,
        loading: show.summary.trim().is_empty() || show.image_url.is_empty(),
        poster: MediaSource {
            url: show.image_url,
        },
        summary: show.summary,
        kind: show.type_description,
        episode_count: show.episode_count,
    }
}

fn enrich_show(show: &mut MatchingShow, details: &erika_dandanplay::Details) {
    if !details.image_url.is_empty() {
        show.poster.url = details.image_url.clone();
    }
    if !details.summary.trim().is_empty() {
        show.summary = details.summary.clone();
    }
    if !details.type_description.is_empty() {
        show.kind = details.type_description.clone();
    }
    if !details.episodes.is_empty() {
        show.episode_count = details.episodes.len() as i64;
    }
    show.loading = false;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn details() -> erika_dandanplay::Details {
        erika_dandanplay::Details {
            bangumi_url: String::new(),
            anime_id: 42,
            anime_title: "匹配测试".into(),
            image_url: String::new(),
            summary: String::new(),
            rating: 0.0,
            tags: Vec::new(),
            type_description: String::new(),
            episodes: vec![erika_dandanplay::EpisodeInfo {
                episode_id: 420002,
                episode_number: "2".into(),
                episode_title: "第二集".into(),
                air_date: None,
                last_watched: None,
            }],
            is_on_air: false,
            air_day: None,
            is_favorited: false,
            user_rating: 0,
            favorite_status: None,
        }
    }

    fn show() -> MatchingShow {
        MatchingShow {
            id: danmaku_key(42),
            name: "匹配测试".into(),
            poster: MediaSource { url: String::new() },
            summary: String::new(),
            kind: String::new(),
            episode_count: 1,
            loading: true,
        }
    }

    #[test]
    fn stale_search_and_details_cannot_replace_the_latest_selection() {
        let mut e = ErikaEngine::default();
        e.state.matching.target = MatchingTarget::Danmaku;
        e.search_revision = 3;
        e.state.matching.loading = true;
        e.state.matching.selected = Some(show());
        e.found.lock().unwrap().extend([
            Found::Search {
                revision: 2,
                result: Err("过期错误".into()),
            },
            Found::Details {
                revision: 2,
                id: 42,
                result: Ok(details()),
            },
        ]);
        e.take_found();
        assert!(e.state.matching.loading);
        assert!(e.state.matching.error.is_empty());
        assert!(e.match_details.is_none());
        e.found.lock().unwrap().push(Found::Details {
            revision: 3,
            id: 42,
            result: Ok(details()),
        });
        e.take_found();
        assert!(!e.state.matching.loading);
        assert_eq!(e.state.matching.episodes[0].id, danmaku_key(420002));
    }

    #[test]
    fn previews_enrich_results_and_cached_selection_keeps_the_results_on_back() {
        let mut e = ErikaEngine::default();
        e.state.matching.target = MatchingTarget::Danmaku;
        e.search_revision = 3;
        e.state.matching.shows = vec![show()];
        let mut rich = details();
        rich.image_url = "https://example.com/poster.jpg".into();
        rich.summary = "能帮助识别作品的简介。".into();
        e.match_previews_active = 1;
        e.found.lock().unwrap().push(Found::Preview {
            revision: 2,
            id: 42,
            result: Ok(rich.clone()),
        });
        e.take_found();
        assert!(e.state.matching.shows[0].poster.url.is_empty());
        assert_eq!(e.match_previews_active, 1);
        e.found.lock().unwrap().push(Found::Preview {
            revision: 3,
            id: 42,
            result: Ok(rich.clone()),
        });
        e.take_found();
        assert_eq!(e.state.matching.shows[0].summary, rich.summary);
        assert_eq!(e.match_previews_active, 0);
        e.choose_show(danmaku_key(42)).unwrap();
        assert!(!e.state.matching.loading);
        assert_eq!(
            e.state.matching.selected.as_ref().unwrap().poster.url,
            rich.image_url
        );
        assert_eq!(e.state.matching.episodes[0].id, danmaku_key(420002));
        e.back_to_match_results().unwrap();
        e.found.lock().unwrap().push(Found::Details {
            revision: 3,
            id: 42,
            result: Ok(rich),
        });
        e.take_found();
        assert!(e.state.matching.selected.is_none());
        assert!(e.state.matching.episodes.is_empty());
        assert!(e.match_details.is_none());
        assert_eq!(e.state.matching.shows.len(), 1);
    }

    #[test]
    fn missing_preview_preserves_search_metadata_and_does_not_block_selection() {
        let mut e = ErikaEngine::default();
        e.state.matching.target = MatchingTarget::Danmaku;
        let mut result = show();
        result.poster.url = "https://example.com/search-poster.jpg".into();
        e.state.matching.shows = vec![result];
        e.found.lock().unwrap().push(Found::Preview {
            revision: 0,
            id: 42,
            result: Err("offline".into()),
        });
        e.take_found();
        assert!(!e.state.matching.shows[0].loading);
        assert!(!e.state.matching.shows[0].poster.url.is_empty());
        assert!(e.state.matching.error.is_empty());
        // A late response for a different show must not replace the selection.
        let mut selected = show();
        selected.id = danmaku_key(99);
        e.state.matching.selected = Some(selected);
        e.state.matching.loading = true;
        e.found.lock().unwrap().push(Found::Details {
            revision: 0,
            id: 42,
            result: Ok(details()),
        });
        e.take_found();
        assert!(e.state.matching.loading);
        assert!(e.state.matching.episodes.is_empty());
    }

    #[test]
    fn manual_matching_is_saved_and_auto_match_can_be_disabled_mid_request() {
        let mut e = ErikaEngine::default();
        e.state.matching.target = MatchingTarget::Danmaku;
        e.state.playing = true;
        e.state.features.danmaku = false; // No network is needed for this state transition.
        let fingerprint = Fingerprint {
            md5: "11111111111111111111111111111111".into(),
            size: 123,
        };
        let file =
            e.db.opened("file:///match-test.mkv", Some(&fingerprint))
                .unwrap();
        e.file = Some(file);
        let job = erika_store::catalog::CatalogJob {
            id: erika_catalog::MediaId::new().0,
            file: Some(file),
            input_revision: 0,
            phase: "recognition".into(),
            state: "queued".into(),
            payload: "{}".into(),
            error: String::new(),
            next_attempt: 0,
        };
        e.db.catalog_job_enqueue(&job).unwrap();
        e.db.catalog_job_transition(&job.id, "queued", "running", "recognition", "", 0)
            .unwrap();
        e.state.preferences.auto_match = false;
        e.found.lock().unwrap().push(Found::Resolved {
            revision: e.match_revision,
            file,
            job: job.id.clone(),
            danmaku_revision: 0,
            report: erika_catalog::resolve::FileResolution {
                recognition: None,
                recognition_error: None,
                resolution: Ok(erika_catalog::resolve::Resolution::Pending {
                    candidates: Vec::new(),
                    recognition: None,
                    reason: "需要确认".into(),
                    conflict: false,
                }),
            },
        });
        e.take_found();
        assert!(e.db.catalog_binding(file).unwrap().is_none());
        assert_eq!(
            e.db.catalog_job(&job.id).unwrap().unwrap().state,
            "cancelled"
        );
        e.match_details = Some(details());
        e.state.matching.open = true;
        e.capture_match_revisions().unwrap();
        e.confirm_episode(danmaku_key(420002)).unwrap();
        assert!(e.db.file_episode(file).is_none());
        assert!(e.db.catalog_binding(file).unwrap().is_none());
        assert_eq!(
            e.db.catalog_danmaku(file).unwrap().unwrap().reference.id,
            "420002"
        );
        assert_eq!(e.episode_playing, Some(420002));
        assert_eq!(e.state.title, details().anime_title);
        assert_eq!(
            e.state.subtitle,
            PlayingNote::Media {
                label: "第 2 集 · 第二集".into(),
            }
        );
        assert_eq!(e.state.player.episode, 2);
        assert!(!e.state.matching.open);
    }

    #[test]
    fn playback_missing_danmaku_bridge_binds_file_and_activates_online_danmaku() {
        let mut e = ErikaEngine::default();
        e.state.playing = true;
        e.state.video = true;
        e.state.features.danmaku = true;
        e.state.preferences.auto_match = true;
        let work_ref = erika_catalog::ProviderRef::tmdb(erika_catalog::Kind::Tv, 37863).unwrap();
        let work_id = erika_catalog::MediaId::for_ref(&work_ref);
        let s1_ref = erika_catalog::ProviderRef::tmdb(erika_catalog::Kind::Season, 378631).unwrap();
        let s1_id = erika_catalog::MediaId::for_ref(&s1_ref);
        let ep15_ref =
            erika_catalog::ProviderRef::tmdb(erika_catalog::Kind::Episode, 3786315).unwrap();
        let ep15_id = erika_catalog::MediaId::for_ref(&ep15_ref);
        let work = erika_catalog::MediaNode {
            id: work_id.clone(),
            kind: erika_catalog::Kind::Tv,
            parent: None,
            root: work_id.clone(),
            season_number: None,
            episode_number: None,
            original_label: String::new(),
            title: "钢之炼金术师".into(),
            original_title: "鋼の錬金術師".into(),
            overview: String::new(),
            date: "2003-10-04".into(),
            original_language: "ja".into(),
            runtime_minutes: None,
            reference: Some(work_ref),
            artwork: Default::default(),
            revision: 0,
        };
        let season = erika_catalog::MediaNode {
            id: s1_id.clone(),
            kind: erika_catalog::Kind::Season,
            parent: Some(work_id.clone()),
            root: work_id.clone(),
            season_number: Some(1),
            episode_number: None,
            original_label: String::new(),
            title: "第 1 季".into(),
            original_title: String::new(),
            overview: String::new(),
            date: "2003-10-04".into(),
            original_language: "ja".into(),
            runtime_minutes: None,
            reference: Some(s1_ref),
            artwork: Default::default(),
            revision: 0,
        };
        let ep15 = erika_catalog::MediaNode {
            id: ep15_id.clone(),
            kind: erika_catalog::Kind::Episode,
            parent: Some(s1_id.clone()),
            root: work_id,
            season_number: Some(1),
            episode_number: Some(15),
            original_label: "S01E15".into(),
            title: "伊修巴尔大屠杀".into(),
            original_title: String::new(),
            overview: String::new(),
            date: "2004-01-17".into(),
            original_language: "ja".into(),
            runtime_minutes: None,
            reference: Some(ep15_ref),
            artwork: Default::default(),
            revision: 0,
        };
        let fp = Fingerprint {
            md5: "22222222222222222222222222222222".into(),
            size: 456,
        };
        let file = e
            .db
            .opened("file:///fma/Season%202/fma-015.mkv", Some(&fp))
            .unwrap();
        e.db.catalog_apply(
            &[work, season, ep15],
            &[],
            &[erika_catalog::FileBinding {
                file,
                revision: 0,
                decision: erika_catalog::Decision::Manual,
                items: vec![erika_catalog::BindingItem {
                    media: ep15_id,
                    start_seconds: None,
                    end_seconds: None,
                }],
                evidence: "manual:tmdb-library".into(),
            }],
            &[],
        )
        .unwrap();
        e.file = Some(file);

        // Before bridge: TMDB content is decided, danmaku is missing.
        assert!(e.show_catalog(file).unwrap());
        assert!(e.episode_playing.is_none());
        assert!(e.db.catalog_danmaku(file).unwrap().is_none());
        // Bridge target is discovered cleanly for playback fallback.
        let plan = erika_store::catalog_danmaku::bridge_target_for_file(&e.db, file).unwrap();
        assert_eq!(plan.target, s1_id);

        // Deliver cached/bridged dandanplay subject; playback binds and triggers danmaku load.
        let bridge = erika_dandanplay::catalog::DandanplayBridge {
            reference: erika_catalog::ProviderRef {
                provider: erika_catalog::Provider::Dandanplay,
                scope: String::new(),
                kind: erika_catalog::Kind::Subject,
                id: "136".into(),
            },
            details: erika_dandanplay::catalog::Details {
                anime_id: 136,
                anime_title: "钢之炼金术师".into(),
                episodes: vec![erika_dandanplay::catalog::Episode {
                    episode_id: 1360015,
                    episode_number: "15".into(),
                    episode_title: "伊修巴尔大屠杀".into(),
                    ..Default::default()
                }],
                ..Default::default()
            },
        };
        // Pre-seed cache so `fetch_online_danmaku` completes locally without network/token.
        super::danmaku_cache::put(
            1360015,
            None,
            r#"[{"t":1.0,"m":"hi","c":16777215,"type":1}]"#,
            1,
        );
        e.danmaku_bridge_in_flight.insert(s1_id.clone());
        e.found.lock().unwrap().push(Found::DanmakuBridge {
            revision: e.match_revision,
            file,
            target: s1_id.clone(),
            bridged: Some(bridge),
        });
        e.take_found();

        assert!(!e.danmaku_bridge_in_flight.contains(&s1_id));
        assert_eq!(
            e.db.catalog_danmaku(file).unwrap().unwrap().reference.id,
            "1360015"
        );
        assert_eq!(e.episode_playing, Some(1360015));
        assert!(
            e.db.catalog_links(&s1_id)
                .unwrap()
                .iter()
                .any(|l| l.reference.provider == erika_catalog::Provider::Dandanplay
                    && l.reference.id == "136")
        );
    }
}

pub(super) enum Found {
    Catalog(super::catalog_matching::Reply),
    Search {
        revision: u64,
        result: Result<Vec<erika_dandanplay::Found>, String>,
    },
    Details {
        revision: u64,
        id: i64,
        result: Result<erika_dandanplay::Details, String>,
    },
    Preview {
        revision: u64,
        id: i64,
        result: Result<erika_dandanplay::Details, String>,
    },
    Sent {
        revision: u64,
        request_generation: u64,
        text: String,
        /// The color it was sent in, `0xRRGGBB`.
        color: i64,
        result: Result<(), String>,
    },
    Resolved {
        revision: u64,
        file: FileId,
        job: String,
        danmaku_revision: u64,
        report: erika_catalog::resolve::FileResolution,
    },
    Comments {
        revision: u64,
        request_generation: u64,
        episode: i64,
        result: Result<(String, usize), String>,
    },
    RefreshedComments {
        revision: u64,
        request_generation: u64,
        episode: i64,
        remote: Option<String>,
        previous_json: String,
        result: Result<(String, usize), String>,
    },
    PreloadResolved {
        preload_revision: u64,
        file: FileId,
        job: String,
        danmaku_revision: u64,
        report: erika_catalog::resolve::FileResolution,
    },
    PreloadComments {
        preload_revision: u64,
        file: FileId,
        episode: i64,
        result: Result<(String, usize), String>,
    },
    DanmakuBridge {
        revision: u64,
        file: FileId,
        target: erika_catalog::MediaId,
        bridged: Option<erika_dandanplay::catalog::DandanplayBridge>,
    },
}

pub(super) enum PreloadRecognition {
    None,
    LocalJob(String),
    PluginSource,
}

pub(super) fn danmaku_episode_id(danmaku: &erika_catalog::DanmakuBinding) -> Option<i64> {
    let id = danmaku
        .reference
        .id
        .parse::<i64>()
        .ok()
        .filter(|id| *id > 0);
    match danmaku.reference.provider {
        erika_catalog::Provider::Dandanplay => id,
        erika_catalog::Provider::Misaka
            if erika_dandanplay::custom::server().as_deref()
                == Some(danmaku.reference.scope.as_str()) =>
        {
            id.map(|id| -id)
        }
        _ => None,
    }
}

impl ErikaEngine {
    /// Start recognizing the video at `source`, whose file was just read.
    pub(super) fn recognize_with_fetch(
        &mut self,
        source: &MediaSource,
        fingerprint: Option<Fingerprint>,
        allow_online_fetch: bool,
    ) {
        let Some(file) = self.file else {
            return;
        };
        match self.show_catalog_inner(file, allow_online_fetch) {
            Ok(true) => return,
            Ok(false) => {}
            Err(error) => {
                self.notify(Notice::OperationFailed {
                    reason: error.message,
                });
                return;
            }
        }
        if !self.state.preferences.auto_match {
            return;
        }
        if erika_store::plugin_sources::is_address(&source.url) {
            // The opaque address is not a filename, and an upstream fingerprint
            // is not evidence that this device read the file's bytes.
            if let Err(error) = self.recognize_source_item(&source.url) {
                self.notify(Notice::OperationFailed {
                    reason: error.message,
                });
            }
            return;
        }
        let name = source.file_name().unwrap_or_default();
        let directory = bern::files::file_path(&source.url)
            .and_then(|p| p.parent().map(|p| p.to_string_lossy().into_owned()))
            .unwrap_or_default();
        let (job, danmaku_revision) = match self.prepare_recognition_job(file, &name, &directory) {
            Ok(Some(value)) => value,
            Ok(None) => return,
            Err(error) => {
                self.notify(Notice::OperationFailed {
                    reason: error.message,
                });
                return;
            }
        };
        let (revision, client, inbox) = (
            self.match_revision,
            self.metadata.clone(),
            self.found.clone(),
        );
        let waker = bern::wake::waker();
        erika_catalog::client::spawn(async move {
            let report = erika_dandanplay::catalog::resolve_file(
                &client,
                &name,
                &directory,
                fingerprint.as_ref().map(|f| (f.md5.as_str(), f.size)),
                None,
                None,
            )
            .await;
            inbox
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(Found::Resolved {
                    revision,
                    file,
                    job,
                    danmaku_revision,
                    report,
                });
            if let Some(waker) = waker {
                waker.wake();
            }
        });
    }

    pub(super) fn spawn_preload_recognition(
        &mut self,
        preload_revision: u64,
        file: FileId,
        source: &MediaSource,
        fingerprint: Option<Fingerprint>,
    ) -> PreloadRecognition {
        if !self.state.preferences.auto_match {
            return PreloadRecognition::None;
        }
        if erika_store::plugin_sources::is_address(&source.url) {
            return match self.recognize_source_item(&source.url) {
                Ok(true) => {
                    self.drive_source_metadata();
                    PreloadRecognition::PluginSource
                }
                Ok(false) => PreloadRecognition::None,
                Err(error) => {
                    self.notify(Notice::OperationFailed {
                        reason: error.message,
                    });
                    PreloadRecognition::None
                }
            };
        }
        let name = source.file_name().unwrap_or_default();
        let directory = bern::files::file_path(&source.url)
            .and_then(|p| p.parent().map(|p| p.to_string_lossy().into_owned()))
            .unwrap_or_default();
        let (job, danmaku_revision) = match self.prepare_recognition_job(file, &name, &directory) {
            Ok(Some(value)) => value,
            Ok(None) => return PreloadRecognition::None,
            Err(error) => {
                self.notify(Notice::OperationFailed {
                    reason: error.message,
                });
                return PreloadRecognition::None;
            }
        };
        let job_id = job.clone();
        let (client, inbox) = (self.metadata.clone(), self.found.clone());
        let waker = bern::wake::waker();
        erika_catalog::client::spawn(async move {
            let report = erika_dandanplay::catalog::resolve_file(
                &client,
                &name,
                &directory,
                fingerprint.as_ref().map(|f| (f.md5.as_str(), f.size)),
                None,
                None,
            )
            .await;
            inbox
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(Found::PreloadResolved {
                    preload_revision,
                    file,
                    job,
                    danmaku_revision,
                    report,
                });
            if let Some(waker) = waker {
                waker.wake();
            }
        });
        PreloadRecognition::LocalJob(job_id)
    }

    fn prepare_recognition_job(
        &self,
        file: FileId,
        name: &str,
        directory: &str,
    ) -> erika_store::catalog::Result<Option<(String, u64)>> {
        let input_revision = self.db.catalog_revision(file)?;
        let previous = self.db.catalog_file_job(file, erika_store::now())?;
        if previous.as_ref().is_some_and(|j| {
            j.input_revision == input_revision
                && (matches!(j.state.as_str(), "running" | "pending" | "failed")
                    || (j.state == "retry" && j.next_attempt > erika_store::now()))
        }) {
            return Ok(None);
        }
        let job =
            match previous.filter(|j| j.state == "queued" && j.input_revision == input_revision) {
                Some(job) => job,
                None => {
                    let job = erika_store::catalog::CatalogJob {
                        id: erika_catalog::MediaId::new().0,
                        file: Some(file),
                        input_revision,
                        phase: "recognition".into(),
                        state: "queued".into(),
                        payload: serde_json::json!({"name":name,"directory":directory}).to_string(),
                        error: String::new(),
                        next_attempt: 0,
                    };
                    self.db.catalog_job_enqueue(&job)?;
                    job
                }
            };
        let claimed =
            self.db
                .catalog_job_transition(&job.id, "queued", "running", "recognition", "", 0)?;
        if claimed.state != "running" {
            return Ok(None);
        }
        Ok(Some((job.id, self.db.catalog_danmaku_revision(file)?)))
    }

    /// Content identity and danmaku identity are intentionally read separately.
    /// A metadata outage must not hide an already recognised danmaku track.
    pub(super) fn show_catalog(&mut self, file: FileId) -> erika_store::catalog::Result<bool> {
        self.show_catalog_inner(file, true)
    }

    fn show_catalog_inner(
        &mut self,
        file: FileId,
        allow_online_fetch: bool,
    ) -> erika_store::catalog::Result<bool> {
        let clock = (
            file,
            self.db.catalog_revision(file)?,
            self.db.catalog_danmaku_revision(file)?,
        );
        let binding = self.db.catalog_binding(file)?;
        let decided = binding.as_ref().is_some_and(|b| {
            b.decision != erika_catalog::Decision::Auto
                || (!b.items.is_empty()
                    && b.items.iter().all(|item| {
                        self.db
                            .catalog_node(&item.media)
                            .ok()
                            .flatten()
                            .is_some_and(|n| !n.is_fallback())
                    }))
        });
        let mut fetch_id = None;
        let danmaku = self.db.catalog_danmaku(file)?;
        let has_danmaku = danmaku.is_some();
        if let Some(danmaku) = danmaku {
            let changed = self
                .danmaku_binding
                .as_ref()
                .is_none_or(|b| b.revision != danmaku.revision || b.file != file);
            if changed {
                let track_changed = self.set_file_danmaku(danmaku.clone());
                self.episode_playing = danmaku_episode_id(&danmaku);
                if allow_online_fetch
                    && track_changed
                    && let Some(id) = self.episode_playing
                {
                    fetch_id = Some(id);
                }
            }
        } else if self.danmaku_binding.is_some() {
            self.reset_file_danmaku();
            self.apply_danmaku();
        }
        let blocked = binding
            .as_ref()
            .is_some_and(|b| b.decision == erika_catalog::Decision::Blocked);
        self.read_playing_content(clock, binding)?;
        if let Some(id) = fetch_id {
            self.fetch_online_danmaku(id);
        } else if !has_danmaku
            && decided
            && !blocked
            && allow_online_fetch
            && self.state.preferences.auto_match
            && self.state.features.danmaku
            && erika_dandanplay::token().is_some()
        {
            self.schedule_missing_danmaku_bridge(file);
        }
        Ok(decided)
    }

    fn schedule_missing_danmaku_bridge(&mut self, file: FileId) {
        let Some(plan) = erika_store::catalog_danmaku::bridge_target_for_file(&self.db, file)
        else {
            return;
        };
        if self.danmaku_bridge_in_flight.contains(&plan.target)
            || !self
                .danmaku_bridge_attempted
                .insert((file, plan.target.clone()))
        {
            return;
        }
        self.danmaku_bridge_in_flight.insert(plan.target.clone());
        let titles = erika_dandanplay::catalog::bridge_titles(&plan.work, plan.season.as_ref());
        let revision = self.match_revision;
        let target = plan.target.clone();
        let inbox = self.found.clone();
        let waker = bern::wake::waker();
        erika_catalog::client::spawn(async move {
            let bridged = erika_dandanplay::catalog::resolve_dandanplay_bridge(
                &plan.work_ref,
                &titles,
                plan.season_number,
                &plan.premiere_date,
                plan.bangumi_subject,
                plan.existing_dandanplay_id.as_deref(),
            )
            .await;
            inbox
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(Found::DanmakuBridge {
                    revision,
                    file,
                    target,
                    bridged,
                });
            if let Some(waker) = waker {
                waker.wake();
            }
        });
    }

    pub(super) fn online_danmaku_remote(&self, source: Option<&MediaSource>) -> Option<String> {
        source
            .map(|s| self.remote_transport(s).unwrap_or_else(|| s.clone()).url)
            .filter(|s| erika_dandanplay::remote::comment_url(s).is_some())
            .filter(|_| erika_dandanplay::token().is_none())
    }

    pub(super) fn can_fetch_online_danmaku(&self, id: i64, remote: Option<&str>) -> bool {
        self.state.features.danmaku
            && !(id > 0 && erika_dandanplay::token().is_none() && remote.is_none())
    }

    pub(super) fn fetch_online_danmaku(&mut self, id: i64) {
        if !self.state.features.danmaku || !self.state.video {
            return;
        }
        let remote = self.online_danmaku_remote(self.current_source());
        if !self.can_fetch_online_danmaku(id, remote.as_deref()) {
            return;
        }
        if let Some(cached) = danmaku_cache::get(id, remote.as_deref()) {
            self.danmaku_generation += 1;
            if let Some(kernel) = self.kernel().filter(|_| self.state.video)
                && self.load_danmaku(&kernel, "弹弹play", &cached.json).is_ok()
            {
                self.online_danmaku_count = cached.count;
                self.add_danmaku_source("弹弹play".into(), cached.count);
            }
            if cached.stale {
                self.refresh_online_danmaku_if_changed(id, cached.json);
            }
            return;
        }
        self.danmaku_generation += 1;
        let request_generation = self.danmaku_generation;
        let (revision, inbox) = (self.match_revision, self.found.clone());
        let waker = bern::wake::waker();
        erika_catalog::client::spawn(async move {
            let result = match remote {
                Some(stream) => erika_dandanplay::remote::comments(&stream),
                None if id < 0 => erika_dandanplay::custom::comments(id).map_err(|e| e.message),
                None => erika_dandanplay::catalog::comments(id)
                    .await
                    .map_err(|e| e.message),
            };
            inbox
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(Found::Comments {
                    revision,
                    request_generation,
                    episode: id,
                    result,
                });
            if let Some(waker) = waker {
                waker.wake();
            }
        });
    }

    pub(super) fn refresh_online_danmaku_if_changed(&mut self, id: i64, cached_json: String) {
        if !self.state.features.danmaku || !self.state.playing {
            return;
        }
        let remote = self.online_danmaku_remote(self.current_source());
        if !self.can_fetch_online_danmaku(id, remote.as_deref()) {
            return;
        }
        let revision = self.match_revision;
        let request_generation = self.danmaku_generation;
        let inbox = self.found.clone();
        let waker = bern::wake::waker();
        erika_catalog::client::spawn(async move {
            let result = match remote.as_deref() {
                Some(stream) => erika_dandanplay::remote::comments(stream),
                None if id < 0 => erika_dandanplay::custom::comments(id).map_err(|e| e.message),
                None => erika_dandanplay::catalog::comments(id)
                    .await
                    .map_err(|e| e.message),
            };
            inbox
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(Found::RefreshedComments {
                    revision,
                    request_generation,
                    episode: id,
                    remote,
                    previous_json: cached_json,
                    result,
                });
            if let Some(waker) = waker {
                waker.wake();
            }
        });
    }

    pub(super) fn spawn_preload_danmaku(
        &self,
        preload_revision: u64,
        file: FileId,
        source: &MediaSource,
        id: i64,
    ) -> bool {
        let remote = self.online_danmaku_remote(Some(source));
        if !self.can_fetch_online_danmaku(id, remote.as_deref()) {
            return false;
        }
        let inbox = self.found.clone();
        let waker = bern::wake::waker();
        erika_catalog::client::spawn(async move {
            let result = match remote {
                Some(stream) => erika_dandanplay::remote::comments(&stream),
                None if id < 0 => erika_dandanplay::custom::comments(id).map_err(|e| e.message),
                None => erika_dandanplay::catalog::comments(id)
                    .await
                    .map_err(|e| e.message),
            };
            inbox
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(Found::PreloadComments {
                    preload_revision,
                    file,
                    episode: id,
                    result,
                });
            if let Some(waker) = waker {
                waker.wake();
            }
        });
        true
    }

    /// Take in what matching and fetching danmaku came back with.
    pub(super) fn take_found(&mut self) {
        let found: Vec<Found> = std::mem::take(
            &mut *self
                .found
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        );
        for found in found {
            match found {
                Found::Catalog(reply) => self.take_catalog_match(reply),
                Found::Resolved {
                    revision,
                    file,
                    job,
                    danmaku_revision,
                    report,
                } => {
                    if !self.state.preferences.auto_match
                        || revision != self.match_revision
                        || self.file != Some(file)
                        || !self.state.playing
                    {
                        let _ = self.db.catalog_job_transition(
                            &job,
                            "running",
                            "cancelled",
                            "cancelled",
                            "播放或自动匹配设置已改变",
                            0,
                        );
                        continue;
                    }
                    match self
                        .db
                        .catalog_finish_resolution(&job, danmaku_revision, &report)
                    {
                        Ok(_) => {
                            self.invalidate_plugin_library_cache();
                            if let Err(error) = self.show_catalog(file) {
                                self.notify(Notice::OperationFailed {
                                    reason: error.message,
                                });
                            }
                            #[cfg(feature = "bern-module-anime")]
                            erika_anime_protocol::anime::calls::history_changed();
                            #[cfg(feature = "bern-module-library")]
                            erika_library_protocol::library::calls::history_changed();
                        }
                        Err(error) => self.notify(Notice::OperationFailed {
                            reason: error.message,
                        }),
                    }
                }
                Found::PreloadResolved {
                    preload_revision,
                    file,
                    job,
                    danmaku_revision,
                    report,
                } => {
                    let active = self.pending_playback.as_ref().is_some_and(|p| {
                        p.preload_revision == preload_revision
                            && p.file == file
                            && p.waiting_recognition
                    });
                    if !self.state.preferences.auto_match || !active {
                        let _ = self.db.catalog_job_transition(
                            &job,
                            "running",
                            "cancelled",
                            "cancelled",
                            "播放前加载已取消",
                            0,
                        );
                        continue;
                    }
                    match self
                        .db
                        .catalog_finish_resolution(&job, danmaku_revision, &report)
                    {
                        Ok(_) => {
                            self.invalidate_plugin_library_cache();
                            #[cfg(feature = "bern-module-anime")]
                            erika_anime_protocol::anime::calls::history_changed();
                            #[cfg(feature = "bern-module-library")]
                            erika_library_protocol::library::calls::history_changed();
                            self.on_preload_recognition_finished(file);
                        }
                        Err(error) => {
                            self.notify(Notice::OperationFailed {
                                reason: error.message,
                            });
                            self.on_preload_recognition_finished(file);
                        }
                    }
                }
                Found::Comments {
                    revision,
                    request_generation,
                    episode,
                    result,
                } => {
                    if revision != self.match_revision
                        || self.danmaku_generation != request_generation
                        || self.episode_playing != Some(episode)
                        || !self.state.playing
                    {
                        continue;
                    }
                    match result {
                        Ok((json, count)) => {
                            let remote = self.online_danmaku_remote(self.current_source());
                            danmaku_cache::put(episode, remote.as_deref(), &json, count);
                            if let Some(kernel) = self.kernel().filter(|_| self.state.video) {
                                if self.load_danmaku(&kernel, "弹弹play", &json).is_ok() {
                                    self.online_danmaku_count = count;
                                    self.add_danmaku_source("弹弹play".into(), count);
                                }
                            }
                        }
                        Err(reason) => self.notify(Notice::OperationFailed { reason }),
                    }
                }
                Found::RefreshedComments {
                    revision,
                    request_generation,
                    episode,
                    remote,
                    previous_json,
                    result,
                } => {
                    let Ok((json, count)) = result else {
                        continue;
                    };
                    danmaku_cache::put(episode, remote.as_deref(), &json, count);
                    if revision != self.match_revision
                        || self.danmaku_generation != request_generation
                        || self.episode_playing != Some(episode)
                        || !self.state.playing
                        || json == previous_json
                    {
                        continue;
                    }
                    if let Some(kernel) = self.kernel().filter(|_| self.state.video) {
                        if self.load_danmaku(&kernel, "弹弹play", &json).is_ok() {
                            self.online_danmaku_count = count;
                            self.add_danmaku_source("弹弹play".into(), count);
                        }
                    } else if self
                        .preloaded_danmaku
                        .as_ref()
                        .is_some_and(|preloaded| preloaded.episode == episode)
                    {
                        self.preloaded_danmaku = Some(player::PreloadedDanmaku {
                            episode,
                            json,
                            count,
                        });
                    }
                }
                Found::PreloadComments {
                    preload_revision,
                    file,
                    episode,
                    result,
                } => {
                    let active = self.pending_playback.as_ref().is_some_and(|p| {
                        p.preload_revision == preload_revision
                            && p.file == file
                            && p.episode == Some(episode)
                            && p.waiting_comments
                    });
                    if !active {
                        continue;
                    }
                    if let Ok((ref json, count)) = result {
                        let remote = self
                            .pending_playback
                            .as_ref()
                            .and_then(|p| p.launch.source.as_ref())
                            .and_then(|source| self.online_danmaku_remote(Some(source)));
                        danmaku_cache::put(episode, remote.as_deref(), json, count);
                    }
                    self.on_preload_comments_finished(episode, result);
                }
                Found::DanmakuBridge {
                    revision,
                    file,
                    target,
                    bridged,
                } => {
                    self.danmaku_bridge_in_flight.remove(&target);
                    if let Some(bridged) = bridged {
                        let written = erika_store::catalog_danmaku::apply_danmaku_batch(
                            &self.db,
                            &target,
                            &bridged.reference,
                            Some(file),
                            |f, rev, media| {
                                erika_dandanplay::catalog::danmaku_binding_for_media(
                                    f,
                                    rev,
                                    media,
                                    &bridged.details,
                                )
                            },
                        );
                        if written > 0
                            && revision == self.match_revision
                            && self.file == Some(file)
                            && self.state.playing
                            && let Err(error) = self.show_catalog(file)
                        {
                            self.notify(Notice::OperationFailed {
                                reason: error.message,
                            });
                        }
                    }
                }
                Found::Search { revision, result } => {
                    if revision != self.search_revision {
                        continue;
                    }
                    self.state.matching.loading = false;
                    match result {
                        Ok(shows) => {
                            self.state.matching.shows =
                                shows.into_iter().map(search_show).collect();
                            self.match_preview_queue = self
                                .state
                                .matching
                                .shows
                                .iter()
                                .filter(|s| s.loading)
                                .filter_map(|s| danmaku_id(&s.id).ok())
                                .collect();
                            self.load_match_previews();
                            if self.state.matching.shows.is_empty() {
                                self.state.matching.error = "没有找到作品，请换一个名称搜索".into();
                            }
                        }
                        Err(error) => self.state.matching.error = error,
                    }
                }
                Found::Details {
                    revision,
                    id,
                    result,
                } => {
                    if revision != self.search_revision
                        || self.state.matching.selected.as_ref().map(|s| s.id.as_str())
                            != Some(danmaku_key(id).as_str())
                    {
                        continue;
                    }
                    self.state.matching.loading = false;
                    match result {
                        Ok(details) => self.show_match_details(id, details),
                        Err(error) => self.state.matching.error = error,
                    }
                }
                Found::Preview {
                    revision,
                    id,
                    result,
                } => {
                    if revision != self.search_revision {
                        continue;
                    }
                    self.match_previews_active = self.match_previews_active.saturating_sub(1);
                    if let Some(show) = self
                        .state
                        .matching
                        .shows
                        .iter_mut()
                        .find(|s| s.id == danmaku_key(id))
                    {
                        show.loading = false;
                        if let Ok(details) = result {
                            enrich_show(show, &details);
                            if let Some(selected) = self
                                .state
                                .matching
                                .selected
                                .as_mut()
                                .filter(|s| s.id == danmaku_key(id))
                            {
                                enrich_show(selected, &details);
                            }
                            self.match_previews.insert(id, details);
                        }
                    }
                    self.load_match_previews();
                }
                Found::Sent {
                    revision,
                    request_generation,
                    text,
                    color,
                    result,
                } => {
                    if !self.state.playing
                        || revision != self.match_revision
                        || request_generation != self.danmaku_generation
                    {
                        continue;
                    }
                    self.state.player.sending_danmaku = false;
                    match result {
                        Ok(()) => {
                            self.send_own_danmaku(&text, color);
                            if self.state.player.danmaku_text == text {
                                self.state.player.danmaku_text.clear();
                                self.state.player.danmaku_sent_revision += 1;
                            }
                            self.notify(Notice::DanmakuSent);
                        }
                        Err(reason) => self.notify(Notice::OperationFailed { reason }),
                    }
                }
            }
        }
    }

    pub(super) fn search_match(&mut self, query: String) -> Result<(), CommandError> {
        self.require_playing()?;
        let query = query.trim().to_string();
        if query.is_empty() {
            return Err(CommandError::new("empty_query", "请输入作品名称"));
        }
        if self.state.matching.target == MatchingTarget::Content {
            return self.search_catalog_match(query);
        }
        self.capture_match_revisions()?;
        self.search_revision += 1;
        let revision = self.search_revision;
        self.state.matching.loading = true;
        self.state.matching.error.clear();
        self.state.matching.selected = None;
        self.state.matching.shows.clear();
        self.state.matching.episodes.clear();
        self.match_details = None;
        self.match_previews.clear();
        self.match_preview_queue.clear();
        self.match_previews_active = 0;
        in_background(&self.found, move || {
            let result = erika_dandanplay::search(&query);
            let custom = erika_dandanplay::custom::server()
                .map(|_| erika_dandanplay::custom::search(&query));
            let result = match (result, custom) {
                (Ok(mut shows), Some(Ok(extra))) => {
                    shows.extend(extra);
                    Ok(shows)
                }
                (Ok(shows), _) => Ok(shows),
                (Err(_), Some(Ok(shows))) => Ok(shows),
                (Err(e), _) => Err(e.message),
            };
            vec![Found::Search { revision, result }]
        });
        Ok(())
    }

    pub(super) fn choose_show(&mut self, key: String) -> Result<(), CommandError> {
        if self.state.matching.target == MatchingTarget::Content {
            return self.choose_catalog_show(key);
        }
        let id = danmaku_id(&key)?;
        let show = self
            .state
            .matching
            .shows
            .iter()
            .find(|s| s.id == danmaku_key(id))
            .ok_or_else(|| CommandError::new("unknown_show", "请先搜索作品"))?
            .clone();
        let revision = self.search_revision;
        self.state.matching.selected = Some(show);
        self.state.matching.loading = true;
        self.state.matching.error.clear();
        self.state.matching.episodes.clear();
        self.match_details = None;
        if let Some(details) = self.match_previews.get(&id).cloned() {
            self.show_match_details(id, details);
        } else {
            in_background(&self.found, move || {
                vec![Found::Details {
                    revision,
                    id,
                    result: erika_dandanplay::details(id).map_err(|e| e.message),
                }]
            });
        }
        Ok(())
    }

    /// Search results appear immediately. Fill their descriptions in the
    /// background, with at most three requests in flight for this search.
    fn load_match_previews(&mut self) {
        while self.match_previews_active < 3 {
            let Some(id) = self.match_preview_queue.pop_front() else {
                break;
            };
            let revision = self.search_revision;
            self.match_previews_active += 1;
            in_background(&self.found, move || {
                vec![Found::Preview {
                    revision,
                    id,
                    result: erika_dandanplay::details(id).map_err(|e| e.message),
                }]
            });
        }
    }

    /// The details of the show asked about as `asked`; a service may give
    /// them under the show's lasting id.
    fn show_match_details(&mut self, asked: i64, details: erika_dandanplay::Details) {
        self.state.matching.loading = false;
        if let Some(show) = self.state.matching.selected.as_mut() {
            enrich_show(show, &details);
        }
        if let Some(show) = self
            .state
            .matching
            .shows
            .iter_mut()
            .find(|s| s.id == danmaku_key(asked))
        {
            enrich_show(show, &details);
        }
        self.state.matching.episodes = details
            .episodes
            .iter()
            .map(|e| MatchingItem {
                id: danmaku_key(e.episode_id),
                name: format!("{} {}", e.episode_number, e.episode_title),
            })
            .collect();
        if details.episodes.is_empty() {
            self.state.matching.error = "这个作品没有可匹配的集数".into();
        }
        self.match_previews.insert(asked, details.clone());
        self.match_details = Some(details);
    }

    pub(super) fn confirm_episode(&mut self, key: String) -> Result<(), CommandError> {
        self.require_playing()?;
        if self.state.matching.target == MatchingTarget::Content {
            return self.confirm_catalog_item(key);
        }
        let id = danmaku_id(&key)?;
        let details = self
            .match_details
            .as_ref()
            .ok_or_else(|| CommandError::new("no_show", "请先选择弹幕作品"))?;
        let info = details
            .episodes
            .iter()
            .find(|e| e.episode_id == id)
            .ok_or_else(|| CommandError::new("no_episode", "请选择列表中的弹幕集数"))?;
        let title = format!("{} {}", details.anime_title, info.episode_title);
        let (file, _, revision) = self.match_revisions()?;
        let current = self
            .db
            .catalog_danmaku(file)
            .map_err(|e| CommandError::new(e.code, e.message))?;
        let provider = if id > 0 {
            erika_catalog::Provider::Dandanplay
        } else {
            erika_catalog::Provider::Misaka
        };
        let scope = if id < 0 {
            erika_dandanplay::custom::server()
                .ok_or_else(|| CommandError::new("no_server", "弹幕服务器未配置"))?
        } else {
            String::new()
        };
        let reference = erika_catalog::ProviderRef {
            provider,
            scope,
            kind: erika_catalog::Kind::Episode,
            id: id.unsigned_abs().to_string(),
        };
        let same = current.as_ref().is_some_and(|b| b.reference == reference);
        let display = (!details.anime_title.trim().is_empty()).then(|| {
            let ep_label = info.episode_number.trim();
            let ep_title = info.episode_title.trim();
            erika_catalog::DanmakuDisplay {
                anime_title: details.anime_title.trim().to_owned(),
                episode_title: (!ep_title.is_empty()).then(|| ep_title.to_owned()),
                season_number: None,
                episode_number: ep_label.parse::<u32>().ok().filter(|&n| n > 0),
                episode_label: (!ep_label.is_empty()).then(|| ep_label.to_owned()),
            }
        });
        let binding = erika_catalog::DanmakuBinding {
            file,
            reference,
            media: self.media_playing.clone(),
            manual: true,
            fingerprint_verified: false,
            shift_seconds: current
                .as_ref()
                .filter(|_| same)
                .map_or(0.0, |b| b.shift_seconds),
            user_shift_seconds: current.as_ref().map_or(0.0, |b| b.user_shift_seconds),
            revision,
            display,
        };
        self.db
            .catalog_apply(&[], &[], &[], &[binding])
            .map_err(|e| CommandError::new(e.code, e.message))?;
        // Selecting a danmaku track is NOT a content rematch or an account mapping.
        self.show_catalog(file)
            .map_err(|e| CommandError::new(e.code, e.message))?;
        self.state.matching.open = false;
        self.notify(Notice::Matched { title });
        Ok(())
    }

    pub(super) fn send_online_danmaku(&mut self, text: String) -> Result<(), CommandError> {
        if self.state.player.sending_danmaku {
            return Err(CommandError::new("sending", "弹幕正在发送"));
        }
        self.state.player.danmaku_text = text.clone();
        if !self.state.video {
            return Err(CommandError::new("no_video", "请先打开视频"));
        }
        if erika_dandanplay::token().is_none() {
            return Err(CommandError::new("sign_in", "请先登录弹弹play再发送弹幕"));
        }
        let episode = self
            .episode_playing
            .ok_or_else(|| CommandError::new("no_match", "请先匹配视频集数"))?;
        let text = text.trim().to_string();
        if text.is_empty() || text.chars().count() > 40 {
            return Err(CommandError::new(
                "invalid_comment",
                "弹幕需要包含 1–40 个字符",
            ));
        }
        let time = self.online_danmaku_time()?;
        self.state.player.danmaku_text = text.clone();
        self.state.player.sending_danmaku = true;
        let revision = self.match_revision;
        let request_generation = self.danmaku_generation;
        let color = self.state.player.danmaku_color;
        in_background(&self.found, move || {
            let result = erika_dandanplay::send_comment(episode, time, &text, color as u32)
                .map_err(|e| e.message);
            vec![Found::Sent {
                revision,
                request_generation,
                text,
                color,
                result,
            }]
        });
        Ok(())
    }
}
