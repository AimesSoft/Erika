use super::*;
use anime::Commands;
use erika_catalog::{BindingItem, Decision, FileBinding, Kind, MediaId, Watched, tmdb};
use erika_store::catalog::MediaMark;
use serde_json::json;

pub(super) fn engine() -> AnimeEngine {
    let mut engine = AnimeEngine::new(
        erika_store::Db::in_memory(),
        catalog::Accounts::default(),
        SeasonSource::Dandanplay,
        Vec::new(),
        Schedule::default(),
        catalog::Links::default(),
    );
    // Page tests never contact the production metadata service.
    engine.metadata.network_disabled = true;
    engine.metadata.client =
        Some(erika_catalog::Client::new("http://127.0.0.1:1/", "zh-CN").unwrap());
    engine.show_season();
    engine
}

fn intro(id: i64, title: &str) -> Intro {
    serde_json::from_value(json!({"animeId":id,"animeTitle":title,"imageUrl":"https://old.invalid/cover.jpg","airDay":3,"rating":8.5})).unwrap()
}

pub(super) fn series(engine: &AnimeEngine, count: u32) -> (tmdb::Work, tmdb::Season, tmdb::Season) {
    let work = tmdb::parse_work(Kind::Tv, 42, &json!({
        "id":42,"name":"旅途","overview":"TMDB 简介","first_air_date":"2023-09-29",
        "poster_path":"/poster.jpg","backdrop_path":"/backdrop.jpg",
        "seasons":[{"id":100,"season_number":0,"name":"特别篇"},{"id":101,"season_number":1,"name":"第一季"}]
    })).unwrap();
    let special = tmdb::parse_season(
        &work,
        0,
        &json!({
            "id":100,"name":"特别篇","season_number":0,
            "episodes":[{"id":1000,"name":"旅途之前","season_number":0,"episode_number":1}]
        }),
    )
    .unwrap();
    let regular = tmdb::parse_season(&work, 1, &json!({
        "id":101,"name":"第一季","season_number":1,
        "episodes":(1..=count).map(|n|json!({"id":2000+n,"name":format!("旅途 {n}"),"season_number":1,"episode_number":n})).collect::<Vec<_>>()
    })).unwrap();
    let mut nodes = vec![
        work.node.clone(),
        special.node.clone(),
        regular.node.clone(),
    ];
    nodes.extend(special.episodes.clone());
    nodes.extend(regular.episodes.clone());
    engine.db.catalog_save_nodes(&nodes).unwrap();
    (work, special, regular)
}

fn bind(
    engine: &AnimeEngine,
    url: &str,
    items: Vec<BindingItem>,
    position: f64,
    duration: f64,
) -> i64 {
    let file = engine
        .db
        .opened(
            url,
            Some(&erika_store::Fingerprint {
                md5: url.into(),
                size: 1,
            }),
        )
        .unwrap();
    engine
        .db
        .catalog_apply(
            &[],
            &[],
            &[FileBinding {
                file,
                decision: Decision::Manual,
                items,
                evidence: "test".into(),
                revision: 0,
            }],
            &[],
        )
        .unwrap();
    engine.db.save_progress(file, position, duration);
    engine.db.remember(url, "文件名", None, position, duration);
    file
}

fn item(media: &MediaId, start: Option<f64>, end: Option<f64>) -> BindingItem {
    BindingItem {
        media: media.clone(),
        start_seconds: start,
        end_seconds: end,
    }
}

fn watched(engine: &AnimeEngine, id: &MediaId, value: bool) {
    let previous = engine.db.catalog_watched(id).unwrap();
    engine
        .db
        .catalog_set_watched(&Watched {
            media: id.clone(),
            watched: value,
            manual: true,
            updated_at: erika_store::now(),
            revision: previous.map_or(0, |v| v.revision),
        })
        .unwrap();
}

#[test]
fn public_calendar_opens_without_an_account_or_provider_artwork() {
    let mut engine = engine();
    assert_eq!(engine.open("99".into()).unwrap_err().code, "unknown_show");
    assert_eq!(engine.select_day(7).unwrap_err().code, "unknown_day");
    engine.season = vec![intro(17675, "旅途")];
    engine.show_season();
    let source = metadata::source_key(17675);
    engine.open_scheduled(source.clone()).unwrap();
    assert_eq!(engine.state.opened, source);
    assert!(engine.db.catalog_export().unwrap().nodes.is_empty());
    assert_eq!(engine.state.back, BackTo::Schedule);
    assert_eq!(engine.state.show.title, "旅途");
    assert!(engine.state.show.poster.url.is_empty());
    assert!(engine.state.show.summary.is_empty());
    assert_eq!(engine.state.show.rating, 0.0);
    assert!(!engine.state.show.has_premiere);
    assert!(engine.state.episodes.is_empty());
    engine.close().unwrap();
    assert!(engine.state.opened.is_empty());
}

#[test]
fn files_progress_and_watched_state_use_canonical_episodes() {
    let mut engine = engine();
    let (work, _, regular) = series(&engine, 12);
    for (index, position) in [1440., 1440., 600.].into_iter().enumerate() {
        let episode = &regular.episodes[index];
        bind(
            &engine,
            &format!("file:///v/{index}.mkv"),
            vec![item(&episode.id, None, None)],
            position,
            1440.,
        );
        if index < 2 {
            watched(&engine, &episode.id, true);
        }
    }
    engine.history_changed().unwrap();
    assert!(engine.state.has_stage);
    assert_eq!(engine.state.stage.id, work.node.id.0);
    assert_eq!(engine.state.stage.episode, 3);
    assert_eq!(engine.state.stage.chapter, "S01E03");
    assert_eq!(engine.state.stage.left, 14);
    engine.open(work.node.id.0.clone()).unwrap();
    assert_eq!(engine.state.show.watched, 2);
    assert_eq!(engine.state.next_episode, regular.episodes[2].id.0);
    assert_eq!(engine.state.next, NextAction::Resume);
    assert_eq!(
        engine.state.episodes[2].note,
        anime::EpisodeNote::Left { minutes: 14 }
    );
    assert_eq!(
        engine.state.episodes[0].note,
        anime::EpisodeNote::Length { minutes: 24 }
    );
    assert_eq!(engine.state.episodes[5].note, anime::EpisodeNote::Missing);
    assert_eq!(engine.state.first_episode, regular.episodes[0].id.0);
    assert_eq!(engine.state.last_episode, regular.episodes[11].id.0);
    assert_eq!(engine.state.show.summary, "TMDB 简介");
    assert_eq!(
        engine.state.show.premiere,
        bern::date::CalendarDate::new(2023, 9, 29)
    );
    assert!(engine.state.show.has_premiere);
    assert!(
        engine
            .state
            .show
            .poster
            .url
            .starts_with(erika_catalog::artwork::TMDB_IMAGE_PROXY_BASE)
            || engine
                .state
                .show
                .poster
                .url
                .starts_with("https://image.tmdb.org/")
    );
    assert_eq!(
        engine.resume(MediaId::new().0).unwrap_err().code,
        "unknown_show"
    );
}

