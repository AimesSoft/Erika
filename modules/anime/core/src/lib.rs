//! Anime membership comes from the available dandanplay or Bangumi calendar,
//! broadcast times from bangumi-data, and display metadata from TMDB. Progress
//! is linked to canonical media in the database. Requests run on native workers
//! or browser Fetch and return through the originating engine's `wake` callback.
//! Calendar caches use the database: persisted on native platforms and shared
//! within the current browser session.

mod catalog;
mod clock;
mod content;
mod dirty;
mod marks;
mod metadata;
mod provider_editor;
mod reviews;
mod schedule;
mod season;
mod shows;
mod sync;
mod timeline;

use bern::CommandError;
use bern::media::MediaSource;
use clock::Clock;
use erika_anime_protocol::anime::{
    self, BackTo, EpisodeFilter, EpisodeSort, NextAction, Score, SeasonSource, Show, State,
    SyncTargets, WatchStatus,
};
use erika_dandanplay::Intro;
use marks::Level;
use schedule::Schedule;
use std::collections::{HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use sync::Intent;

/// The most shows the stage and the rows beside it hold.
const WATCHING: usize = 5;
/// The most entries loaded into the detailed watch history sheet.
const WATCH_HISTORY_LIMIT: usize = 200;
/// Bounded LRU cache of recently opened detail snapshots for instant reopen.
const DETAIL_CACHE_CAPACITY: usize = 2;
/// Delay before cold-start remote season/metadata refresh when SQLite cache is stale.
const COLD_START_REFRESH_DELAY: std::time::Duration = std::time::Duration::from_millis(1800);
/// How old the cached season list gets before cold start schedules a background refresh on Home.
const SEASON_STALE_AFTER: i64 = 6 * 3600;
/// Episodes appended per 16 ms frame beat while hydrating show details so
/// WinUI3 `LazyRowPanel` never synchronously builds up to 16 episode cards in one frame.
const EPISODE_CHUNK_SIZE: usize = 3;
/// Once this many episodes are published (past ~2x viewport width), flush the
/// remainder in one shot because `LazyRowPanel` does not instantiate off-screen items.
const EPISODE_CHUNK_FLUSH_AT: usize = 15;
const EPISODE_CHUNK_INTERVAL: std::time::Duration = std::time::Duration::from_millis(16);
/// Frame-beat delay before hydrating the Beat 2 backdrop wash and detail toolbar.
const DETAIL_WASH_DELAY: std::time::Duration = std::time::Duration::from_millis(16);
/// Frame-beat delay before mounting the expanded weekday's show list after Beat 1.
const CALENDAR_ROWS_DELAY: std::time::Duration = std::time::Duration::from_millis(16);
/// Low-priority delay before flushing deferred Home/Calendar refreshes after closing details.
const BACKGROUND_REFRESH_DELAY: std::time::Duration = std::time::Duration::from_millis(50);

#[derive(Clone)]
struct CachedDetail {
    work_id: String,
    requested_season: String,
    version: u64,
    show: Show,
    seasons: Vec<anime::SeasonChoice>,
    selected_season: String,
    selected_season_title: String,
    episodes: Vec<anime::Episode>,
    next_episode: String,
    next: NextAction,
    my_score: Score,
    can_map: bool,
}

struct OpenedPreloaded {
    accounts: catalog::Accounts,
    detail_cache_version: u64,
    metadata_hint: metadata::OpenedMetadataHint,
    account: sync::OpenedAccountData,
    reviews: reviews::PreloadedReviews,
    sync: sync::OpenedSyncData,
}

struct OpenedData {
    work_id: String,
    show: Show,
    seasons: Vec<anime::SeasonChoice>,
    selected_season: String,
    selected_season_title: String,
    episodes: Vec<anime::Episode>,
    next: String,
    marks: Vec<erika_store::catalog::MediaMark>,
    local_watched_known: HashSet<erika_catalog::MediaId>,
    observed_generation: u64,
    preloaded: Option<OpenedPreloaded>,
}
fn season_cache(source: &SeasonSource) -> &'static str {
    match source {
        SeasonSource::Dandanplay => "anime.calendar.dandanplay.v1",
        SeasonSource::Bangumi => "anime.calendar.bangumi.v1",
    }
}

fn season_fetched_key(source: &SeasonSource) -> &'static str {
    match source {
        SeasonSource::Dandanplay => "anime.calendar.dandanplay.v1.fetched_at",
        SeasonSource::Bangumi => "anime.calendar.bangumi.v1.fetched_at",
    }
}

/// What the requests came back with.
enum Done {
    Season(u64, Result<Vec<Intro>, erika_dandanplay::Error>),
    Metadata(metadata::Finished),
    Schedule(Result<(i64, Vec<schedule::Slot>), String>),
    Reviews(reviews::Finished),
    MappingSearch(provider_editor::SearchFinished),
    Synced(sync::Synced),
    RetryWatches,
    RetryMetadata,
    StartupRefresh,
    Opened {
        generation: u64,
        requested_season: String,
        result: Result<OpenedData, erika_store::catalog::Error>,
    },
    DetailReady {
        generation: u64,
        cached: Box<CachedDetail>,
    },
    SourcePreviewReady {
        generation: u64,
    },
    CalendarRowsReady(u64),
    DetailBodyReady(u64),
    DetailActionsReady(u64),
    DetailFilmReady(u64),
    EpisodeChunk(u64),
    FlushBackgroundRefresh,
}

pub struct AnimeEngine {
    state: State,
    dirty: dirty::DirtyTracker,
    quiet: bool,
    accounts: catalog::Accounts,
    preferred_season_source: SeasonSource,
    links: catalog::Links,
    generation: u64,
    db: erika_store::Db,
    season: Vec<Intro>,
    schedule: Schedule,
    schedule_loading: bool,
    watching: Vec<erika_store::catalog::MediaWatching>,
    watch_history: Vec<erika_store::WatchHistoryEntry>,
    syncs: sync::Syncs,
    inbox: Arc<Mutex<Vec<Done>>>,
    /// Whether the first wake, as the app starts, has come.
    started: bool,
    /// The minute, since 1970, the timeline was laid out at.
    minute: i64,
    /// Precomputed layout bounds for lightweight per-minute `now_at` updates.
    timeline_meta: timeline::TimelineMeta,
    reviews: reviews::Runtime,
    metadata: metadata::Runtime,
    /// Coalesce writes made while draining one batch of worker replies.
    catalog_written: bool,
    /// Cached SQLite calendar projection keyed by dandanplay `source_key`,
    /// invalidated whenever season/metadata/catalog data changes so the
    /// per-minute clock tick does not re-query SQLite for every show.
    calendar_projection: Option<std::collections::HashMap<String, (String, String, String)>>,
    provider_editor: provider_editor::Editor,
    /// Generation counter for in-flight async `open()` SQLite hydration.
    open_generation: u64,
    /// Small LRU cache of recently opened show details (0 SQLite queries on hit).
    detail_cache: VecDeque<CachedDetail>,
    /// Bumped whenever catalog/history/marks/settings mutate.
    detail_cache_version: u64,
    /// Whether file-backed SQLite allows background `open()` hydration.
    async_open: bool,
    /// True while a deferred cold-start refresh is pending.
    startup_refresh_pending: bool,
    /// Complete episode list for the opened show/season while `state.episodes`
    /// is progressively populated across 16 ms frame beats.
    all_episodes: Vec<anime::Episode>,
    /// Remaining episodes queued for subsequent 16 ms frame beats.
    pending_episodes: VecDeque<anime::Episode>,
    /// Generation counter for in-flight progressive episode chunk timers.
    episode_chunk_gen: u64,
    /// Generation counter for in-flight weekday accordion Beat-2 row mounts.
    calendar_day_gen: u64,
    /// Deferred underlying Home/Calendar refreshes accumulated while details cover the window.
    pending_watching_refresh: bool,
    pending_season_refresh: bool,
    pending_calendar_works: Vec<erika_catalog::MediaId>,
    background_refresh_armed: bool,
}

impl Default for AnimeEngine {
    fn default() -> Self {
        let accounts = catalog::Accounts {
            dandanplay: erika_dandanplay::token().is_some(),
            bangumi: erika_dandanplay::reviews::bangumi_signed_in(),
        };
        let db = erika_store::Db::open();
        let preferred_season_source = catalog::saved_season_source(&db);
        let season_source = accounts.season_source(&preferred_season_source);
        let season = cached_season(&db, &season_source);
        let schedule = Schedule::cached(&db).unwrap_or_default();
        Self::new(
            db,
            accounts,
            preferred_season_source,
            season,
            schedule,
            catalog::Links::cached(),
        )
    }
}