#[test]
fn s00_and_s01_same_numbers_never_select_or_mark_each_other() {
    let mut engine = engine();
    let (work, special, regular) = series(&engine, 2);
    bind(
        &engine,
        "file:///v/special.mkv",
        vec![item(&special.episodes[0].id, None, None)],
        0.,
        0.,
    );
    engine.open(work.node.id.0).unwrap();
    assert_eq!(engine.state.selected_season, regular.node.id.0);
    assert_eq!(engine.state.episodes[0].number, 1);
    assert_eq!(
        engine
            .play_episode(special.episodes[0].id.0.clone())
            .unwrap_err()
            .code,
        "unknown_episode"
    );
    engine
        .mark_episode(regular.episodes[0].id.0.clone(), true)
        .unwrap();
    engine.select_season(special.node.id.0.clone()).unwrap();
    assert_eq!(engine.state.episodes.len(), 1);
    assert_eq!(engine.state.episodes[0].numeral, "S00E01");
    assert!(!engine.state.episodes[0].watched);
    assert_eq!(engine.state.first_episode, special.episodes[0].id.0);
    assert_eq!(engine.state.last_episode, special.episodes[0].id.0);
    engine
        .play_episode(special.episodes[0].id.0.clone())
        .unwrap();
    assert_eq!(
        engine
            .mark_episode(regular.episodes[0].id.0.clone(), false)
            .unwrap_err()
            .code,
        "unknown_episode"
    );
    assert_eq!(
        engine.select_season(MediaId::new().0).unwrap_err().code,
        "unknown_season"
    );
}

#[test]
fn movies_have_a_playable_identity_without_a_fabricated_episode() {
    let mut engine = engine();
    let movie = tmdb::parse_work(
        Kind::Movie,
        42,
        &json!({"id":42,"title":"电影","overview":"电影简介"}),
    )
    .unwrap();
    engine.db.catalog_save_nodes(&[movie.node.clone()]).unwrap();
    bind(
        &engine,
        "file:///v/movie.mkv",
        vec![item(&movie.node.id, None, None)],
        120.,
        7200.,
    );
    engine.history_changed().unwrap();
    assert_eq!(engine.state.stage.id, movie.node.id.0);
    assert!(engine.state.stage.chapter.is_empty());
    engine.open(movie.node.id.0.clone()).unwrap();
    assert!(engine.state.show.movie);
    assert!(!engine.state.show.has_premiere);
    assert!(engine.state.seasons.is_empty());
    assert_eq!(engine.state.episodes.len(), 1);
    assert_eq!(engine.state.episodes[0].id, movie.node.id.0);
    assert!(engine.state.episodes[0].numeral.is_empty());
    engine.play_episode(movie.node.id.0.clone()).unwrap();
    engine.mark_episode(movie.node.id.0, true).unwrap();
    assert!(engine.state.episodes[0].watched);
}

#[test]
fn a_collection_without_complete_chapters_is_available_as_file_resume() {
    let mut engine = engine();
    let (work, _, regular) = series(&engine, 2);
    bind(
        &engine,
        "file:///v/collection.mkv",
        vec![
            item(&regular.episodes[0].id, Some(0.), None),
            item(&regular.episodes[1].id, None, None),
        ],
        90.,
        200.,
    );
    engine.history_changed().unwrap();
    assert!(engine.state.stage.chapter.is_empty());
    assert_eq!(engine.state.stage.progress, 0.45);
    engine.open(work.node.id.0).unwrap();
    for cell in &engine.state.episodes {
        assert_eq!(cell.note, anime::EpisodeNote::Collection);
        assert_eq!(cell.progress, 0.);
        assert!(!cell.watched);
        let file = content::file(&engine.db, &MediaId(cell.id.clone()))
            .unwrap()
            .unwrap();
        assert!(file.span.is_none());
        assert_eq!(file.position(), 90.);
    }
    engine
        .play_episode(regular.episodes[1].id.0.clone())
        .unwrap();
}

#[test]
fn complete_chapters_and_versions_keep_absolute_file_timestamps() {
    let engine = engine();
    let (_, _, regular) = series(&engine, 2);
    bind(
        &engine,
        "file:///v/precise.mkv",
        vec![
            item(&regular.episodes[0].id, Some(0.), Some(50.)),
            item(&regular.episodes[1].id, Some(60.), Some(120.)),
        ],
        40.,
        120.,
    );
    // A more recently played but unaddressable collection must not displace
    // the version in which this episode has an exact chapter.
    bind(
        &engine,
        "file:///v/unknown.mkv",
        vec![
            item(&regular.episodes[0].id, None, None),
            item(&regular.episodes[1].id, None, None),
        ],
        100.,
        200.,
    );
    let first = content::file(&engine.db, &regular.episodes[0].id)
        .unwrap()
        .unwrap();
    let second = content::file(&engine.db, &regular.episodes[1].id)
        .unwrap()
        .unwrap();
    assert_eq!(first.file.url, "file:///v/precise.mkv");
    assert_eq!(first.position(), 40.);
    assert_eq!(second.position(), 60.);
    engine.db.save_progress(second.file.file, 80., 0.);
    assert_eq!(
        content::file(&engine.db, &regular.episodes[1].id)
            .unwrap()
            .unwrap()
            .position(),
        80.
    );
    engine.db.save_progress(second.file.file, 120., 120.);
    assert_eq!(
        content::file(&engine.db, &regular.episodes[1].id)
            .unwrap()
            .unwrap()
            .position(),
        60.
    );
}

#[test]
fn explicitly_unwatched_is_not_inferred_back_from_a_finished_file() {
    let mut engine = engine();
    let (work, _, regular) = series(&engine, 2);
    bind(
        &engine,
        "file:///v/finished.mkv",
        vec![item(&regular.episodes[0].id, None, None)],
        1440.,
        1440.,
    );
    watched(&engine, &regular.episodes[0].id, true);
    engine.open(work.node.id.0).unwrap();
    engine
        .mark_episode(regular.episodes[0].id.0.clone(), false)
        .unwrap();
    engine.history_changed().unwrap();
    assert!(!engine.state.episodes[0].watched);
    assert_eq!(engine.state.show.watched, 0);
    assert!(
        !engine
            .db
            .catalog_watched(&regular.episodes[0].id)
            .unwrap()
            .unwrap()
            .watched
    );
    assert_eq!(
        engine
            .mark_episode(MediaId::new().0, true)
            .unwrap_err()
            .code,
        "unknown_episode"
    );
    assert!(!engine.state.episode_marking);
    engine.set_episode_marking(true).unwrap();
    assert!(engine.state.episode_marking);
}