impl AnimeEngine {
    fn new(
        db: erika_store::Db,
        accounts: catalog::Accounts,
        preferred_season_source: SeasonSource,
        season: Vec<Intro>,
        schedule: Schedule,
        links: catalog::Links,
    ) -> Self {
        let season_source = accounts.season_source(&preferred_season_source);
        let state = State {
            signed_in: accounts.signed_in(),
            bangumi_signed_in: accounts.bangumi,
            season_source,
            can_choose_season_source: accounts.can_choose(),
            loading: false,
            error: String::new(),
            season_label: String::new(),
            has_stage: false,
            has_airing: false,
            today: bern::date::CalendarDate::new(1970, 1, 1),
            stage: shows::nothing_watched(),
            also: Vec::new(),
            airing: Vec::new(),
            breaks: Vec::new(),
            now_at: 0.0,
            track_width: timeline::FLOOR,
            track_wide: timeline::FLOOR_WIDE,
            now: 0,
            aired_count: 0,
            later_count: 0,
            week: Vec::new(),
            selected_day: 0,
            calendar_rows_ready: true,
            opened_from_schedule: false,
            opened: String::new(),
            hero_id: String::new(),
            view_generation: erika_catalog::MediaId::new().0,
            show: shows::untitled(),
            detail_wash_ready: false,
            detail_body_ready: false,
            detail_actions_ready: false,
            detail_film_ready: false,
            details_loading: false,
            details_failed: false,
            details_error: String::new(),
            seasons: Vec::new(),
            selected_season: String::new(),
            selected_season_title: String::new(),
            episodes: Vec::new(),
            episode_list_open: false,
            episode_filter: EpisodeFilter::All,
            episode_sort: EpisodeSort::Ascending,
            has_seasons: false,
            listed_episodes: Vec::new(),
            has_listed_episodes: false,
            episode_jump_target: String::new(),
            episode_jump_seq: 0,
            episode_jump_error: String::new(),
            first_episode: String::new(),
            last_episode: String::new(),
            next_episode: String::new(),
            next: NextAction::Start,
            back: BackTo::Home,
            comments: Vec::new(),
            comments_loading: false,
            has_comments: false,
            comments_source: String::new(),
            comments_error: String::new(),
            my_score: Score::Unrated,
            can_rate: false,
            fine_scores: accounts.bangumi,
            can_review: false,
            sync_targets: SyncTargets::Local,
            syncing: false,
            sync_note: String::new(),
            status_open: false,
            comments_open: false,
            rating_open: false,
            review_open: false,
            review_loading: false,
            review_saving: false,
            review_text: String::new(),
            review_error: String::new(),
            episode_marking: false,
            hover_glow: false,
            can_map: false,
            mapping_open: false,
            mapping_targets: Vec::new(),
            mapping_target: String::new(),
            mapping_movie: false,
            mapping_episode: false,
            mapping_rows: Vec::new(),
            mapping_error: String::new(),
            mapping_searching: false,
            mapping_has_results: false,
            mapping_results: Vec::new(),
            watch_history_open: false,
            has_watch_history: false,
            watch_history_count: 0,
            watch_history: Vec::new(),
        };
        let dirty = dirty::DirtyTracker::new(&state);
        let mut engine = Self {
            accounts,
            preferred_season_source,
            links,
            generation: 0,
            season,
            schedule,
            schedule_loading: false,
            watching: db.catalog_watching(WATCHING).unwrap_or_default(),
            watch_history: Vec::new(),
            db,
            syncs: sync::Syncs::default(),
            inbox: Arc::default(),
            started: false,
            minute: 0,
            timeline_meta: timeline::TimelineMeta::default(),
            reviews: reviews::Runtime::default(),
            metadata: metadata::Runtime::default(),
            catalog_written: false,
            calendar_projection: None,
            provider_editor: provider_editor::Editor::default(),
            open_generation: 0,
            detail_cache: VecDeque::new(),
            detail_cache_version: 0,
            async_open: !cfg!(any(target_arch = "wasm32", test))
                && bern::storage::data_dir().is_some(),
            startup_refresh_pending: false,
            all_episodes: Vec::new(),
            pending_episodes: VecDeque::new(),
            episode_chunk_gen: 0,
            calendar_day_gen: 0,
            pending_watching_refresh: false,
            pending_season_refresh: false,
            pending_calendar_works: Vec::new(),
            background_refresh_armed: false,
            state,
            dirty,
            quiet: false,
        };
        engine.show_season();
        engine.show_watching();
        // Watch history is loaded lazily when the watch history sheet opens
        // (`show_watch_history(true)` or `history_changed()`).
        engine.dirty = dirty::DirtyTracker::new(&engine.state);
        engine
    }
}

fn cached_season(db: &erika_store::Db, source: &SeasonSource) -> Vec<Intro> {
    db.setting(season_cache(source))
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn keep_season(db: &erika_store::Db, source: &SeasonSource, season: &[Intro]) {
    if let Ok(text) = serde_json::to_string(season) {
        db.set_setting(season_cache(source), Some(&text));
        db.set_setting(
            season_fetched_key(source),
            Some(&erika_store::now().to_string()),
        );
    }
}

/// Dedicated single-worker idle-exiting executor for local SQLite `open()`
/// hydration so 2 ms local reads never queue behind slow remote HTTP fetches.
#[cfg(not(target_arch = "wasm32"))]
fn spawn_local_read(work: impl FnOnce() + Send + 'static) {
    use std::sync::{Condvar, OnceLock};
    struct LocalPool {
        state: Mutex<(VecDeque<Box<dyn FnOnce() + Send>>, bool)>,
        wake: Condvar,
    }
    static LOCAL: OnceLock<LocalPool> = OnceLock::new();
    let pool = LOCAL.get_or_init(|| LocalPool {
        state: Mutex::new((VecDeque::new(), false)),
        wake: Condvar::new(),
    });
    let mut guard = pool
        .state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    guard.0.push_back(Box::new(work));
    if guard.1 {
        pool.wake.notify_one();
        return;
    }
    guard.1 = true;
    drop(guard);
    let spawned = std::thread::Builder::new()
        .name("erika-anime-db".into())
        .stack_size(512 * 1024)
        .spawn(|| loop {
            let task = {
                let mut guard = pool
                    .state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                loop {
                    if let Some(task) = guard.0.pop_front() {
                        break Some(task);
                    }
                    let (next, timeout) = pool
                        .wake
                        .wait_timeout(guard, std::time::Duration::from_secs(15))
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    guard = next;
                    if let Some(task) = guard.0.pop_front() {
                        break Some(task);
                    }
                    if timeout.timed_out() {
                        guard.1 = false;
                        break None;
                    }
                }
            };
            let Some(task) = task else {
                return;
            };
            task();
        });
    if spawned.is_err() {
        let mut guard = pool
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.1 = false;
    }
}

#[cfg(target_arch = "wasm32")]
fn spawn_local_read(work: impl FnOnce() + Send + 'static) {
    work();
}

/// Load a show's full SQLite details on a background worker so `AnimeEngine::open`
/// returns immediately with an in-memory preview and never blocks the UI thread.
fn load_opened_async(
    raw_id: &str,
    calendar_intro: Option<(i64, String)>,
    accounts: catalog::Accounts,
    observed_generation: u64,
    observed_snapshots: Vec<sync::ObservedSnapshot>,
    detail_cache_version: u64,
) -> Result<OpenedData, erika_store::catalog::Error> {
    let db = erika_store::Db::try_open().map_err(|error| {
        erika_store::catalog::Error::invalid(&format!("打开数据库失败：{error}"))
    })?;
    let parsed = erika_catalog::MediaId::parse(raw_id)
        .map_err(|e| erika_store::catalog::Error::invalid(&e.message))?;
    let initial_node = db
        .catalog_node(&parsed)?
        .ok_or_else(|| erika_store::catalog::Error::invalid("作品已不存在"))?;
    let (node, mut selected_season) = if initial_node.kind == erika_catalog::Kind::Season {
        let root = db
            .catalog_node(&initial_node.root)?
            .filter(|n| n.kind.work())
            .ok_or_else(|| erika_store::catalog::Error::invalid("没有这部作品"))?;
        (root, initial_node.id.0)
    } else if initial_node.kind.work() {
        (initial_node, String::new())
    } else {
        return Err(erika_store::catalog::Error::invalid("没有这部作品"));
    };
    let merge_seasons = db.setting("merge_seasons").as_deref() == Some("true");
    let mut show = content::show_header(&db, &node);
    let children = db
        .catalog_children(&node.id)?
        .into_iter()
        .filter(|n| n.kind == erika_catalog::Kind::Season)
        .collect::<Vec<_>>();
    let ddp_ref = calendar_intro
        .as_ref()
        .and_then(|(anime_id, _)| metadata::source_ref(*anime_id));
    let airing = calendar_intro
        .as_ref()
        .and_then(|_| metadata::calendar_season_on_db(&db, ddp_ref.as_ref(), &children))
        .map(|n| n.id.0);
    let mut seasons = children
        .iter()
        .map(|n| anime::SeasonChoice {
            id: n.id.0.clone(),
            title: n.title.clone(),
            number: n.season_number.map_or(-1, i64::from),
        })
        .collect::<Vec<_>>();
    seasons.sort_by_key(|s| s.number);
    if !seasons.iter().any(|s| s.id == selected_season) {
        selected_season = airing
            .clone()
            .or_else(|| {
                seasons
                    .iter()
                    .find(|s| s.number > 0)
                    .or_else(|| seasons.first())
                    .map(|s| s.id.clone())
            })
            .unwrap_or_default();
    }
    let selected_node = children.iter().find(|n| n.id.0 == selected_season);
    let on_airing =
        selected_season.is_empty() || airing.as_deref() == Some(selected_season.as_str());
    let calendar_summary = on_airing
        .then(|| calendar_intro.as_ref().map(|(_, s)| s.as_str()))
        .flatten();
    show.summary = content::summary(
        &db,
        &node,
        if merge_seasons { None } else { selected_node },
        calendar_summary,
    );
    let mut account_rating = show.rating;
    if let Some(selected) = selected_node {
        let season_rating = reviews::cached_rating(&db, &selected.id);
        account_rating = season_rating;
        if season_rating > 0.0 {
            show.rating = season_rating;
        }
        if !merge_seasons {
            if let Some(date) = clock::parse_date(&selected.date) {
                show.premiere = date;
                show.has_premiere = true;
            }
            let (bgm_ja, bgm_cn, bgm_cover) = reviews::cached_season_meta(&db, &selected.id);
            if let Some(poster) = selected.artwork.poster.as_ref() {
                let images = db.catalog_images();
                show.poster = MediaSource::new(images.url(Some(poster), 500));
                show.poster_thumb = MediaSource::new(images.url(Some(poster), 342));
            } else if let Some(cover) = bgm_cover {
                let cover = MediaSource::new(cover);
                show.poster = cover.clone();
                show.poster_thumb = cover;
            }
            if let Some(n) = selected.season_number.filter(|n| *n > 1) {
                if node.original_language.eq_ignore_ascii_case("ja") {
                    if let Some(ja) = bgm_ja {
                        show.title = ja;
                    } else if !show.title.contains(&n.to_string()) {
                        show.title = format!("{} 第{n}期", show.title);
                    }
                } else if let Some(cn) = bgm_cn {
                    show.title = cn;
                } else if !show.title.contains(&n.to_string()) {
                    show.title = format!("{} 第 {n} 季", show.title);
                }
            }
        }
    }
    let selected_season_title = if merge_seasons {
        String::new()
    } else {
        selected_node
            .and_then(|s| s.season_number.filter(|n| *n > 1))
            .map(|n| format!("第 {n} 季"))
            .unwrap_or_default()
    };
    let remote_watched = sync::remote_watched_on_db(
        &db,
        &node,
        &children,
        &selected_season,
        merge_seasons,
        &observed_snapshots,
    );
    let (episodes, next, local_watched_known) = content::film_with_local_known(
        &db,
        &node,
        &selected_season,
        merge_seasons,
        &remote_watched,
    )?;
    if !episodes.is_empty() {
        show.episodes = episodes.len() as i64;
        show.watched = episodes.iter().filter(|e| e.watched).count() as i64;
    }
    let marks = db.catalog_marks(&node.id)?;
    let account_media = selected_node
        .map(|s| s.id.clone())
        .unwrap_or_else(|| node.id.clone());
    let account_local_mark = if account_media == node.id {
        marks.iter().find(|m| m.reference.is_none()).cloned()
    } else {
        db.catalog_marks(&account_media)
            .unwrap_or_default()
            .into_iter()
            .find(|m| m.reference.is_none())
    };
    let regular_seasons = seasons.iter().filter(|s| s.number > 0).count();
    let selected_num = selected_node.and_then(|s| s.season_number);
    let detail_fresh =
        metadata::is_detail_fresh_on_db(&db, &node.id, selected_num, merge_seasons);
    let metadata_hint = metadata::OpenedMetadataHint {
        reference: node.reference.clone(),
        merge_seasons,
        detail_fresh,
    };
    let preloaded_reviews = reviews::preload_opened_reviews(
        &db,
        &node,
        selected_node,
        regular_seasons,
        &account_media,
        accounts.dandanplay,
    );
    let (account, preloaded_sync) = sync::preload_opened_sync(
        &db,
        &children,
        &account_media,
        account_local_mark,
        account_rating,
        merge_seasons,
        accounts,
        &observed_snapshots,
    );
    Ok(OpenedData {
        work_id: node.id.0,
        show,
        seasons,
        selected_season,
        selected_season_title,
        episodes,
        next,
        marks,
        local_watched_known,
        observed_generation,
        preloaded: Some(OpenedPreloaded {
            accounts,
            detail_cache_version,
            metadata_hint,
            account,
            reviews: preloaded_reviews,
            sync: preloaded_sync,
        }),
    })
}

/// Capture the originating engine before spawning. An HTTP completion must not
/// keep a destroyed engine alive or wake whichever engine is currently active.
fn receiver(inbox: &Arc<Mutex<Vec<Done>>>) -> impl FnOnce(Done) + Send + 'static {
    let inbox = Arc::downgrade(inbox);
    let waker = bern::wake::waker();
    move |done| {
        if let Some(inbox) = inbox.upgrade() {
            inbox
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(done);
            if let Some(waker) = waker {
                waker.wake();
            }
        }
    }
}