#[test]
fn search_results_are_kept_in_the_engine_database_and_do_not_replace_details() {
    let mut engine = engine();
    let (work, _, _) = series(&engine, 2);
    let mut summary = work.node.clone();
    summary.overview = "搜索摘要".into();
    summary.artwork = Default::default();
    let movie = tmdb::parse_work(
        Kind::Movie,
        42,
        &json!({"id":42,"title":"搜索到的电影","overview":"电影简介"}),
    )
    .unwrap();
    let results = engine
        .keep_search_results(vec![summary.clone(), summary, movie.node.clone()])
        .unwrap();
    assert_eq!(results.shows.len(), 2);
    assert_eq!(results.shows[0].summary, "TMDB 简介");
    assert!(!results.shows[0].poster.url.is_empty());
    assert_ne!(results.shows[0].id, results.shows[1].id);
    engine.open_from_search(movie.node.id.0).unwrap();
    assert_eq!(engine.state.show.title, "搜索到的电影");
    assert_eq!(engine.state.show.summary, "电影简介");
    assert_eq!(engine.state.back, BackTo::Search);
}

#[test]
fn marks_written_by_another_engine_show_after_history_changed() {
    let mut engine = engine();
    let (work, _, regular) = series(&engine, 2);
    engine.open(work.node.id.0.clone()).unwrap();
    assert_eq!(engine.state.show.status, WatchStatus::Unmarked);
    engine
        .db
        .catalog_set_mark(&MediaMark {
            media: regular.node.id.clone(),
            reference: None,
            status: Some("watched".into()),
            rating: Some(7),
            review: None,
            revision: 0,
            updated_at: erika_store::now(),
        })
        .unwrap();
    engine.history_changed().unwrap();
    assert_eq!(engine.state.show.status, WatchStatus::Watched);
    assert_eq!(engine.state.my_score, Score::Seven);
    // An explicit lower status is intentional, not an invitation to union it
    // back with a stale account response or a file that once reached EOF.
    engine
        .db
        .catalog_set_mark(&MediaMark {
            media: regular.node.id,
            reference: None,
            status: Some("want".into()),
            rating: Some(7),
            review: None,
            revision: 1,
            updated_at: erika_store::now() + 1,
        })
        .unwrap();
    engine.history_changed().unwrap();
    assert_eq!(engine.state.show.status, WatchStatus::Want);
}

#[test]
fn late_source_and_detail_responses_do_not_replace_the_selected_account() {
    let mut engine = engine();
    engine.generation = 2;
    engine.season = vec![intro(2, "当前来源")];
    engine.state.loading = true;
    engine
        .inbox
        .lock()
        .unwrap()
        .push(Done::Season(1, Ok(vec![intro(1, "旧来源")])));
    engine.take_done();
    assert_eq!(engine.season[0].anime_title, "当前来源");
    assert!(engine.state.loading);
}

#[test]
fn calendars_and_broadcasts_use_the_store_without_filesystem_caches() {
    let mut engine = engine();
    let rows = vec![intro(7, "公共新番")];
    keep_season(&engine.db, &SeasonSource::Dandanplay, &rows);
    assert_eq!(
        cached_season(&engine.db, &SeasonSource::Dandanplay)[0].anime_title,
        "公共新番"
    );
    assert!(cached_season(&engine.db, &SeasonSource::Bangumi).is_empty());
    let slots = vec![schedule::Slot {
        titles: vec!["公共新番".into()],
        first: 42,
        period: 604800,
    }];
    engine.schedule_loading = true;
    engine
        .inbox
        .lock()
        .unwrap()
        .push(Done::Schedule(Ok((100, slots.clone()))));
    engine.take_done();
    assert!(!engine.schedule_loading);
    let cached = Schedule::cached(&engine.db).unwrap();
    assert_eq!(cached.fetched, 100);
    assert_eq!(cached.find("公共新番", None), slots.first());
    engine.schedule_loading = true;
    engine
        .inbox
        .lock()
        .unwrap()
        .push(Done::Schedule(Err("offline".into())));
    engine.take_done();
    assert!(!engine.schedule_loading);
    assert_eq!(engine.schedule.fetched, 100);
    assert_eq!(Schedule::cached(&engine.db).unwrap().fetched, 100);
    assert!(schedule::parse("{\"error\":\"offline\"}", 0).is_err());
    assert!(schedule::parse("invalid", 0).is_err());
    assert_eq!(schedule::parse("{\"items\":[]}", 0).unwrap(), vec![]);
}

#[test]
fn completion_does_not_keep_a_dropped_engine_alive() {
    let inbox = Arc::new(Mutex::new(Vec::new()));
    let weak = Arc::downgrade(&inbox);
    let deliver = receiver(&inbox);
    assert_eq!(Arc::strong_count(&inbox), 1);
    drop(inbox);
    deliver(Done::Schedule(Err("offline".into())));
    assert!(weak.upgrade().is_none());
}

#[test]
fn the_clock_moves_once_the_minute_turns() {
    let mut engine = engine();
    engine.state.now = -1;
    engine.minute -= 1;
    engine.tick().unwrap();
    assert!((0..86_400).contains(&engine.state.now));
}

#[test]
fn a_later_season_does_not_use_dandanplay_absolute_numbers_as_keys() {
    let mut engine = engine();
    let (work, _, regular) = series(&engine, 2);
    bind(
        &engine,
        "file:///v/s1e1.mkv",
        vec![item(&regular.episodes[0].id, None, None)],
        0.,
        0.,
    );
    engine.open(work.node.id.0).unwrap();
    assert_eq!(engine.state.episodes[0].id, regular.episodes[0].id.0);
    assert_eq!(engine.state.episodes[0].note, anime::EpisodeNote::Unwatched);
    assert_eq!(
        engine.play_episode("29".into()).unwrap_err().code,
        "unknown_episode"
    );
    engine
        .play_episode(regular.episodes[0].id.0.clone())
        .unwrap();
}

#[test]
fn episode_list_filters_sorts_and_jumps_by_number() {
    let mut engine = engine();
    let (work, special, regular) = series(&engine, 5);
    bind(
        &engine,
        "file:///v/s1e2.mkv",
        vec![item(&regular.episodes[1].id, None, None)],
        0.,
        0.,
    );
    engine.open(work.node.id.0).unwrap();
    engine
        .mark_episode(regular.episodes[2].id.0.clone(), true)
        .unwrap();
    engine.show_episode_list(true).unwrap();
    assert!(engine.state.episode_list_open);
    assert!(engine.state.has_seasons);
    assert_eq!(engine.state.listed_episodes.len(), 5);

    engine.set_episode_filter(EpisodeFilter::Available).unwrap();
    assert_eq!(engine.state.listed_episodes.len(), 1);
    assert_eq!(engine.state.listed_episodes[0].number, 2);

    engine.set_episode_filter(EpisodeFilter::Watched).unwrap();
    assert_eq!(engine.state.listed_episodes.len(), 1);
    assert_eq!(engine.state.listed_episodes[0].number, 3);

    // Jumping to an episode hidden by the active filter resets to All and locates it.
    engine.jump_to_episode("4".into()).unwrap();
    assert_eq!(engine.state.episode_filter, EpisodeFilter::All);
    assert_eq!(engine.state.episode_jump_target, regular.episodes[3].id.0);
    assert_eq!(engine.state.episode_jump_seq, 1);

    engine.set_episode_sort(EpisodeSort::Descending).unwrap();
    assert_eq!(engine.state.listed_episodes[0].number, 5);
    assert_eq!(engine.state.listed_episodes[4].number, 1);

    // Season-qualified jump switches to season 0 (specials) and locates episode 1.
    engine.jump_to_episode("S00E01".into()).unwrap();
    assert_eq!(engine.state.selected_season, special.node.id.0);
    assert_eq!(engine.state.episode_jump_target, special.episodes[0].id.0);
}