impl AnimeEngine {
    /// The week and today's timeline, as of now (rebuilding metadata projection).
    fn show_season(&mut self) {
        self.calendar_projection = None;
        self.show_season_inner();
    }

    /// Re-layout the week and today's timeline, reusing the cached metadata
    /// projection when available (used by the per-minute clock tick).
    fn show_season_inner(&mut self) {
        let clock = Clock::now();
        self.minute = clock.unix.div_euclid(60);
        let mut season = season::build(&self.season, &self.schedule, &clock);
        self.project_calendar(&mut season);
        self.timeline_meta = season.timeline.meta;
        let state = &mut self.state;
        state.today = season.today;
        state.season_label = season.label;
        state.week = season.week;
        state.has_airing = !season.timeline.groups.is_empty();
        state.airing = season.timeline.groups;
        state.breaks = season.timeline.breaks;
        state.now_at = season.timeline.now_at;
        state.track_width = season.timeline.width;
        state.track_wide = season.timeline.wide;
        state.now = season.now;
        state.aired_count = season.aired;
        state.later_count = season.later;
    }

    /// The stage and the rows beside it, from what was played last.
    fn show_watching(&mut self) {
        let mut rows = self.watching.iter().map(|w| content::watching(&self.db, w));
        let stage = rows.next();
        self.state.has_stage = stage.is_some();
        self.state.stage = stage.unwrap_or_else(shows::nothing_watched);
        self.state.also = rows.collect();
    }

    /// Refresh the detailed watch history list and summary counters from `recent`.
    fn refresh_watch_history(&mut self) {
        let entries = self.db.watch_history(WATCH_HISTORY_LIMIT);
        let clock = Clock::now();
        self.state.has_watch_history = !entries.is_empty();
        self.state.watch_history_count = entries.len() as i64;
        self.state.watch_history = entries
            .iter()
            .map(|entry| content::watch_history_item(entry, &clock))
            .collect();
        self.watch_history = entries;
    }

    fn season_cache_fresh(&self) -> bool {
        if self.season.is_empty() {
            return false;
        }
        let now = erika_store::now();
        let schedule_fresh = self.schedule.fetched > 0
            && now.saturating_sub(self.schedule.fetched) <= schedule::STALE_AFTER;
        if !schedule_fresh {
            return false;
        }
        match self
            .db
            .setting(season_fetched_key(&self.state.season_source))
            .and_then(|v| v.parse::<i64>().ok())
        {
            Some(fetched) => now.saturating_sub(fetched) <= SEASON_STALE_AFTER,
            None => true,
        }
    }

    /// Ask the available catalogue for the season's list, and bangumi-data for the
    /// times when what is kept of them is old.
    fn refresh(&mut self) {
        self.startup_refresh_pending = false;
        self.generation += 1;
        let generation = self.generation;
        let accounts = self.accounts;
        let source = accounts.season_source(&self.preferred_season_source);
        self.state.can_choose_season_source = accounts.can_choose();
        if self.state.season_source != source {
            let cached = cached_season(&self.db, &source);
            // An account disappearing must not blank the existing calendar
            // while public data refreshes. An explicit choice clears it below.
            if !cached.is_empty() {
                self.season = cached;
            }
            self.state.season_source = source.clone();
            self.show_season();
        }
        let links = self.links.clone();
        self.load_metadata();
        self.state.loading = true;
        self.state.error.clear();
        let deliver = receiver(&self.inbox);
        erika_catalog::client::spawn(async move {
            deliver(Done::Season(
                generation,
                catalog::season(accounts, &source, &links).await,
            ));
        });
        self.refresh_opened();
        if !self.schedule_loading
            && erika_store::now() - self.schedule.fetched > schedule::STALE_AFTER
        {
            self.schedule_loading = true;
            let deliver = receiver(&self.inbox);
            erika_catalog::client::spawn(async move {
                let now = erika_store::now();
                deliver(Done::Schedule(
                    schedule::fetch(now).await.map(|slots| (now, slots)),
                ));
            });
        }
    }

    fn refresh_opened(&mut self) {
        self.refresh_metadata(false);
    }

    fn find_media(&self, id: &str) -> Result<Show, CommandError> {
        if let Some(show) = self.source_preview(id) {
            return Ok(show);
        }
        let node = self
            .db
            .catalog_node(
                &erika_catalog::MediaId::parse(id)
                    .map_err(|e| CommandError::new("unknown_show", e.message))?,
            )
            .map_err(content::command)?
            .filter(|n| n.kind.work())
            .ok_or_else(|| CommandError::new("unknown_show", "没有这部作品"))?;
        content::show(&self.db, &node).map_err(content::command)
    }

    /// Project a show into `self.state.show`, normalizing any legacy full-res
    /// TMDB backdrop URL down to `w780`.
    fn set_opened_show(&mut self, mut show: Show) {
        content::normalize_backdrop_source(&mut show.backdrop);
        self.state.show = show;
    }

    pub(crate) fn defer_or_refresh_watching(&mut self) {
        if !self.state.opened.is_empty() {
            self.pending_watching_refresh = true;
            return;
        }
        self.show_watching();
    }

    pub(crate) fn defer_or_refresh_season(&mut self) {
        if !self.state.opened.is_empty() {
            self.pending_season_refresh = true;
            return;
        }
        self.show_season();
    }

    pub(crate) fn defer_or_refresh_calendar_for_work(&mut self, work_id: &erika_catalog::MediaId) {
        if !self.state.opened.is_empty() {
            if !self.pending_season_refresh && !self.pending_calendar_works.contains(work_id) {
                self.pending_calendar_works.push(work_id.clone());
            }
            return;
        }
        self.refresh_calendar_for_work(work_id);
    }

    fn has_pending_background_refresh(&self) -> bool {
        self.pending_watching_refresh
            || self.pending_season_refresh
            || !self.pending_calendar_works.is_empty()
    }

    fn flush_background_refreshes(&mut self) {
        if !self.state.opened.is_empty() {
            return;
        }
        let refresh_season = std::mem::take(&mut self.pending_season_refresh);
        let calendar_works = std::mem::take(&mut self.pending_calendar_works);
        let refresh_watching = std::mem::take(&mut self.pending_watching_refresh);
        if refresh_season {
            self.show_season();
        } else {
            for work_id in calendar_works {
                self.refresh_calendar_for_work(&work_id);
            }
        }
        if refresh_watching {
            self.show_watching();
        }
    }

    /// Fill the open show with what is known of it now.
    fn show_opened(&mut self) {
        self.state.can_map = false;
        if self.state.opened.is_empty() {
            return;
        }
        if let Some(show) = self.source_preview(&self.state.opened) {
            self.clear_episode_staging();
            self.set_opened_show(show);
            self.state.detail_wash_ready = true;
            self.state.detail_body_ready = true;
            self.state.detail_actions_ready = true;
            self.state.detail_film_ready = true;
            self.state.seasons.clear();
            self.state.selected_season.clear();
            self.state.selected_season_title.clear();
            self.state.episodes.clear();
            self.state.first_episode.clear();
            self.state.last_episode.clear();
            self.state.next_episode.clear();
            self.state.my_score = Score::Unrated;
            self.state.can_rate = false;
            self.state.can_review = false;
            self.rebuild_listed_episodes();
            return;
        }
        let requested_season = self.state.selected_season.clone();
        let result = (|| {
            let node = self
                .db
                .catalog_node(&erika_catalog::MediaId(self.state.opened.clone()))?
                .ok_or_else(|| erika_store::catalog::Error::invalid("作品已不存在"))?;
            let merge_seasons = self.db.setting("merge_seasons").as_deref() == Some("true");
            let mut show = content::show_header(&self.db, &node);
            let children = self
                .db
                .catalog_children(&node.id)?
                .into_iter()
                .filter(|n| n.kind == erika_catalog::Kind::Season)
                .collect::<Vec<_>>();
            // A show on this season's calendar opens on its airing season.
            let airing = self
                .on_calendar(&node.id)
                .then(|| self.calendar_season(&node.id, &children).map(|n| n.id.0))
                .flatten();
            let mut seasons = children
                .iter()
                .map(|n| anime::SeasonChoice {
                    id: n.id.0.clone(),
                    title: n.title.clone(),
                    number: n.season_number.map_or(-1, i64::from),
                })
                .collect::<Vec<_>>();
            seasons.sort_by_key(|s| s.number);
            if !seasons.iter().any(|s| s.id == self.state.selected_season) {
                self.state.selected_season = airing
                    .clone()
                    .or_else(|| {
                        seasons
                            .iter()
                            .find(|s| s.number > 0)
                            .or_else(|| seasons.first())
                            .map(|s| s.id.clone())
                    })
                    .unwrap_or_default();
            }
            let selected_node = children
                .iter()
                .find(|n| n.id.0 == self.state.selected_season);
            let on_airing = self.state.selected_season.is_empty()
                || airing.as_deref() == Some(self.state.selected_season.as_str());
            let calendar_summary = on_airing
                .then(|| self.calendar_intro(&node.id).map(|i| i.summary.as_str()))
                .flatten();
            show.summary = content::summary(
                &self.db,
                &node,
                if merge_seasons { None } else { selected_node },
                calendar_summary,
            );
            if let Some(selected) = selected_node {
                let season_rating = reviews::cached_rating(&self.db, &selected.id);
                if season_rating > 0.0 {
                    show.rating = season_rating;
                }
                if !merge_seasons {
                    if let Some(date) = clock::parse_date(&selected.date) {
                        show.premiere = date;
                        show.has_premiere = true;
                    }
                    let (bgm_ja, bgm_cn, bgm_cover) =
                        reviews::cached_season_meta(&self.db, &selected.id);
                    if let Some(poster) = selected.artwork.poster.as_ref() {
                        let images = self.db.catalog_images();
                        show.poster = MediaSource::new(images.url(Some(poster), 500));
                        show.poster_thumb = MediaSource::new(images.url(Some(poster), 342));
                    } else if let Some(cover) = bgm_cover {
                        let cover = MediaSource::new(cover);
                        show.poster = cover.clone();
                        show.poster_thumb = cover;
                    }
                    if let Some(n) = selected.season_number.filter(|n| *n > 1) {
                        if node.original_language.eq_ignore_ascii_case("ja") {
                            if let Some(ja) = bgm_ja {
                                show.title = ja;
                            } else if !show.title.contains(&n.to_string()) {
                                show.title = format!("{} 第{n}期", show.title);
                            }
                        } else if let Some(cn) = bgm_cn {
                            show.title = cn;
                        } else if !show.title.contains(&n.to_string()) {
                            show.title = format!("{} 第 {n} 季", show.title);
                        }
                    }
                }
            }
            self.state.selected_season_title = if merge_seasons {
                String::new()
            } else {
                selected_node
                    .and_then(|s| s.season_number.filter(|n| *n > 1))
                    .map(|n| format!("第 {n} 季"))
                    .unwrap_or_default()
            };
            self.state.seasons = seasons;
            let remote_watched =
                self.remote_watched_episodes(&node, &self.state.selected_season, merge_seasons);
            let (episodes, next) = content::film(
                &self.db,
                &node,
                &self.state.selected_season,
                merge_seasons,
                &remote_watched,
            )?;
            if !episodes.is_empty() {
                show.episodes = episodes.len() as i64;
                show.watched = episodes.iter().filter(|e| e.watched).count() as i64;
            }
            let marks = self.db.catalog_marks(&node.id)?;
            Ok::<_, erika_store::catalog::Error>((show, episodes, next, marks))
        })();
        match result {
            Ok((show, episodes, next, marks)) => {
                self.apply_opened_data(
                    OpenedData {
                        work_id: self.state.opened.clone(),
                        show,
                        seasons: self.state.seasons.clone(),
                        selected_season: self.state.selected_season.clone(),
                        selected_season_title: self.state.selected_season_title.clone(),
                        episodes,
                        next,
                        marks,
                        local_watched_known: HashSet::new(),
                        observed_generation: self.syncs.observed_generation(),
                        preloaded: None,
                    },
                    &requested_season,
                    false,
                    None,
                );
            }
            Err(error) => {
                self.state.detail_wash_ready = true;
                self.state.detail_body_ready = true;
                self.state.detail_actions_ready = true;
                self.state.detail_film_ready = true;
                self.state.details_loading = false;
                self.state.details_failed = true;
                self.state.details_error = error.message;
                self.rebuild_listed_episodes();
            }
        }
    }

    fn invalidate_detail_cache(&mut self) {
        self.detail_cache_version = self.detail_cache_version.wrapping_add(1);
    }

    fn cache_detail(&mut self, entry: CachedDetail) {
        self.detail_cache.retain(|existing| {
            !(existing.work_id == entry.work_id
                && existing.requested_season == entry.requested_season)
        });
        self.detail_cache.push_front(entry);
        while self.detail_cache.len() > DETAIL_CACHE_CAPACITY {
            self.detail_cache.pop_back();
        }
    }

    fn find_cached_detail(&mut self, work_id: &str, requested_season: &str) -> Option<CachedDetail> {
        let version = self.detail_cache_version;
        let idx = self.detail_cache.iter().position(|e| {
            e.version == version
                && e.work_id == work_id
                && (e.requested_season == requested_season
                    || (requested_season.is_empty() && e.requested_season.is_empty()))
        })?;
        let entry = self.detail_cache.remove(idx)?;
        self.detail_cache.push_front(entry.clone());
        Some(entry)
    }

    fn clear_episode_staging(&mut self) {
        self.episode_chunk_gen = self.episode_chunk_gen.wrapping_add(1);
        self.pending_episodes.clear();
        self.pending_episodes.shrink_to_fit();
        self.all_episodes.clear();
        self.all_episodes.shrink_to_fit();
    }

    fn stage_episodes(&mut self, episodes: Vec<anime::Episode>, progressive: bool) {
        self.episode_chunk_gen = self.episode_chunk_gen.wrapping_add(1);
        self.pending_episodes.clear();
        self.all_episodes = episodes.clone();
        if progressive && self.async_open && !self.state.episode_list_open {
            if !self.state.detail_body_ready {
                // Beat 2 publishes the backdrop wash + toolbar while deferring
                // metadata body to Beat 3 (+32 ms), actions to Beat 4 (+48 ms),
                // and the film strip to Beat 5 (+64 ms).
                self.state.episodes.clear();
                self.pending_episodes = VecDeque::from(episodes);
                let open_gen = self.open_generation;
                let deliver = receiver(&self.inbox);
                erika_catalog::client::spawn_after(EPISODE_CHUNK_INTERVAL, async move {
                    deliver(Done::DetailBodyReady(open_gen));
                });
            } else if !self.state.detail_actions_ready {
                self.state.episodes.clear();
                self.pending_episodes = VecDeque::from(episodes);
                let open_gen = self.open_generation;
                let deliver = receiver(&self.inbox);
                erika_catalog::client::spawn_after(EPISODE_CHUNK_INTERVAL, async move {
                    deliver(Done::DetailActionsReady(open_gen));
                });
            } else if !self.state.detail_film_ready {
                self.state.episodes.clear();
                self.pending_episodes = VecDeque::from(episodes);
                let open_gen = self.open_generation;
                let deliver = receiver(&self.inbox);
                erika_catalog::client::spawn_after(EPISODE_CHUNK_INTERVAL, async move {
                    deliver(Done::DetailFilmReady(open_gen));
                });
            } else if !episodes.is_empty() {
                self.state.episodes.clear();
                self.pending_episodes = VecDeque::from(episodes);
                let generation = self.episode_chunk_gen;
                let deliver = receiver(&self.inbox);
                erika_catalog::client::spawn_after(EPISODE_CHUNK_INTERVAL, async move {
                    deliver(Done::EpisodeChunk(generation));
                });
            } else {
                self.state.episodes = episodes;
            }
        } else {
            self.state.detail_wash_ready = true;
            self.state.detail_body_ready = true;
            self.state.detail_actions_ready = true;
            self.state.detail_film_ready = true;
            self.state.episodes = episodes;
        }
    }

    fn take_calendar_rows_ready(&mut self, generation: u64) {
        if generation != self.calendar_day_gen {
            return;
        }
        self.state.calendar_rows_ready = true;
    }

    fn take_detail_body_ready(&mut self, generation: u64) {
        if generation != self.open_generation || self.state.opened.is_empty() {
            return;
        }
        self.state.detail_body_ready = true;
        if !self.state.detail_actions_ready {
            let open_gen = self.open_generation;
            let deliver = receiver(&self.inbox);
            erika_catalog::client::spawn_after(EPISODE_CHUNK_INTERVAL, async move {
                deliver(Done::DetailActionsReady(open_gen));
            });
        } else if !self.state.detail_film_ready {
            let open_gen = self.open_generation;
            let deliver = receiver(&self.inbox);
            erika_catalog::client::spawn_after(EPISODE_CHUNK_INTERVAL, async move {
                deliver(Done::DetailFilmReady(open_gen));
            });
        } else if !self.pending_episodes.is_empty() {
            let chunk_gen = self.episode_chunk_gen;
            let deliver = receiver(&self.inbox);
            erika_catalog::client::spawn_after(EPISODE_CHUNK_INTERVAL, async move {
                deliver(Done::EpisodeChunk(chunk_gen));
            });
        }
    }

    fn take_detail_actions_ready(&mut self, generation: u64) {
        if generation != self.open_generation || self.state.opened.is_empty() {
            return;
        }
        self.state.detail_actions_ready = true;
        if !self.state.detail_film_ready {
            let open_gen = self.open_generation;
            let deliver = receiver(&self.inbox);
            erika_catalog::client::spawn_after(EPISODE_CHUNK_INTERVAL, async move {
                deliver(Done::DetailFilmReady(open_gen));
            });
        } else if !self.pending_episodes.is_empty() {
            let chunk_gen = self.episode_chunk_gen;
            let deliver = receiver(&self.inbox);
            erika_catalog::client::spawn_after(EPISODE_CHUNK_INTERVAL, async move {
                deliver(Done::EpisodeChunk(chunk_gen));
            });
        }
    }

    fn take_detail_film_ready(&mut self, generation: u64) {
        if generation != self.open_generation || self.state.opened.is_empty() {
            return;
        }
        self.state.detail_film_ready = true;
        if !self.pending_episodes.is_empty() {
            let chunk_gen = self.episode_chunk_gen;
            let deliver = receiver(&self.inbox);
            erika_catalog::client::spawn_after(EPISODE_CHUNK_INTERVAL, async move {
                deliver(Done::EpisodeChunk(chunk_gen));
            });
        }
    }

    fn take_episode_chunk(&mut self, generation: u64) {
        if generation != self.episode_chunk_gen
            || self.state.opened.is_empty()
            || self.pending_episodes.is_empty()
        {
            return;
        }
        if self.state.episodes.len() >= EPISODE_CHUNK_FLUSH_AT {
            self.state.episodes.extend(self.pending_episodes.drain(..));
            self.pending_episodes.shrink_to_fit();
        } else {
            let take = EPISODE_CHUNK_SIZE.min(self.pending_episodes.len());
            for _ in 0..take {
                if let Some(ep) = self.pending_episodes.pop_front() {
                    self.state.episodes.push(ep);
                }
            }
            if !self.pending_episodes.is_empty() {
                let next_gen = self.episode_chunk_gen;
                let deliver = receiver(&self.inbox);
                erika_catalog::client::spawn_after(EPISODE_CHUNK_INTERVAL, async move {
                    deliver(Done::EpisodeChunk(next_gen));
                });
            } else {
                self.pending_episodes.shrink_to_fit();
            }
        }
        if self.state.episode_list_open {
            self.rebuild_listed_episodes();
        }
    }

    fn flush_pending_episodes(&mut self) {
        self.state.detail_wash_ready = true;
        self.state.detail_body_ready = true;
        self.state.detail_actions_ready = true;
        self.state.detail_film_ready = true;
        if !self.pending_episodes.is_empty() {
            self.episode_chunk_gen = self.episode_chunk_gen.wrapping_add(1);
            self.state.episodes.extend(self.pending_episodes.drain(..));
            self.pending_episodes.shrink_to_fit();
        }
    }