#[test]
fn split_seasons_open_by_season_and_merge_with_vertical_markers() {
    let mut engine = engine();
    let mut work = tmdb::parse_work(
        erika_catalog::Kind::Tv,
        220542,
        &serde_json::json!({
            "id": 220542,
            "name": "药屋少女的呢喃",
            "original_name": "薬屋のひとりごと",
            "original_language": "ja",
            "first_air_date": "2023-10-22",
            "seasons": [{"id": 329446, "season_number": 1, "name": "第 1 季", "air_date": "2023-10-22"}]
        }),
    )
    .unwrap();
    work.apply_episode_group(&serde_json::json!({
        "type": 6,
        "groups": [
            {
                "id": "6533f8a10000000000000001",
                "name": "Season 1",
                "order": 1,
                "episodes": [{"id": 4800001, "name": "猫猫", "air_date": "2023-10-22"}]
            },
            {
                "id": "6abfdb678348fc8997c4b3fe",
                "name": "Season 3",
                "order": 3,
                "episodes": [{"id": 7810328, "name": "蝗虫", "air_date": "2026-10-02"}]
            }
        ]
    }))
    .unwrap();
    let mut nodes = vec![work.node.clone()];
    nodes.extend(work.seasons.clone());
    for split in &work.split_seasons {
        nodes.extend(split.episodes.clone());
    }
    engine.db.catalog_save_nodes(&nodes).unwrap();
    let s3_id = work
        .seasons
        .iter()
        .find(|s| s.season_number == Some(3))
        .unwrap()
        .id
        .0
        .clone();

    // Opening a Season ID from the per-season library opens directly on Season 3.
    engine.open_from_library(s3_id.clone()).unwrap();
    assert_eq!(engine.state.opened, work.node.id.0);
    assert_eq!(engine.state.selected_season, s3_id);
    assert_eq!(engine.state.selected_season_title, "第 3 季");
    assert_eq!(engine.state.show.premiere.year, 2026);
    assert_eq!(engine.state.episodes.len(), 1);
    assert_eq!(engine.state.episodes[0].numeral, "S03E01");
    assert!(engine.state.episodes[0].season_marker.is_empty());

    // Enabling `playback.merge_seasons` merges all regular seasons with markers.
    engine.db.set_setting("merge_seasons", Some("true"));
    engine.history_changed().unwrap();
    assert_eq!(engine.state.episodes.len(), 2);
    assert_eq!(engine.state.episodes[0].season_marker, "第 1 季");
    assert_eq!(engine.state.episodes[1].season_marker, "第 3 季");
    assert_eq!(engine.state.episodes[1].numeral, "S03E01");
}

fn spawn_detail_server(
    responses: Vec<tmdb::DetailBundle>,
) -> (
    std::net::SocketAddr,
    Arc<std::sync::atomic::AtomicUsize>,
    Arc<Mutex<Vec<String>>>,
    std::thread::JoinHandle<()>,
) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let paths = Arc::new(Mutex::new(Vec::new()));
    let count_ref = Arc::clone(&count);
    let paths_ref = Arc::clone(&paths);
    let handle = std::thread::spawn(move || {
        for bundle in responses {
            let Ok((mut stream, _)) = listener.accept() else {
                break;
            };
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]);
            let line = req.lines().next().unwrap_or_default();
            let path = line
                .split_whitespace()
                .nth(1)
                .unwrap_or_default()
                .to_string();
            paths_ref.lock().unwrap().push(path);
            count_ref.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let body = json!({
                "schema_version": 1,
                "data": bundle,
            })
            .to_string();
            let reply = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(reply.as_bytes());
        }
    });
    (addr, count, paths, handle)
}

fn drain_inbox(engine: &mut AnimeEngine, min_items: usize) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    let mut processed = 0;
    while processed < min_items && std::time::Instant::now() < deadline {
        let pending = engine.inbox.lock().unwrap().len();
        if pending > 0 {
            processed += pending;
            engine.take_done();
            if processed >= min_items {
                break;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(
        processed >= min_items,
        "expected {min_items} inbox items, got {processed}"
    );
}

#[test]
fn detail_freshness_skips_within_six_hours_and_force_refresh_fetches_1_rtt() {
    let mut engine = engine();
    let (work, special, regular) = series(&engine, 2);
    let bundle_s1 = tmdb::DetailBundle {
        work: work.clone(),
        season: Some(regular.clone()),
    };
    let mut refreshed_work = work.clone();
    refreshed_work.node.overview = "1-RTT 刷新后的简介".into();
    let bundle_s1_force = tmdb::DetailBundle {
        work: refreshed_work,
        season: Some(regular),
    };
    let bundle_s0 = tmdb::DetailBundle {
        work: work.clone(),
        season: Some(special.clone()),
    };
    let (addr, hits, paths, handle) =
        spawn_detail_server(vec![bundle_s1, bundle_s1_force, bundle_s0]);
    engine.metadata.network_disabled = false;
    engine.metadata.client =
        Some(erika_catalog::Client::new(&format!("http://{addr}/"), "zh-CN").unwrap());

    // First open: no fresh timestamp yet -> triggers 1-RTT detail request.
    engine.open(work.node.id.0.clone()).unwrap();
    assert!(engine.state.details_loading);
    drain_inbox(&mut engine, 1);
    assert!(!engine.state.details_loading);
    assert!(!engine.state.details_failed);
    assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1);

    let fresh_key = metadata::detail_fresh_key(&work.node.id, Some(1), false);
    assert!(engine.db.setting(&fresh_key).is_some());

    // Reopen within 6 hours (force = false): skipped with zero network request.
    engine.close().unwrap();
    engine.open(work.node.id.0.clone()).unwrap();
    assert!(!engine.state.details_loading);
    assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1);

    // Manual refresh (force = true): bypasses freshness and sends 1-RTT detail request.
    engine.refresh_details().unwrap();
    assert!(engine.state.details_loading);
    drain_inbox(&mut engine, 1);
    assert!(!engine.state.details_loading);
    assert_eq!(engine.state.show.summary, "1-RTT 刷新后的简介");
    assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 2);

    // Switching to an unfetched season (S00) sends a request for season 0.
    engine.select_season(special.node.id.0.clone()).unwrap();
    assert!(engine.state.details_loading);
    drain_inbox(&mut engine, 1);
    assert!(!engine.state.details_loading);
    assert!(
        engine
            .db
            .setting(&metadata::detail_fresh_key(&work.node.id, Some(0), false))
            .is_some()
    );

    // Expired timestamp (> 6h) is no longer fresh.
    let expired = (erika_store::now() - 6 * 3600 - 1).to_string();
    engine.db.set_setting(&fresh_key, Some(&expired));
    assert!(!engine.is_detail_fresh(&work.node.id, Some(1), false));

    // Unsplit multi-season TV work under merge_seasons is not considered fresh.
    let multi = tmdb::parse_work(
        Kind::Tv,
        404,
        &json!({
            "id": 404,
            "name": "多季番",
            "seasons": [
                {"id": 4041, "season_number": 1, "name": "第 1 季"},
                {"id": 4042, "season_number": 2, "name": "第 2 季"}
            ]
        }),
    )
    .unwrap();
    let multi_s1 = tmdb::parse_season(
        &multi,
        1,
        &json!({"id":4041,"season_number":1,"name":"第 1 季","episodes":[{"id":40411,"season_number":1,"episode_number":1,"name":"E1"}]}),
    )
    .unwrap();
    let mut multi_nodes = vec![multi.node.clone()];
    multi_nodes.extend(multi.seasons.clone());
    multi_nodes.extend(multi_s1.episodes.clone());
    engine.db.catalog_save_nodes(&multi_nodes).unwrap();
    engine.db.set_setting(
        &metadata::detail_fresh_key(&multi.node.id, Some(1), true),
        Some(&erika_store::now().to_string()),
    );
    assert!(!engine.is_detail_fresh(&multi.node.id, Some(1), true));

    handle.join().unwrap();
    let recorded = paths.lock().unwrap();
    assert_eq!(recorded.len(), 3);
    assert!(recorded[0].starts_with("/detail/tv/42?"));
    assert!(recorded[0].contains("season=1"));
    assert!(recorded[2].contains("season=0"));
}

#[test]
fn prefetch_updates_sqlite_silently_and_deduplicates() {
    let mut engine = engine();
    let (opened_work, _, _) = series(&engine, 1);
    engine.db.set_setting(
        &metadata::detail_fresh_key(&opened_work.node.id, Some(1), false),
        Some(&erika_store::now().to_string()),
    );

    let stub_work = tmdb::parse_work(
        Kind::Tv,
        100,
        &json!({
            "id": 100,
            "name": "预取番剧",
            "overview": "旧简介",
            "seasons": [{"id": 1001, "season_number": 1, "name": "第 1 季"}]
        }),
    )
    .unwrap();
    let mut stub_nodes = vec![stub_work.node.clone()];
    stub_nodes.extend(stub_work.seasons.clone());
    engine.db.catalog_save_nodes(&stub_nodes).unwrap();

    let mut full_work = stub_work.clone();
    full_work.node.overview = "预取后的详细简介".into();
    let full_season = tmdb::parse_season(
        &full_work,
        1,
        &json!({
            "id": 1001,
            "season_number": 1,
            "name": "第 1 季",
            "episodes": [{"id": 10011, "season_number": 1, "episode_number": 1, "name": "第一话"}]
        }),
    )
    .unwrap();

    let (addr, hits, _, handle) = spawn_detail_server(vec![tmdb::DetailBundle {
        work: full_work.clone(),
        season: Some(full_season.clone()),
    }]);
    engine.metadata.network_disabled = false;
    engine.metadata.client =
        Some(erika_catalog::Client::new(&format!("http://{addr}/"), "zh-CN").unwrap());

    // Open a different show first, then prefetch `stub_work`.
    engine.open(opened_work.node.id.0.clone()).unwrap();
    assert_eq!(engine.state.opened, opened_work.node.id.0);
    assert!(!engine.state.details_loading);

    engine.prefetch(stub_work.node.id.0.clone()).unwrap();
    // Prefetch must not change currently opened show or loading flag.
    assert_eq!(engine.state.opened, opened_work.node.id.0);
    assert!(!engine.state.details_loading);
    assert_eq!(engine.state.show.title, "旅途");

    drain_inbox(&mut engine, 1);
    assert_eq!(engine.state.opened, opened_work.node.id.0);
    assert!(!engine.state.details_loading);
    assert!(!engine.state.details_failed);
    assert_eq!(engine.state.show.title, "旅途");
    assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1);

    // SQLite is updated and freshness timestamp is recorded.
    assert_eq!(
        engine
            .db
            .catalog_node(&stub_work.node.id)
            .unwrap()
            .unwrap()
            .overview,
        "预取后的详细简介"
    );
    assert!(
        engine
            .db
            .setting(&metadata::detail_fresh_key(
                &stub_work.node.id,
                Some(1),
                false
            ))
            .is_some()
    );

    // Repeated prefetch is deduplicated; opening the prefetched show skips network.
    engine.prefetch(stub_work.node.id.0.clone()).unwrap();
    engine.open(stub_work.node.id.0.clone()).unwrap();
    assert!(!engine.state.details_loading);
    assert_eq!(engine.state.show.summary, "预取后的详细简介");
    assert_eq!(engine.state.episodes.len(), 1);
    assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1);

    handle.join().unwrap();
}

#[test]
fn prefetch_refreshes_opened_view_only_when_user_already_opened_same_show() {
    let mut engine = engine();
    let stub = tmdb::parse_work(
        Kind::Tv,
        200,
        &json!({
            "id": 200,
            "name": "竞态番剧",
            "overview": "旧简介",
            "seasons": [{"id": 2001, "season_number": 1, "name": "第 1 季"}]
        }),
    )
    .unwrap();
    let mut nodes = vec![stub.node.clone()];
    nodes.extend(stub.seasons.clone());
    engine.db.catalog_save_nodes(&nodes).unwrap();

    // User opens the show while a prefetch is already in flight.
    engine.state.opened = stub.node.id.0.clone();
    engine.state.details_loading = true;

    let mut full = stub.clone();
    full.node.overview = "预取命中当前打开详情".into();
    let full_season = tmdb::parse_season(
        &full,
        1,
        &json!({
            "id": 2001,
            "season_number": 1,
            "name": "第 1 季",
            "episodes": [{"id": 20011, "season_number": 1, "episode_number": 1, "name": "第一话"}]
        }),
    )
    .unwrap();

    engine.take_metadata(metadata::Finished::Prefetch {
        media_key: metadata::detail_fresh_key(&stub.node.id, Some(1), false),
        work_id: stub.node.id.clone(),
        expected_ref: stub.node.reference.clone().unwrap(),
        merge_seasons: false,
        result: Ok((full, Some(full_season))),
    });
    assert!(!engine.state.details_loading);
    assert_eq!(engine.state.show.summary, "预取命中当前打开详情");
    assert_eq!(engine.state.episodes.len(), 1);
}