    fn apply_cached_detail(&mut self, entry: CachedDetail) {
        self.state.detail_wash_ready = true;
        self.state.can_map = entry.can_map;
        self.state.my_score = entry.my_score;
        self.state.next = entry.next;
        self.state.next_episode = entry.next_episode;
        self.state.first_episode = entry
            .episodes
            .first()
            .map(|e| e.id.clone())
            .unwrap_or_default();
        self.state.last_episode = entry
            .episodes
            .last()
            .map(|e| e.id.clone())
            .unwrap_or_default();
        self.state.seasons = entry.seasons;
        self.state.selected_season = entry.selected_season;
        self.state.selected_season_title = entry.selected_season_title;
        self.stage_episodes(entry.episodes, true);
        self.set_opened_show(entry.show);
        self.state.details_loading = false;
        self.state.details_failed = false;
        self.state.details_error.clear();
        self.rebuild_listed_episodes();
        self.show_account_marks();
    }

    fn apply_opened_data(
        &mut self,
        data: OpenedData,
        requested_season: &str,
        progressive: bool,
        preloaded_account: Option<&sync::OpenedAccountData>,
    ) {
        self.state.opened = data.work_id.clone();
        self.state.detail_wash_ready = true;
        self.state.can_map = true;
        let my_score = data
            .marks
            .iter()
            .filter(|m| m.reference.is_none())
            .max_by_key(|m| m.updated_at)
            .map_or(Score::Unrated, |m| marks::score(m.rating.unwrap_or(0)));
        let next_action = if data
            .episodes
            .iter()
            .any(|e| e.id == data.next && !e.watched && e.progress > 0.)
        {
            NextAction::Resume
        } else {
            NextAction::Start
        };
        let entry = CachedDetail {
            work_id: data.work_id,
            requested_season: requested_season.to_string(),
            version: self.detail_cache_version,
            show: data.show.clone(),
            seasons: data.seasons.clone(),
            selected_season: data.selected_season.clone(),
            selected_season_title: data.selected_season_title.clone(),
            episodes: data.episodes.clone(),
            next_episode: data.next.clone(),
            next: next_action.clone(),
            my_score: my_score.clone(),
            can_map: true,
        };
        self.cache_detail(entry);
        self.state.my_score = my_score;
        self.state.next = next_action;
        self.state.next_episode = data.next;
        self.state.first_episode = data
            .episodes
            .first()
            .map(|e| e.id.clone())
            .unwrap_or_default();
        self.state.last_episode = data
            .episodes
            .last()
            .map(|e| e.id.clone())
            .unwrap_or_default();
        self.state.seasons = data.seasons;
        self.state.selected_season = data.selected_season;
        self.state.selected_season_title = data.selected_season_title;
        self.stage_episodes(data.episodes, progressive);
        self.set_opened_show(data.show);
        self.state.details_loading = false;
        self.state.details_failed = false;
        self.state.details_error.clear();
        self.rebuild_listed_episodes();
        if let Some(account) = preloaded_account {
            self.show_account_marks_preloaded(account);
        } else {
            self.show_account_marks();
        }
    }

    /// Build a zero-SQLite first-frame `Show` from in-memory calendar, timeline,
    /// or watching rows so `open()` publishes immediately.
    fn in_memory_preview(&self, work_id: &str, hero_id: &str) -> Option<Show> {
        if let Some(show) = self.source_preview(work_id).or_else(|| self.source_preview(hero_id)) {
            return Some(show);
        }
        for day in &self.state.week {
            if let Some(s) = day
                .shows
                .iter()
                .find(|s| s.id == work_id || s.id == hero_id)
            {
                let mut show = shows::untitled();
                show.id = work_id.to_string();
                show.title = s.title.clone();
                show.poster = s.poster.clone();
                show.poster_thumb = s.poster.clone();
                if let Some(intro) = self
                    .calendar_intro(&erika_catalog::MediaId(work_id.to_string()))
                    .or_else(|| self.source_intro(hero_id))
                {
                    show.summary = intro.summary.trim().into();
                }
                return Some(show);
            }
        }
        for group in &self.state.airing {
            if let Some(s) = group
                .shows
                .iter()
                .find(|s| s.id == work_id || s.id == hero_id)
            {
                let mut show = shows::untitled();
                show.id = work_id.to_string();
                show.title = s.title.clone();
                show.poster = s.poster.clone();
                show.poster_thumb = s.poster.clone();
                return Some(show);
            }
        }
        if let Some(w) = self.watching.iter().find(|w| w.work.id.0 == work_id) {
            let mut show = shows::untitled();
            show.id = work_id.to_string();
            show.title = w.work.title.clone();
            show.summary = w.work.overview.clone();
            return Some(show);
        }
        None
    }

    fn rebuild_listed_episodes(&mut self) {
        self.state.has_seasons = self.state.seasons.len() > 1;
        if self.async_open && !self.state.episode_list_open {
            if !self.state.listed_episodes.is_empty() {
                self.state.listed_episodes.clear();
                self.state.listed_episodes.shrink_to_fit();
            }
            self.state.has_listed_episodes = false;
            return;
        }
        let source = if !self.all_episodes.is_empty() {
            &self.all_episodes
        } else {
            &self.state.episodes
        };
        let mut items: Vec<anime::Episode> = source
            .iter()
            .filter(|e| match self.state.episode_filter {
                EpisodeFilter::All => true,
                EpisodeFilter::Available => !matches!(e.note, anime::EpisodeNote::Missing),
                EpisodeFilter::Unwatched => !e.watched,
                EpisodeFilter::Watched => e.watched,
            })
            .cloned()
            .collect();
        if self.state.episode_sort == EpisodeSort::Descending {
            items.reverse();
        }
        self.state.has_listed_episodes = !items.is_empty();
        self.state.listed_episodes = items;
    }

    /// Re-evaluate the open show's display summary once a Bangumi summary arrives.
    pub(crate) fn refresh_opened_summary(&mut self) {
        let Ok(Some(node)) = self
            .db
            .catalog_node(&erika_catalog::MediaId(self.state.opened.clone()))
        else {
            return;
        };
        let merge_seasons = self.db.setting("merge_seasons").as_deref() == Some("true");
        let children = self
            .db
            .catalog_children(&node.id)
            .unwrap_or_default()
            .into_iter()
            .filter(|n| n.kind == erika_catalog::Kind::Season)
            .collect::<Vec<_>>();
        let airing = self
            .on_calendar(&node.id)
            .then(|| self.calendar_season(&node.id, &children).map(|n| n.id.0))
            .flatten();
        let selected_node = children
            .iter()
            .find(|n| n.id.0 == self.state.selected_season);
        let on_airing = self.state.selected_season.is_empty()
            || airing.as_deref() == Some(self.state.selected_season.as_str());
        let calendar_summary = on_airing
            .then(|| self.calendar_intro(&node.id).map(|i| i.summary.as_str()))
            .flatten();
        self.state.show.summary = content::summary(
            &self.db,
            &node,
            if merge_seasons { None } else { selected_node },
            calendar_summary,
        );
    }

    /// An account signed in or out: what the details offer changes, and
    /// what was kept while it was out goes to it now.
    fn accounts_changed(&mut self, _signed_in: bool) {
        self.reviews.reset_bridge();
        self.sync_all_again();
        self.show_opened();
    }

    fn take_done(&mut self) -> bool {
        let done: Vec<Done> = std::mem::take(
            &mut *self
                .inbox
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        );
        if done.is_empty() {
            return false;
        }
        for done in done {
            match done {
                Done::Metadata(result) => self.take_metadata(result),
                Done::Season(generation, _) if generation != self.generation => {
                    continue;
                }
                Done::Season(_, Ok(season)) => {
                    self.state.loading = false;
                    let animes: Vec<erika_store::Anime> = season
                        .iter()
                        .map(|intro| erika_store::Anime {
                            dandanplay_id: intro.anime_id,
                            title: intro.anime_title.clone(),
                            image: intro.image_url.clone(),
                        })
                        .collect();
                    self.db.remember_animes(&animes);
                    keep_season(&self.db, &self.state.season_source, &season);
                    self.season = season;
                    self.load_metadata();
                    self.show_season();
                }
                Done::Season(_, Err(error)) => {
                    self.state.loading = false;
                    self.state.error = error.message;
                }
                Done::Schedule(result) => {
                    self.schedule_loading = false;
                    match result {
                        Ok((fetched, slots)) => {
                            schedule::keep(&self.db, fetched, &slots);
                            self.schedule = Schedule::new(fetched, slots);
                            self.show_season();
                        }
                        Err(error) => eprintln!("erika: bangumi-data: {error}"),
                    }
                }
                Done::Reviews(result) => self.take_reviews(result),
                Done::MappingSearch(result) => self.take_mapping_search(result),
                Done::Synced(synced) => {
                    self.invalidate_detail_cache();
                    self.take_synced(synced);
                }
                Done::RetryWatches => self.resume_watch_retry(),
                Done::RetryMetadata => self.resume_metadata_retry(),
                Done::StartupRefresh => {
                    if self.startup_refresh_pending {
                        self.startup_refresh_pending = false;
                        self.refresh();
                    }
                }
                Done::Opened {
                    generation,
                    requested_season,
                    result,
                } => {
                    if generation != self.open_generation || self.state.opened.is_empty() {
                        continue;
                    }
                    match result {
                        Ok(mut data) => {
                            let observations_fresh =
                                self.syncs.observed_generation() == data.observed_generation;
                            if !observations_fresh
                                && self.syncs.has_observed()
                                && let Ok(Some(node)) = self
                                    .db
                                    .catalog_node(&erika_catalog::MediaId(data.work_id.clone()))
                            {
                                let merge_seasons =
                                    self.db.setting("merge_seasons").as_deref() == Some("true");
                                let remote_watched = self.remote_watched_episodes(
                                    &node,
                                    &data.selected_season,
                                    merge_seasons,
                                );
                                if !remote_watched.is_empty() {
                                    let mut any_remote = false;
                                    for ep in &mut data.episodes {
                                        let media = erika_catalog::MediaId(ep.id.clone());
                                        if !ep.watched
                                            && remote_watched.contains(&media)
                                            && !data.local_watched_known.contains(&media)
                                        {
                                            ep.watched = true;
                                            ep.caption = content::episode_caption(&ep.note, true);
                                            ep.progress = 1.;
                                            any_remote = true;
                                        }
                                    }
                                    if any_remote {
                                        data.show.watched =
                                            data.episodes.iter().filter(|e| e.watched).count()
                                                as i64;
                                        let next = data
                                            .episodes
                                            .iter()
                                            .find(|e| !e.watched && e.progress > 0.)
                                            .or_else(|| data.episodes.iter().find(|e| !e.watched))
                                            .or_else(|| data.episodes.first())
                                            .map(|e| e.id.clone())
                                            .unwrap_or_default();
                                        for ep in &mut data.episodes {
                                            ep.next = ep.id == next;
                                        }
                                        data.next = next;
                                    }
                                }
                            }
                            let preloaded = data.preloaded.take().filter(|p| {
                                p.accounts == self.accounts && observations_fresh
                            });
                            self.apply_opened_data(
                                data,
                                &requested_season,
                                true,
                                preloaded.as_ref().map(|p| &p.account),
                            );
                            if let Some(preloaded) = preloaded {
                                self.refresh_metadata_with_hint(false, Some(preloaded.metadata_hint));
                                self.load_reviews_preloaded(preloaded.reviews);
                                self.sync_opened_preloaded(
                                    preloaded.sync,
                                    &preloaded.account.media,
                                    preloaded.detail_cache_version,
                                );
                            } else {
                                self.refresh_opened();
                                self.load_reviews();
                                self.sync_opened();
                            }
                        }
                        Err(error) => {
                            self.state.detail_wash_ready = true;
                            self.state.detail_body_ready = true;
                            self.state.detail_actions_ready = true;
                            self.state.detail_film_ready = true;
                            self.state.details_loading = false;
                            self.state.details_failed = true;
                            self.state.details_error = error.message;
                            self.rebuild_listed_episodes();
                        }
                    }
                }
                Done::DetailReady { generation, cached } => {
                    if generation != self.open_generation || self.state.opened.is_empty() {
                        continue;
                    }
                    self.apply_cached_detail(*cached);
                    self.refresh_opened();
                    self.load_reviews();
                    self.sync_opened();
                }
                Done::SourcePreviewReady { generation } => {
                    if generation != self.open_generation || self.state.opened.is_empty() {
                        continue;
                    }
                    self.show_opened();
                    self.refresh_opened();
                    self.load_reviews();
                    self.sync_opened();
                }
                Done::CalendarRowsReady(generation) => self.take_calendar_rows_ready(generation),
                Done::DetailBodyReady(generation) => self.take_detail_body_ready(generation),
                Done::DetailActionsReady(generation) => self.take_detail_actions_ready(generation),
                Done::DetailFilmReady(generation) => self.take_detail_film_ready(generation),
                Done::EpisodeChunk(generation) => self.take_episode_chunk(generation),
                Done::FlushBackgroundRefresh => {
                    self.background_refresh_armed = false;
                    if self.has_pending_background_refresh() {
                        self.flush_background_refreshes();
                    }
                    if self.state.opened.is_empty() {
                        self.db.shrink_memory();
                    }
                }
            }
        }
        // Coalesce catalog_changed while a metadata batch is still in flight
        // so the home page and library do not re-query SQLite after every
        // single show finishes fetching.
        if self.catalog_written && self.metadata.is_idle() {
            self.catalog_written = false;
            self.invalidate_detail_cache();
            self.db.shrink_memory();
            anime::emit::catalog_changed();
        }
        true
    }