#[test]
fn watch_history_lists_bound_and_unbound_and_supports_play_open_and_remove() {
    let mut engine = engine();
    let (work, _, regular) = series(&engine, 3);
    let ep1_url = "file:///v/ep1.mkv";
    let ep2_url = "file:///v/ep2.mkv";
    let unbound_url = "https://stream.invalid/clip.mp4";

    bind(
        &engine,
        ep1_url,
        vec![item(&regular.episodes[0].id, None, None)],
        600.0,
        1440.0,
    );
    watched(&engine, &regular.episodes[0].id, true);
    bind(
        &engine,
        ep2_url,
        vec![item(&regular.episodes[1].id, None, None)],
        300.0,
        1440.0,
    );
    engine
        .db
        .remember(unbound_url, "网络片段", None, 90.0, 300.0);

    engine.history_changed().unwrap();
    assert!(engine.state.has_stage);
    assert!(engine.state.has_watch_history);
    assert_eq!(engine.state.watch_history_count, 3);
    assert!(!engine.state.watch_history_open);

    engine.show_watch_history(true).unwrap();
    assert!(engine.state.watch_history_open);
    assert_eq!(engine.state.watch_history.len(), 3);
    // Newest first: unbound -> ep2 -> ep1.
    assert_eq!(engine.state.watch_history[0].url, unbound_url);
    assert_eq!(engine.state.watch_history[0].work_id, "");
    assert_eq!(engine.state.watch_history[0].title, "网络片段");
    assert_eq!(engine.state.watch_history[0].chapter, "");
    assert_eq!(engine.state.watch_history[0].left, 4);
    assert!((engine.state.watch_history[0].progress - 0.3).abs() < 1e-6);
    assert!(!engine.state.watch_history[0].watched_at.is_empty());

    assert_eq!(engine.state.watch_history[1].url, ep2_url);
    assert_eq!(engine.state.watch_history[1].work_id, work.node.id.0);
    assert_eq!(engine.state.watch_history[1].title, "旅途");
    assert_eq!(engine.state.watch_history[1].chapter, "S01E02");
    assert_eq!(engine.state.watch_history[1].left, 19);

    // play_history closes the sheet for both bound and unbound entries.
    engine.play_history(ep2_url.into()).unwrap();
    assert!(!engine.state.watch_history_open);
    engine.show_watch_history(true).unwrap();
    engine.play_history(unbound_url.into()).unwrap();
    assert!(!engine.state.watch_history_open);
    assert_eq!(
        engine
            .play_history("file:///missing.mkv".into())
            .unwrap_err()
            .code,
        "no_such_history"
    );

    // open_from_history closes the sheet and opens the work's details page.
    engine.show_watch_history(true).unwrap();
    engine.open_from_history(work.node.id.0.clone()).unwrap();
    assert!(!engine.state.watch_history_open);
    assert_eq!(engine.state.opened, work.node.id.0);

    // remove_history deletes only the single URL.
    engine.remove_history(unbound_url.into()).unwrap();
    assert_eq!(engine.state.watch_history_count, 2);
    assert!(
        !engine
            .state
            .watch_history
            .iter()
            .any(|i| i.url == unbound_url)
    );
    assert!(engine.state.has_stage);

    // remove_watching rejects invalid IDs and removes all recent rows for the work
    // without touching library watched marks or bindings.
    assert_eq!(
        engine
            .remove_watching("not-a-uuid".into())
            .unwrap_err()
            .code,
        "unknown_show"
    );
    engine.remove_watching(work.node.id.0.clone()).unwrap();
    assert!(!engine.state.has_stage);
    assert!(!engine.state.has_watch_history);
    assert_eq!(engine.state.watch_history_count, 0);
    assert!(engine.state.watch_history.is_empty());
    assert!(
        engine
            .db
            .catalog_watched(&regular.episodes[0].id)
            .unwrap()
            .unwrap()
            .watched
    );
    assert_eq!(engine.db.catalog_files(&work.node.id).unwrap().len(), 2);
}

#[test]
fn progressive_episode_staging_chunks_and_flushes_cleanly() {
    let mut engine = engine();
    engine.async_open = true;
    engine.state.opened = "work-1".into();

    let episodes: Vec<anime::Episode> = (1..=20)
        .map(|n| anime::Episode {
            id: format!("ep-{n}"),
            number: n,
            season: 1,
            title: anime::EpisodeTitle::Content {
                label: format!("S01E{n:02}"),
            },
            note: anime::EpisodeNote::Missing,
            caption: anime::EpisodeCaption::Missing,
            pictured: false,
            still: MediaSource::new(String::new()),
            numeral: format!("{n:02}"),
            season_marker: String::new(),
            watched: false,
            next: n == 1,
            progress: 0.0,
        })
        .collect();

    // Beat 1: metadata arrives with `episodes` empty and `listed_episodes` deferred.
    engine.stage_episodes(episodes, true);
    engine.rebuild_listed_episodes();
    assert!(engine.state.episodes.is_empty());
    assert!(engine.state.listed_episodes.is_empty());
    assert_eq!(engine.all_episodes.len(), 20);
    let generation = engine.episode_chunk_gen;

    // Stale generation chunks are ignored.
    engine.take_episode_chunk(generation.wrapping_sub(1));
    assert!(engine.state.episodes.is_empty());

    // Progressive chunks append 3 per beat up to 15, then flush remaining (20).
    for expected in [3, 6, 9, 12, 15, 20] {
        engine.take_episode_chunk(generation);
        assert_eq!(engine.state.episodes.len(), expected);
    }
    assert!(engine.pending_episodes.is_empty());

    // Opening the episode list modal mid-staging immediately flushes all episodes
    // and populates `listed_episodes`; closing it reclaims `listed_episodes`.
    let episodes2 = engine.all_episodes.clone();
    engine.stage_episodes(episodes2, true);
    assert!(engine.state.episodes.is_empty());
    engine.show_episode_list(true).unwrap();
    assert_eq!(engine.state.episodes.len(), 20);
    assert_eq!(engine.state.listed_episodes.len(), 20);
    assert!(engine.state.has_listed_episodes);
    engine.show_episode_list(false).unwrap();
    assert!(engine.state.listed_episodes.is_empty());
    assert!(!engine.state.has_listed_episodes);

    // Closing the show cancels staging and reclaims buffers.
    let episodes3 = engine.all_episodes.clone();
    engine.stage_episodes(episodes3, true);
    engine.close().unwrap();
    assert!(engine.all_episodes.is_empty());
    assert!(engine.pending_episodes.is_empty());
}