    fn watching_of(&self, id: &str) -> Option<&erika_store::catalog::MediaWatching> {
        self.watching.iter().find(|w| w.work.id.0 == id)
    }

    /// Ask the shell to play what is being watched of show `id`, from the
    /// home page's stage when `from_stage`.
    fn play_watching(&self, watching: &erika_store::catalog::MediaWatching, from_stage: bool) {
        anime::emit::play_media(
            watching
                .episode
                .as_ref()
                .map(|e| e.id.0.clone())
                .unwrap_or_default(),
            MediaSource::new(watching.file.url.clone()),
            watching.file.position,
            from_stage,
        );
    }
}

impl anime::Commands for AnimeEngine {
    fn open(&mut self, id: String) -> Result<(), CommandError> {
        self.open_generation = self.open_generation.wrapping_add(1);
        let hero_id = id.clone();
        if self.async_open {
            let resolved = self.resolved_source_cached(&id).map(|m| m.0).unwrap_or(id);
            let is_source_preview = self.source_preview(&resolved).is_some();
            if !is_source_preview && erika_catalog::MediaId::parse(&resolved).is_err() {
                return Err(CommandError::new("unknown_show", "没有这部作品"));
            }
            self.state.opened_from_schedule = false;
            self.state.back = BackTo::Home;
            self.state.opened = resolved.clone();
            self.state.hero_id = hero_id.clone();
            self.state.detail_wash_ready = false;
            self.state.detail_body_ready = false;
            self.state.detail_actions_ready = false;
            self.state.detail_film_ready = false;
            self.clear_episode_staging();
            self.state.episodes.clear();
            self.state.selected_season.clear();
            self.state.seasons.clear();
            self.state.sync_note.clear();
            self.state.status_open = false;
            self.state.comments_open = false;
            self.state.rating_open = false;
            self.state.review_open = false;
            self.close_provider_editor();
            self.state.episode_list_open = false;
            self.state.watch_history_open = false;
            self.state.episode_filter = EpisodeFilter::All;
            self.state.episode_sort = EpisodeSort::Ascending;
            self.state.episode_jump_target.clear();
            self.state.episode_jump_error.clear();
            self.state.review_text.clear();
            self.state.review_error.clear();
            self.syncs.change_view(&mut self.state);
            self.state.review_loading = false;
            self.state.review_saving = false;
            let generation = self.open_generation;
            if is_source_preview {
                if let Some(preview) = self.source_preview(&resolved) {
                    self.set_opened_show(preview);
                } else {
                    let mut preview = shows::untitled();
                    preview.id = resolved.clone();
                    self.set_opened_show(preview);
                }
                self.state.can_map = false;
                self.state.details_loading = false;
                self.state.details_failed = false;
                self.state.details_error.clear();
                self.rebuild_listed_episodes();
                let deliver = receiver(&self.inbox);
                erika_catalog::client::spawn_after(DETAIL_WASH_DELAY, async move {
                    deliver(Done::SourcePreviewReady { generation });
                });
                return Ok(());
            }
            if let Some(cached) = self.find_cached_detail(&resolved, "") {
                // Even on LRU cache hit, publish a lightweight Beat 1 shell
                // first (solid canvas, poster hero flight, title only) and
                // hydrate the toolbar + backdrop wash on Beat 2 (16 ms later).
                let mut preview = shows::untitled();
                preview.id = cached.show.id.clone();
                preview.title = cached.show.title.clone();
                preview.poster = cached.show.poster.clone();
                preview.poster_thumb = cached.show.poster_thumb.clone();
                preview.summary = cached.show.summary.clone();
                preview.movie = cached.show.movie;
                preview.premiere = cached.show.premiere;
                preview.has_premiere = cached.show.has_premiere;
                self.set_opened_show(preview);
                self.state.selected_season_title = cached.selected_season_title.clone();
                self.state.can_map = false;
                self.state.details_loading = false;
                self.state.details_failed = false;
                self.state.details_error.clear();
                self.rebuild_listed_episodes();
                let deliver = receiver(&self.inbox);
                erika_catalog::client::spawn_after(DETAIL_WASH_DELAY, async move {
                    deliver(Done::DetailReady {
                        generation,
                        cached: Box::new(cached),
                    });
                });
                return Ok(());
            }
            if let Some(preview) = self.in_memory_preview(&resolved, &hero_id) {
                self.set_opened_show(preview);
            } else {
                let mut preview = shows::untitled();
                preview.id = resolved.clone();
                self.set_opened_show(preview);
            }
            self.state.can_map = false;
            self.state.details_loading = true;
            self.state.details_failed = false;
            self.state.details_error.clear();
            self.rebuild_listed_episodes();
            let work_media = erika_catalog::MediaId(resolved.clone());
            let calendar_intro = self.calendar_intro(&work_media).map(|i| {
                (
                    i.anime_id,
                    i.summary.clone(),
                )
            });
            let accounts = self.accounts;
            let observed_generation = self.syncs.observed_generation();
            let observed_snapshots = self.snapshot_observed();
            let detail_cache_version = self.detail_cache_version;
            let deliver = receiver(&self.inbox);
            spawn_local_read(move || {
                let result = load_opened_async(
                    &resolved,
                    calendar_intro,
                    accounts,
                    observed_generation,
                    observed_snapshots,
                    detail_cache_version,
                );
                deliver(Done::Opened {
                    generation,
                    requested_season: String::new(),
                    result,
                });
            });
            return Ok(());
        }
        self.restore_metadata();
        let id = self.resolved_source(&id).map(|id| id.0).unwrap_or(id);
        let (work_id, initial_season) = if let Ok(parsed) = erika_catalog::MediaId::parse(&id)
            && let Ok(Some(node)) = self.db.catalog_node(&parsed)
            && node.kind == erika_catalog::Kind::Season
        {
            (node.root.0, node.id.0)
        } else {
            (id, String::new())
        };
        self.find_media(&work_id)?;
        self.state.opened_from_schedule = false;
        self.state.back = BackTo::Home;
        self.state.opened = work_id;
        self.state.hero_id = hero_id;
        self.state.detail_wash_ready = true;
        self.state.detail_body_ready = true;
        self.state.detail_actions_ready = true;
        self.state.detail_film_ready = true;
        self.clear_episode_staging();
        self.state.episodes = Vec::new();
        self.state.selected_season = initial_season;
        self.state.seasons.clear();
        self.state.sync_note.clear();
        self.state.status_open = false;
        self.state.comments_open = false;
        self.state.rating_open = false;
        self.state.review_open = false;
        self.close_provider_editor();
        self.state.episode_list_open = false;
        self.state.watch_history_open = false;
        self.state.episode_filter = EpisodeFilter::All;
        self.state.episode_sort = EpisodeSort::Ascending;
        self.state.episode_jump_target.clear();
        self.state.episode_jump_error.clear();
        self.state.review_text.clear();
        self.state.review_error.clear();
        self.syncs.change_view(&mut self.state);
        self.state.review_loading = false;
        self.state.review_saving = false;
        self.show_opened();
        self.refresh_opened();
        self.load_reviews();
        self.sync_opened();
        Ok(())
    }

    fn select_day(&mut self, day: i64) -> Result<(), CommandError> {
        if !(0..7).contains(&day) {
            return Err(CommandError::new(
                "unknown_day",
                format!("no broadcast day {day}"),
            ));
        }
        if self.state.selected_day == day {
            return Ok(());
        }
        self.state.selected_day = day;
        if self.async_open {
            self.calendar_day_gen = self.calendar_day_gen.wrapping_add(1);
            let generation = self.calendar_day_gen;
            self.state.calendar_rows_ready = false;
            let deliver = receiver(&self.inbox);
            erika_catalog::client::spawn_after(CALENDAR_ROWS_DELAY, async move {
                deliver(Done::CalendarRowsReady(generation));
            });
        } else {
            self.state.calendar_rows_ready = true;
        }
        Ok(())
    }

    fn open_scheduled(&mut self, id: String) -> Result<(), CommandError> {
        self.open(id)?;
        self.state.opened_from_schedule = true;
        self.state.back = BackTo::Schedule;
        Ok(())
    }

    fn open_from_library(&mut self, id: String) -> Result<(), CommandError> {
        self.open(id)?;
        self.state.back = BackTo::Library;
        Ok(())
    }