#[test]
fn async_open_stages_lightweight_beat1_then_body_then_film_then_episodes() {
    use erika_anime_protocol::anime::Commands;

    let mut engine = engine();
    let (work, _, regular) = series(&engine, 5);
    let work_id = work.node.id.0.clone();

    // Populate the LRU cache first via synchronous open.
    engine.open(work_id.clone()).unwrap();
    assert!(engine.state.detail_wash_ready);
    assert!(engine.state.detail_body_ready);
    assert!(engine.state.detail_actions_ready);
    assert!(engine.state.detail_film_ready);
    assert_eq!(engine.state.episodes.len(), 5);
    engine.close().unwrap();
    assert!(!engine.state.detail_wash_ready);
    assert!(!engine.state.detail_body_ready);
    assert!(!engine.state.detail_actions_ready);
    assert!(!engine.state.detail_film_ready);

    // Enable async_open and reopen from LRU cache: Beat 1 must be a lightweight
    // shell (`detail_wash_ready == false`, `detail_body_ready == false`,
    // `detail_actions_ready == false`, `detail_film_ready == false`, empty
    // backdrop & episodes).
    engine.async_open = true;
    engine.open(work_id.clone()).unwrap();
    assert_eq!(engine.state.opened, work_id);
    assert!(!engine.state.detail_wash_ready);
    assert!(!engine.state.detail_body_ready);
    assert!(!engine.state.detail_actions_ready);
    assert!(!engine.state.detail_film_ready);
    assert!(engine.state.episodes.is_empty());
    assert!(engine.state.show.backdrop.url.is_empty());
    assert_eq!(engine.state.show.title, work.node.title);

    // Beat 2: cached detail arrives -> mounts detail toolbar + backdrop wash,
    // defers metadata body, actions, and film strip.
    let open_gen = engine.open_generation;
    let cached = engine
        .find_cached_detail(&work_id, "")
        .expect("cached detail still present");
    engine.apply_cached_detail(cached);
    assert!(engine.state.detail_wash_ready);
    assert!(!engine.state.detail_body_ready);
    assert!(!engine.state.detail_actions_ready);
    assert!(!engine.state.detail_film_ready);
    assert!(engine.state.episodes.is_empty());
    assert_eq!(engine.state.selected_season, regular.node.id.0);

    // Stale body-ready generation is ignored.
    engine.take_detail_body_ready(open_gen.wrapping_sub(1));
    assert!(!engine.state.detail_body_ready);

    // Beat 3: metadata body mounts, actions and film strip remain deferred.
    engine.take_detail_body_ready(open_gen);
    assert!(engine.state.detail_body_ready);
    assert!(!engine.state.detail_actions_ready);
    assert!(!engine.state.detail_film_ready);
    assert!(engine.state.episodes.is_empty());

    // Stale actions-ready generation is ignored.
    engine.take_detail_actions_ready(open_gen.wrapping_sub(1));
    assert!(!engine.state.detail_actions_ready);

    // Beat 4: action buttons & popovers mount, film strip remains deferred.
    engine.take_detail_actions_ready(open_gen);
    assert!(engine.state.detail_actions_ready);
    assert!(!engine.state.detail_film_ready);
    assert!(engine.state.episodes.is_empty());

    // Stale film-ready generation is ignored.
    engine.take_detail_film_ready(open_gen.wrapping_sub(1));
    assert!(!engine.state.detail_film_ready);

    // Beat 5: film strip mounts empty, ready for episode chunks on Beat 6+.
    engine.take_detail_film_ready(open_gen);
    assert!(engine.state.detail_film_ready);
    assert!(engine.state.episodes.is_empty());

    // Beat 6+: 3 episodes then remaining 2.
    let chunk_gen = engine.episode_chunk_gen;
    engine.take_episode_chunk(chunk_gen);
    assert_eq!(engine.state.episodes.len(), 3);
    engine.take_episode_chunk(chunk_gen);
    assert_eq!(engine.state.episodes.len(), 5);
    assert!(engine.pending_episodes.is_empty());
}

#[test]
fn select_day_stages_calendar_rows_on_async_desktop_and_ignores_stale_generation() {
    use erika_anime_protocol::anime::Commands;

    let mut engine = engine();
    assert!(engine.state.calendar_rows_ready);

    // Synchronous / test / wasm mode keeps `calendar_rows_ready == true`.
    engine.select_day(2).unwrap();
    assert_eq!(engine.state.selected_day, 2);
    assert!(engine.state.calendar_rows_ready);

    // Async desktop mode mounts only the accordion header on Beat 1, then rows on Beat 2.
    engine.async_open = true;
    engine.select_day(4).unwrap();
    assert_eq!(engine.state.selected_day, 4);
    assert!(!engine.state.calendar_rows_ready);
    let gen4 = engine.calendar_day_gen;

    // Rapid switch to another day invalidates the previous Beat-2 timer.
    engine.select_day(5).unwrap();
    assert_eq!(engine.state.selected_day, 5);
    assert!(!engine.state.calendar_rows_ready);
    let gen5 = engine.calendar_day_gen;
    assert_ne!(gen4, gen5);

    engine.take_calendar_rows_ready(gen4);
    assert!(!engine.state.calendar_rows_ready);

    engine.take_calendar_rows_ready(gen5);
    assert!(engine.state.calendar_rows_ready);

    // Selecting the already-selected day is a no-op and does not hide rows.
    engine.select_day(5).unwrap();
    assert!(engine.state.calendar_rows_ready);
}

#[test]
fn normalize_backdrop_url_downgrades_legacy_tmdb_sizes_to_w780() {
    assert_eq!(
        content::normalize_backdrop_url("https://image.tmdb.org/t/p/w1920/bg.jpg".into()),
        "https://image.tmdb.org/t/p/w780/bg.jpg"
    );
    assert_eq!(
        content::normalize_backdrop_url("https://image.tmdb.org/t/p/w1280/bg.jpg".into()),
        "https://image.tmdb.org/t/p/w780/bg.jpg"
    );
    assert_eq!(
        content::normalize_backdrop_url("https://image.tmdb.org/t/p/original/bg.jpg".into()),
        "https://image.tmdb.org/t/p/w780/bg.jpg"
    );
    assert_eq!(
        content::normalize_backdrop_url("http://43.142.85.190/erika/img/tmdb/w1920/bg.jpg".into()),
        "http://43.142.85.190/erika/img/tmdb/w780/bg.jpg"
    );
    assert_eq!(
        content::normalize_backdrop_url(
            "http://43.142.85.190/erika/img/tmdb/original/bg.jpg".into()
        ),
        "http://43.142.85.190/erika/img/tmdb/w780/bg.jpg"
    );
    assert_eq!(
        content::normalize_backdrop_url("https://example.com/custom/original/bg.jpg".into()),
        "https://example.com/custom/original/bg.jpg"
    );
    assert_eq!(
        content::normalize_backdrop_url("https://image.tmdb.org/t/p/original/logo.svg".into()),
        "https://image.tmdb.org/t/p/original/logo.svg"
    );

    let mut engine = engine();
    let mut show = shows::untitled();
    show.backdrop = MediaSource::new("https://image.tmdb.org/t/p/w1920/legacy.jpg");
    engine.set_opened_show(show);
    assert_eq!(
        engine.state.show.backdrop.url,
        "https://image.tmdb.org/t/p/w780/legacy.jpg"
    );
}

#[test]
fn opened_details_defers_background_home_and_calendar_refreshes_until_close() {
    use erika_anime_protocol::anime::Commands;

    let mut engine = engine();
    let (work, _, _) = series(&engine, 2);
    let work_id = work.node.id.clone();

    engine.open(work_id.0.clone()).unwrap();
    assert!(!engine.state.opened.is_empty());

    // While details overlay is open, background refreshes are deferred instead
    // of touching Home/Calendar state in the same wake.
    engine.defer_or_refresh_watching();
    engine.defer_or_refresh_calendar_for_work(&work_id);
    assert!(engine.pending_watching_refresh);
    assert_eq!(engine.pending_calendar_works, vec![work_id.clone()]);

    // In synchronous mode, closing flushes deferred refreshes immediately.
    engine.close().unwrap();
    assert!(!engine.pending_watching_refresh);
    assert!(engine.pending_calendar_works.is_empty());

    // In async desktop mode, closing arms a deferred flush instead of doing the
    // work synchronously on the close frame.
    engine.async_open = true;
    engine.open(work_id.0.clone()).unwrap();
    engine.defer_or_refresh_watching();
    engine.defer_or_refresh_season();
    assert!(engine.pending_watching_refresh);
    assert!(engine.pending_season_refresh);
    engine.close().unwrap();
    assert!(engine.background_refresh_armed);
    assert!(engine.pending_watching_refresh);
    assert!(engine.pending_season_refresh);

    engine.background_refresh_armed = false;
    engine.flush_background_refreshes();
    assert!(!engine.pending_watching_refresh);
    assert!(!engine.pending_season_refresh);
}