    fn close(&mut self) -> Result<(), CommandError> {
        self.open_generation = self.open_generation.wrapping_add(1);
        self.clear_episode_staging();
        self.state.opened.clear();
        self.state.detail_wash_ready = false;
        self.state.detail_body_ready = false;
        self.state.detail_actions_ready = false;
        self.state.detail_film_ready = false;
        self.state.show = shows::untitled();
        self.state.episodes.clear();
        self.state.episodes.shrink_to_fit();
        self.state.listed_episodes.clear();
        self.state.listed_episodes.shrink_to_fit();
        self.state.has_listed_episodes = false;
        self.state.seasons.clear();
        self.state.seasons.shrink_to_fit();
        self.state.has_seasons = false;
        self.state.selected_season.clear();
        self.state.selected_season_title.clear();
        self.state.comments.clear();
        self.state.comments.shrink_to_fit();
        self.state.details_loading = false;
        self.state.details_failed = false;
        self.state.details_error.clear();
        self.metadata.cancel_opened();
        self.syncs.change_view(&mut self.state);
        self.state.review_loading = false;
        self.state.review_saving = false;
        self.state.status_open = false;
        self.state.comments_open = false;
        self.state.rating_open = false;
        self.state.review_open = false;
        self.close_provider_editor();
        self.state.episode_list_open = false;
        self.state.watch_history_open = false;
        self.state.episode_jump_error.clear();
        self.reviews.cancel();
        if self.async_open {
            if !self.background_refresh_armed {
                self.background_refresh_armed = true;
                let deliver = receiver(&self.inbox);
                erika_catalog::client::spawn_after(BACKGROUND_REFRESH_DELAY, async move {
                    deliver(Done::FlushBackgroundRefresh);
                });
            }
        } else {
            if self.has_pending_background_refresh() {
                self.flush_background_refreshes();
            }
            self.db.shrink_memory();
        }
        Ok(())
    }

    fn open_from_search(&mut self, id: String) -> Result<(), CommandError> {
        self.open(id)?;
        self.state.back = BackTo::Search;
        Ok(())
    }

    fn continue_from_search(&mut self, id: String) -> Result<(), CommandError> {
        match self.watching_of(&id).cloned() {
            Some(watching) => {
                self.play_watching(&watching, false);
                Ok(())
            }
            None => self.open_from_search(id),
        }
    }

    fn stage(&mut self, id: String) -> Result<(), CommandError> {
        let index = self
            .watching
            .iter()
            .skip(1)
            .position(|watching| watching.work.id.0 == id)
            .ok_or_else(|| {
                CommandError::new("unknown_show", format!("show {id} is not beside the stage"))
            })?;
        self.watching.swap(0, index + 1);
        self.show_watching();
        Ok(())
    }

    fn resume(&mut self, id: String) -> Result<(), CommandError> {
        let watching = self.watching_of(&id).cloned().ok_or_else(|| {
            CommandError::new("unknown_show", format!("show {id} is not being watched"))
        })?;
        self.play_watching(&watching, true);
        Ok(())
    }

    fn show_watch_history(&mut self, open: bool) -> Result<(), CommandError> {
        self.state.watch_history_open = open;
        if open {
            self.refresh_watch_history();
        }
        Ok(())
    }

    fn play_history(&mut self, url: String) -> Result<(), CommandError> {
        self.state.watch_history_open = false;
        let entry = self
            .watch_history
            .iter()
            .find(|e| e.url == url)
            .cloned()
            .or_else(|| {
                self.refresh_watch_history();
                self.watch_history.iter().find(|e| e.url == url).cloned()
            })
            .ok_or_else(|| CommandError::new("no_such_history", "没有这条观看记录"))?;
        if let Some(episode_id) = entry.episode_id {
            anime::emit::play_media(
                episode_id.0,
                MediaSource::new(entry.url),
                entry.position,
                false,
            );
        } else {
            anime::emit::play_history(MediaSource::new(entry.url), entry.title, entry.position);
        }
        Ok(())
    }

    fn open_from_history(&mut self, work_id: String) -> Result<(), CommandError> {
        self.state.watch_history_open = false;
        self.open(work_id)
    }

    fn remove_watching(&mut self, id: String) -> Result<(), CommandError> {
        self.invalidate_detail_cache();
        let work_id = erika_catalog::MediaId::parse(&id)
            .map_err(|_| CommandError::new("unknown_show", format!("unknown show {id}")))?;
        self.db.remove_recent_for_work(work_id);
        self.watching = self
            .db
            .catalog_watching(WATCHING)
            .map_err(content::command)?;
        self.show_watching();
        self.refresh_watch_history();
        anime::emit::history_removed();
        Ok(())
    }

    fn remove_history(&mut self, url: String) -> Result<(), CommandError> {
        self.invalidate_detail_cache();
        self.db.remove_recent(&url);
        self.watching = self
            .db
            .catalog_watching(WATCHING)
            .map_err(content::command)?;
        self.show_watching();
        self.refresh_watch_history();
        anime::emit::history_removed();
        Ok(())
    }

    fn set_status(&mut self, status: WatchStatus) -> Result<(), CommandError> {
        self.invalidate_detail_cache();
        self.state.status_open = false;
        if let Some(level) = Level::of_status(&status) {
            self.sync_intent(Intent::Status(level))?;
        }
        Ok(())
    }

    fn rate(&mut self, score: i64) -> Result<(), CommandError> {
        self.invalidate_detail_cache();
        self.sync_intent(Intent::Rate(score))
    }

    fn pick_score(&mut self, score: Score) -> Result<(), CommandError> {
        self.rate(marks::points(&score))?;
        self.state.rating_open = false;
        Ok(())
    }

    fn show_status(&mut self, open: bool) -> Result<(), CommandError> {
        let showing = open && !self.state.opened.is_empty();
        if showing {
            self.state.comments_open = false;
            self.state.review_open = false;
            self.state.mapping_open = false;
        }
        self.state.status_open = showing;
        Ok(())
    }

    fn show_comments(&mut self, open: bool) -> Result<(), CommandError> {
        let showing = open && !self.state.opened.is_empty();
        if showing {
            self.state.status_open = false;
            self.state.review_open = false;
            self.state.mapping_open = false;
        }
        self.state.comments_open = showing;
        Ok(())
    }

    fn show_rating(&mut self, open: bool) -> Result<(), CommandError> {
        self.state.rating_open = open && !self.state.opened.is_empty();
        Ok(())
    }

    fn show_review(&mut self, open: bool) -> Result<(), CommandError> {
        self.syncs.change_review();
        self.state.review_error.clear();
        self.state.review_open = open && !self.state.opened.is_empty();
        self.state.review_loading = false;
        self.state.review_saving = false;
        if self.state.review_open {
            self.state.status_open = false;
            self.state.comments_open = false;
            self.state.mapping_open = false;
            self.state.review_loading = true;
            if let Err(error) = self.sync_intent(Intent::ReadReview) {
                self.state.review_loading = false;
                self.state.review_error = error.message;
            }
        }
        Ok(())
    }

    fn submit_review(&mut self, text: String) -> Result<(), CommandError> {
        if !self.accounts.bangumi {
            return Err(CommandError::new(
                "bangumi_required",
                "请先登录 Bangumi 账号",
            ));
        }
        let text = text.trim().to_string();
        self.state.review_text = text.clone();
        let length = text.chars().count();
        if length > sync::REVIEW_LIMIT {
            self.state.review_error = format!(
                "Bangumi 的评价最多 {} 字，现在是 {length} 字",
                sync::REVIEW_LIMIT
            );
            return Ok(());
        }
        self.syncs.change_review();
        self.state.review_error.clear();
        self.state.review_loading = false;
        self.state.review_saving = true;
        if let Err(error) = self.sync_intent(Intent::Review(text)) {
            self.state.review_saving = false;
            self.state.review_error = error.message.clone();
            return Err(error);
        }
        Ok(())
    }

    fn mark_episode(&mut self, id: String, watched: bool) -> Result<(), CommandError> {
        if !self.all_episodes.iter().any(|e| e.id == id)
            && !self.state.episodes.iter().any(|e| e.id == id)
        {
            return Err(CommandError::new("unknown_episode", "没有这条影片或分集"));
        }
        let media = erika_catalog::MediaId(id);
        let previous = self.db.catalog_watched(&media).map_err(content::command)?;
        self.db
            .catalog_set_watched(&erika_catalog::Watched {
                media,
                watched,
                manual: true,
                updated_at: erika_store::now(),
                revision: previous.map_or(0, |w| w.revision),
            })
            .map_err(content::command)?;
        anime::emit::catalog_changed();
        self.invalidate_detail_cache();
        self.sync_played();
        self.show_opened();
        Ok(())
    }

    /// For the plugin system: a plugin that offers marking single episodes
    /// on the film turns their buttons on here, and off when it is turned
    /// off. The buttons call `mark_episode`.
    fn set_episode_marking(&mut self, enabled: bool) -> Result<(), CommandError> {
        self.state.episode_marking = enabled;
        self.dirty.sync(&self.state);
        Ok(())
    }

    fn set_hover_glow(&mut self, enabled: bool) -> Result<(), CommandError> {
        self.state.hover_glow = enabled;
        self.dirty.sync(&self.state);
        Ok(())
    }

    fn show_mappings(&mut self, open: bool) -> Result<(), CommandError> {
        if !open {
            self.close_provider_editor();
            return Ok(());
        }
        self.state.status_open = false;
        self.state.comments_open = false;
        self.state.review_open = false;
        let result = self.open_provider_editor();
        self.mapping_result(result)
    }

    fn select_mapping_target(&mut self, id: String) -> Result<(), CommandError> {
        let result = self.select_provider_target(&id);
        self.mapping_result(result)
    }

    fn save_provider_mapping(
        &mut self,
        provider: anime::MappingProvider,
        kind: anime::MappingKind,
        relation: anime::MappingRelation,
        reference: String,
    ) -> Result<(), CommandError> {
        let result = self.save_mapping(provider, kind, relation, &reference);
        self.mapping_result(result)
    }

    fn remove_provider_mapping(&mut self, row: String) -> Result<(), CommandError> {
        let result = self.remove_mapping(&row);
        self.mapping_result(result)
    }

    fn confirm_provider_mapping(&mut self, row: String) -> Result<(), CommandError> {
        let result = self.confirm_mapping(&row);
        self.mapping_result(result)
    }

    fn submit_provider_mapping(
        &mut self,
        provider: anime::MappingProvider,
        kind: anime::MappingKind,
        relation: anime::MappingRelation,
        input: String,
    ) -> Result<(), CommandError> {
        let result = self.submit_mapping(provider, kind, relation, &input);
        self.mapping_result(result)
    }

    fn pick_provider_mapping(&mut self, subject_id: String) -> Result<(), CommandError> {
        let result = self.pick_mapping_candidate(&subject_id);
        self.mapping_result(result)
    }

    fn sync_marks(&mut self) -> Result<(), CommandError> {
        self.sync_intent(Intent::Read)?;
        if let Ok(media) = self.account_media() {
            self.sync_stored_marks(Some(&media));
        }
        self.retry_watches();
        Ok(())
    }

    fn select_season(&mut self, id: String) -> Result<(), CommandError> {
        let Some(season_num) = self
            .state
            .seasons
            .iter()
            .find(|s| s.id == id)
            .map(|s| s.number)
        else {
            return Err(CommandError::new("unknown_season", "没有这一季"));
        };
        let merge_seasons = self.db.setting("merge_seasons").as_deref() == Some("true");
        if merge_seasons {
            self.flush_pending_episodes();
            self.state.selected_season = id;
            if let Some(target) = self
                .state
                .episodes
                .iter()
                .find(|e| e.season == season_num)
                .map(|e| e.id.clone())
            {
                self.state.episode_jump_target = target;
                self.state.episode_jump_seq += 1;
            }
            return Ok(());
        }
        self.syncs.change_view(&mut self.state);
        self.state.review_open = false;
        self.close_provider_editor();
        self.state.rating_open = false;
        self.state.review_loading = false;
        self.state.review_saving = false;
        self.state.review_text.clear();
        if self.state.back == BackTo::Library {
            self.state.hero_id = id.clone();
        }
        self.state.selected_season = id;
        self.show_opened();
        self.refresh_opened();
        self.load_reviews();
        self.sync_opened();
        Ok(())
    }

    fn play_episode(&mut self, id: String) -> Result<(), CommandError> {
        if !self.all_episodes.iter().any(|e| e.id == id)
            && !self.state.episodes.iter().any(|e| e.id == id)
        {
            return Err(CommandError::new("unknown_episode", "没有这条影片或分集"));
        }
        let file = content::file(&self.db, &erika_catalog::MediaId(id.clone()))
            .map_err(content::command)?;
        let Some(file) = file else {
            return Err(CommandError::new("no_file", "没有可播放的文件"));
        };
        let position = file.position();
        anime::emit::play_media(
            if file.span.is_some() {
                id
            } else {
                String::new()
            },
            MediaSource::new(file.file.url),
            position,
            false,
        );
        Ok(())
    }

    fn show_episode_list(&mut self, open: bool) -> Result<(), CommandError> {
        if open {
            self.flush_pending_episodes();
            self.state.status_open = false;
            self.state.comments_open = false;
            self.state.review_open = false;
            self.state.mapping_open = false;
        }
        self.state.episode_list_open = open;
        self.state.episode_jump_error.clear();
        self.rebuild_listed_episodes();
        Ok(())
    }

    fn set_episode_filter(&mut self, filter: EpisodeFilter) -> Result<(), CommandError> {
        self.state.episode_filter = filter;
        self.state.episode_jump_error.clear();
        self.rebuild_listed_episodes();
        Ok(())
    }

    fn set_episode_sort(&mut self, sort: EpisodeSort) -> Result<(), CommandError> {
        self.state.episode_sort = sort;
        self.rebuild_listed_episodes();
        Ok(())
    }

    fn jump_to_episode(&mut self, input: String) -> Result<(), CommandError> {
        self.flush_pending_episodes();
        let trimmed = input.trim();
        if trimmed.is_empty() {
            self.state.episode_jump_error.clear();
            return Ok(());
        }
        let Some((season_hint, target_number)) = parse_episode_jump(trimmed) else {
            self.state.episode_jump_error = "请输入正整数集数".into();
            return Ok(());
        };
        let merge_seasons = self.db.setting("merge_seasons").as_deref() == Some("true");
        if !merge_seasons
            && let Some(season_num) = season_hint
            && let Some(choice) = self.state.seasons.iter().find(|s| s.number == season_num)
            && choice.id != self.state.selected_season
        {
            let target_season = choice.id.clone();
            let _ = self.select_season(target_season);
        }
        let found = if merge_seasons {
            if let Some(season_num) = season_hint {
                self.state
                    .episodes
                    .iter()
                    .find(|e| e.season == season_num && e.number == target_number)
                    .map(|e| e.id.clone())
            } else {
                let idx = usize::try_from(target_number).ok();
                idx.filter(|i| *i >= 1 && *i <= self.state.episodes.len())
                    .map(|i| self.state.episodes[i - 1].id.clone())
                    .or_else(|| {
                        self.state
                            .episodes
                            .iter()
                            .find(|e| e.number == target_number)
                            .map(|e| e.id.clone())
                    })
            }
        } else {
            self.state
                .episodes
                .iter()
                .find(|e| e.number == target_number)
                .map(|e| e.id.clone())
        };
        let Some(found) = found else {
            self.state.episode_jump_error = format!("没有第 {target_number} 话");
            return Ok(());
        };
        self.state.episode_jump_error.clear();
        if !self.state.listed_episodes.iter().any(|e| e.id == found) {
            self.state.episode_filter = EpisodeFilter::All;
            self.rebuild_listed_episodes();
        }
        self.state.episode_jump_target = found;
        self.state.episode_jump_seq += 1;
        Ok(())
    }

    fn play_listed_episode(&mut self, id: String) -> Result<(), CommandError> {
        if !self.all_episodes.iter().any(|e| e.id == id)
            && !self.state.episodes.iter().any(|e| e.id == id)
        {
            return Err(CommandError::new("unknown_episode", "没有这条影片或分集"));
        }
        let has_file = content::file(&self.db, &erika_catalog::MediaId(id.clone()))
            .map_err(content::command)?
            .is_some();
        self.state.episode_list_open = false;
        if has_file {
            self.play_episode(id)
        } else {
            self.state.episode_jump_target = id;
            self.state.episode_jump_seq += 1;
            Ok(())
        }
    }

    fn account_changed(&mut self, signed_in: bool) -> Result<(), CommandError> {
        self.accounts.dandanplay = signed_in;
        self.state.signed_in = self.accounts.signed_in();
        self.refresh();
        self.load_reviews();
        self.accounts_changed(signed_in);
        self.dirty.sync(&self.state);
        Ok(())
    }

    fn bangumi_account_changed(&mut self, signed_in: bool) -> Result<(), CommandError> {
        self.accounts.bangumi = signed_in;
        self.state.signed_in = self.accounts.signed_in();
        self.state.bangumi_signed_in = self.accounts.bangumi;
        self.refresh();
        self.load_reviews();
        self.accounts_changed(signed_in);
        self.dirty.sync(&self.state);
        Ok(())
    }

    fn set_season_source(&mut self, source: SeasonSource) -> Result<(), CommandError> {
        if !self.accounts.can_choose() {
            return Err(CommandError::new(
                "accounts_required",
                "请先登录弹弹play和 Bangumi 账号",
            ));
        }
        if self.preferred_season_source != source {
            catalog::save_season_source(&self.db, &source);
            self.season = cached_season(&self.db, &source);
            self.state.season_source = source.clone();
            self.show_season();
            self.preferred_season_source = source;
            self.refresh();
        }
        Ok(())
    }

    fn refresh_comments(&mut self) -> Result<(), CommandError> {
        if !self.state.comments_loading {
            self.reviews.reset_bridge();
            self.load_reviews();
        }
        Ok(())
    }

    fn refresh_details(&mut self) -> Result<(), CommandError> {
        if !self.state.details_loading {
            self.refresh_metadata(true);
        }
        Ok(())
    }

    fn prefetch(&mut self, id: String) -> Result<(), CommandError> {
        self.prefetch_metadata(&id);
        Ok(())
    }

    fn visit_calendar(&mut self) -> Result<(), CommandError> {
        if self.startup_refresh_pending {
            self.startup_refresh_pending = false;
            self.refresh();
        }
        Ok(())
    }

    fn history_changed(&mut self) -> Result<(), CommandError> {
        self.invalidate_detail_cache();
        self.watching = self
            .db
            .catalog_watching(WATCHING)
            .map_err(content::command)?;
        self.show_watching();
        self.refresh_watch_history();
        self.show_opened();
        self.sync_played();
        self.dirty.sync(&self.state);
        Ok(())
    }

    /// Advance "now" once the minute has turned, only rebuilding the 7-day
    /// calendar and timeline groups when the broadcast day turns or a show's
    /// airing moment / edge-space layout actually changes.
    fn tick(&mut self) -> Result<(), CommandError> {
        let clock = Clock::now();
        let minute = clock.unix.div_euclid(60);
        if minute == self.minute {
            return Ok(());
        }
        let (today, now_hour) = clock.today();
        if today == self.state.today
            && let Some(now_at) = timeline::now_position(
                &self.state.airing,
                self.state.track_width,
                &self.timeline_meta,
                now_hour,
            )
        {
            self.minute = minute;
            self.state.now = clock.seconds();
            self.state.now_at = now_at;
            return Ok(());
        }
        self.show_season_inner();
        Ok(())
    }
}

impl anime::Engine for AnimeEngine {
    fn state(&self) -> &State {
        &self.state
    }

    fn take_dirty_fields(&mut self) -> Option<Vec<usize>> {
        Some(self.dirty.take(&self.state))
    }

    fn quiet(&self) -> bool {
        self.quiet
    }

    /// Requests come back; as the app starts, show cached season immediately
    /// and avoid spinning up remote HTTP/TLS workers on Home while the local
    /// season and broadcast-schedule caches are still fresh.
    fn wake(&mut self) {
        let had_done = self.take_done();
        let mut started_now = false;
        if !self.started {
            self.started = true;
            started_now = true;
            if !self.season.is_empty() && self.metadata.network_enabled() && !cfg!(test) {
                self.startup_refresh_pending = true;
                if !self.season_cache_fresh() {
                    let deliver = receiver(&self.inbox);
                    erika_catalog::client::spawn_after(COLD_START_REFRESH_DELAY, async move {
                        deliver(Done::StartupRefresh);
                    });
                }
            } else {
                self.refresh();
            }
            if self.accounts.signed_in() {
                self.sync_all_again();
            }
        }
        self.quiet = !had_done && !started_now;
        if !self.quiet {
            self.dirty.sync(&self.state);
        }
    }
}

/// Parse `"12"`, `"E12"`, `"S01E12"`, or `"第12集"` into `(season_hint, episode_number)`.
fn parse_episode_jump(input: &str) -> Option<(Option<i64>, i64)> {
    let groups: Vec<i64> = input
        .split(|c: char| !c.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .map(|part| part.parse::<i64>().ok())
        .collect::<Option<Vec<_>>>()?;
    match groups.as_slice() {
        [episode] if *episode > 0 => Some((None, *episode)),
        [season, episode] if *season >= 0 && *episode > 0 => Some((Some(*season), *episode)),
        _ => None,
    }
}

impl anime::Queries for AnimeEngine {
    fn search(&self, text: String, answer: bern::prelude::Answer<anime::SearchResults>) {
        self.search_media(text, answer);
    }
}

#[cfg(test)]
mod tests;