#[test]
fn detail_cache_is_bounded_to_two_and_close_arms_idle_cleanup_without_pending_refresh() {
    use erika_anime_protocol::anime::Commands;

    let mut engine = engine();
    let mut ids = Vec::new();
    for id in [42_u64, 43, 44] {
        let work = tmdb::parse_work(
            Kind::Tv,
            id,
            &json!({
                "id": id,
                "name": format!("作品 {id}"),
                "overview": "简介",
                "first_air_date": "2024-01-01",
                "poster_path": "/poster.jpg",
                "seasons": [{"id": id * 10, "season_number": 1, "name": "第一季"}]
            }),
        )
        .unwrap();
        let season = tmdb::parse_season(
            &work,
            1,
            &json!({
                "id": id * 10,
                "name": "第一季",
                "season_number": 1,
                "episodes": [{"id": id * 100 + 1, "name": "第一话", "season_number": 1, "episode_number": 1}]
            }),
        )
        .unwrap();
        let mut nodes = vec![work.node.clone(), season.node.clone()];
        nodes.extend(season.episodes.clone());
        engine.db.catalog_save_nodes(&nodes).unwrap();
        ids.push(work.node.id.0);
    }

    for id in &ids {
        engine.open(id.clone()).unwrap();
    }
    assert_eq!(engine.detail_cache.len(), 2);
    assert!(engine.find_cached_detail(&ids[0], "").is_none());
    assert!(engine.find_cached_detail(&ids[1], "").is_some());
    assert!(engine.find_cached_detail(&ids[2], "").is_some());

    engine.async_open = true;
    engine.background_refresh_armed = false;
    assert!(!engine.has_pending_background_refresh());
    engine.close().unwrap();
    assert!(engine.background_refresh_armed);
}

#[test]
fn cold_start_defers_watch_history_and_tracks_season_cache_freshness() {
    let db = erika_store::Db::in_memory();
    db.remember("file:///v/clip.mkv", "测试片段", None, 30.0, 120.0);
    let sample_season: Vec<Intro> = vec![
        serde_json::from_value(serde_json::json!({
            "animeId": 42,
            "animeTitle": "缓存新番",
            "airDay": 1
        }))
        .unwrap(),
    ];
    keep_season(&db, &SeasonSource::Dandanplay, &sample_season);
    let fresh_schedule = Schedule::new(erika_store::now(), Vec::new());

    let mut engine = AnimeEngine::new(
        db,
        catalog::Accounts {
            dandanplay: false,
            bangumi: false,
        },
        SeasonSource::Dandanplay,
        sample_season,
        fresh_schedule,
        catalog::Links::default(),
    );
    // Watch history is not loaded during cold start until the modal opens.
    assert!(engine.state.watch_history.is_empty());
    assert_eq!(engine.state.watch_history_count, 0);
    assert!(engine.season_cache_fresh());

    engine.show_watch_history(true).unwrap();
    assert_eq!(engine.state.watch_history_count, 1);
    assert_eq!(engine.state.watch_history.len(), 1);

    // Expiring the season cache timestamp makes `season_cache_fresh()` false.
    let stale_at = erika_store::now() - SEASON_STALE_AFTER - 60;
    engine.db.set_setting(
        season_fetched_key(&SeasonSource::Dandanplay),
        Some(&stale_at.to_string()),
    );
    assert!(!engine.season_cache_fresh());

    // Entering the calendar flushes any pending startup refresh.
    engine.startup_refresh_pending = true;
    engine.visit_calendar().unwrap();
    assert!(!engine.startup_refresh_pending);
}

#[test]
fn web_session_detail_navigation_is_isolated_from_primary() {
    use bern::{CallContext, Entry, Host, Invocation, Value};

    let engine = engine();
    let (work, _, _) = series(&engine, 2);
    let show_id = work.node.id.0.clone();

    let host = Host::start_local(anime::Adapter(engine));
    let primary_id = format!("{}-ui", host.engine_id());
    let web_id = format!("{}-web", host.engine_id());
    host.set_primary_session(primary_id.clone());
    host.open_session(primary_id.clone());
    host.open_session(web_id.clone());

    let open_cmd = host
        .resolve("anime.open")
        .or_else(|| host.resolve("open"))
        .expect("anime open command");
    let select_day_cmd = host
        .resolve("anime.select_day")
        .or_else(|| host.resolve("select_day"))
        .expect("anime select_day command");
    let opened_field = host
        .descriptor()
        .state
        .iter()
        .position(|f| f.name == "opened")
        .expect("opened field");
    let day_field = host
        .descriptor()
        .state
        .iter()
        .position(|f| f.name == "selected_day")
        .expect("selected_day field");

    let primary_before = host.snapshot_for(Some(&primary_id)).1;
    assert_eq!(primary_before[opened_field], Value::Text(String::new()));
    let initial_day = primary_before[day_field].clone();
    let target_day = match initial_day {
        Value::Int(1) => 2,
        _ => 1,
    };

    let reply = host.dispatch_blocking(
        Invocation {
            command: open_cmd,
            params: vec![Value::Text(show_id.clone())],
        },
        CallContext::new(Entry::Web, "web-open").with_session(&web_id),
    );
    assert!(reply.result.is_ok(), "web open failed: {:?}", reply.result);

    let reply = host.dispatch_blocking(
        Invocation {
            command: select_day_cmd,
            params: vec![Value::Int(target_day)],
        },
        CallContext::new(Entry::Web, "web-day").with_session(&web_id),
    );
    assert!(
        reply.result.is_ok(),
        "web select_day failed: {:?}",
        reply.result
    );

    let primary_after = host.snapshot_for(Some(&primary_id)).1;
    let web_after = host.snapshot_for(Some(&web_id)).1;
    assert_eq!(
        primary_after[opened_field],
        Value::Text(String::new()),
        "primary session must not navigate when WebUI opens a show"
    );
    assert_eq!(
        primary_after[day_field], initial_day,
        "primary session calendar day must not change when WebUI selects a day"
    );
    assert_eq!(web_after[opened_field], Value::Text(show_id));
    assert_eq!(web_after[day_field], Value::Int(target_day));

    host.close_session(&web_id);
    assert_eq!(
        host.snapshot_for(Some(&primary_id)).1[opened_field],
        Value::Text(String::new())
    );
}
