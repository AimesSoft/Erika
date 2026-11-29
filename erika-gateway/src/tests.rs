//! The gateway before a stand-in for Misaka: a show it matches by name,
//! one whose ids it changed (re-imported), its search and its danmaku. Like
//! Misaka it names what it matched or found by passing ids (900000 and
//! up), takes its own ids as `A<id>` and lists only the episodes whose
//! danmaku it fetched. The owner's token is `secret`, the public key
//! `public`.

use super::*;
use axum::extract::Query;

const MD5: &str = "0123456789abcdef0123456789abcdef";

async fn misaka_match(axum::Json(request): axum::Json<Value>) -> axum::Json<Value> {
    let name = request
        .get("fileName")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if name.contains("S01E02") {
        return axum::Json(
            json!({ "success": true, "isMatched": true, "matches": [{ "episodeId": 25_000_136_010_002i64, "animeId": 900_003, "animeTitle": "测试剧", "episodeTitle": "第2集", "type": "tvseries", "typeDescription": "电视剧", "shift": 0 }] }),
        );
    }
    axum::Json(json!({ "success": true, "isMatched": false, "matches": [] }))
}

async fn misaka_bangumi(Path(id): Path<String>) -> axum::Json<Value> {
    // Show 136 was imported again as 137, whose second episode's danmaku
    // were fetched; 136 is gone. 900001 is 137 as a search found it.
    match id.as_str() {
        "A137" => axum::Json(
            json!({ "success": true, "bangumi": { "animeId": 137, "animeTitle": "测试剧", "type": "tvseries", "typeDescription": "电视剧", "episodes": [{ "episodeId": 25_000_137_010_002i64, "episodeTitle": "第2集", "episodeNumber": "2" }] } }),
        ),
        "A900001" => axum::Json(
            json!({ "success": true, "bangumi": { "animeId": 900_001, "animeTitle": "测试剧 （来源：tencent）", "imageUrl": "https://img/137.jpg", "type": "other", "typeDescription": "其他", "episodes": [
                { "episodeId": 25_000_137_010_001i64, "episodeTitle": "第1集", "episodeNumber": "1" },
                { "episodeId": 25_000_137_010_002i64, "episodeTitle": "第2集", "episodeNumber": "2" }
            ] } }),
        ),
        _ => axum::Json(
            json!({ "success": true, "bangumi": null, "errorMessage": format!("找不到与标识符 '{id}' 关联的作品。") }),
        ),
    }
}

async fn misaka_search(Query(query): Query<HashMap<String, String>>) -> axum::Json<Value> {
    if query.get("anime").map(String::as_str) == Some("测试剧") {
        return axum::Json(json!({ "success": true, "animes": [
            { "animeId": 99, "animeTitle": "测试剧 第二季", "episodes": [{ "episodeId": 25_000_099_010_002i64, "episodeTitle": "x" }] },
            { "animeId": 137, "animeTitle": "测试剧", "imageUrl": "https://img/137.jpg", "episodes": [
                { "episodeId": 25_000_137_010_001i64, "episodeTitle": "第1集" },
                { "episodeId": 25_000_137_010_002i64, "episodeTitle": "第2集" }
            ] }
        ] }));
    }
    axum::Json(json!({ "success": true, "animes": [] }))
}

async fn misaka_anime_search(Query(query): Query<HashMap<String, String>>) -> axum::Json<Value> {
    let found = query
        .get("keyword")
        .is_some_and(|keyword| "测试剧".contains(keyword.as_str()));
    axum::Json(
        json!({ "success": true, "animes": if found { json!([{ "animeId": 137, "animeTitle": "测试剧", "type": "tvseries", "typeDescription": "电视剧", "episodeCount": 2 }]) } else { json!([]) } }),
    )
}

async fn misaka_comment(Path(id): Path<i64>) -> axum::Json<Value> {
    axum::Json(
        json!({ "count": 1, "comments": [{ "cid": 1, "p": "1.0,1,16777215,u", "m": format!("弹幕 {id}") }] }),
    )
}

/// The stand-in Misaka, at `/api/v1/misaka`, and a gateway before it.
async fn gateway() -> (String, Arc<Gateway>) {
    gateway_allowing(120).await
}

/// The same, letting a device make `per_minute` requests a minute.
async fn gateway_allowing(per_minute: u32) -> (String, Arc<Gateway>) {
    let misaka = Router::new()
        .route("/api/v1/misaka/api/v2/match", post(misaka_match))
        .route("/api/v1/misaka/api/v2/bangumi/{id}", get(misaka_bangumi))
        .route("/api/v1/misaka/api/v2/search/episodes", get(misaka_search))
        .route(
            "/api/v1/misaka/api/v2/search/anime",
            get(misaka_anime_search),
        )
        .route("/api/v1/misaka/api/v2/comment/{id}", get(misaka_comment));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let upstream = format!("http://{}/api/v1/misaka", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, misaka).await.unwrap() });
    let mut gateway = Gateway::new("secret".into(), upstream, Store::in_memory());
    gateway.public_key = Some("public".into());
    gateway.per_minute = per_minute;
    let gateway = Arc::new(gateway);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let app = app(Arc::clone(&gateway));
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (address, gateway)
}

async fn post_json(url: &str, body: Value) -> (u16, Value) {
    post_as(url, None, body).await
}

/// A request from the device `device`.
async fn post_as(url: &str, device: Option<&str>, body: Value) -> (u16, Value) {
    let mut request = reqwest::Client::new().post(url).json(&body);
    if let Some(device) = device {
        request = request.header("X-Erika-Device", device);
    }
    let answer = request.send().await.unwrap();
    (
        answer.status().as_u16(),
        answer.json().await.unwrap_or(Value::Null),
    )
}

fn episode(answer: &Value) -> Option<i64> {
    answer
        .pointer("/matches/0/episodeId")
        .and_then(Value::as_i64)
}

#[tokio::test]
async fn a_confirmed_file_is_known_by_its_fingerprint_whatever_its_name() {
    let (address, gateway) = gateway().await;
    let api = format!("{address}/secret/api/v2");

    // Without the token, nothing.
    let (status, _) = post_json(
        &format!("{address}/wrong/api/v2/match"),
        json!({ "fileName": "x" }),
    )
    .await;
    assert_eq!(status, 401);

    // Unknown fingerprints go to Misaka, which matches by name.
    let (_, answer) = post_json(
        &format!("{api}/match"),
        json!({ "fileName": "测试剧.S01E02.mkv", "fileHash": MD5, "fileSize": 100 }),
    )
    .await;
    assert_eq!(episode(&answer), Some(25_000_136_010_002));
    let (_, answer) = post_json(
        &format!("{api}/match"),
        json!({ "fileName": "renamed.mkv", "fileHash": MD5, "fileSize": 100 }),
    )
    .await;
    assert_eq!(answer.get("isMatched"), Some(&json!(false)));

    // Confirmed, the file is known under any name. Misaka has since moved
    // the show to 137: the episode is found again by title and number.
    let confirmed = json!({ "fileHash": MD5, "fileSize": 100, "fileName": "测试剧.S01E02.mkv", "animeId": 136, "episodeId": 25_000_136_010_002i64, "animeTitle": "测试剧", "episodeTitle": "第2集", "typeDescription": "电视剧" });
    let (status, _) = post_json(&format!("{api}/match/confirm"), confirmed.clone()).await;
    assert_eq!(status, 200);
    let (_, answer) = post_json(
        &format!("{api}/match"),
        json!({ "fileName": "renamed.mkv", "fileHash": MD5.to_uppercase(), "fileSize": 100 }),
    )
    .await;
    assert_eq!(episode(&answer), Some(25_000_137_010_002));
    assert_eq!(
        answer.pointer("/matches/0/imageUrl"),
        Some(&json!("https://img/137.jpg"))
    );
    let kept = gateway.store.find(MD5, 100, "owner").unwrap();
    assert_eq!(
        (kept.anime_id, kept.episode_id, kept.number),
        (137, 25_000_137_010_002, 2)
    );

    // Another size is another file.
    let (_, answer) = post_json(
        &format!("{api}/match"),
        json!({ "fileName": "renamed.mkv", "fileHash": MD5, "fileSize": 101 }),
    )
    .await;
    assert_eq!(answer.get("isMatched"), Some(&json!(false)));

    // Danmaku and the rest pass through.
    let comments: Value = reqwest::get(format!("{api}/comment/25000137010002?withRelated=true"))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        comments.pointer("/comments/0/m"),
        Some(&json!("弹幕 25000137010002"))
    );

    // Unlinked, the file is Misaka's to guess again.
    post_json(
        &format!("{api}/match/forget"),
        json!({ "fileHash": MD5, "fileSize": 100 }),
    )
    .await;
    let (_, answer) = post_json(
        &format!("{api}/match"),
        json!({ "fileName": "renamed.mkv", "fileHash": MD5, "fileSize": 100 }),
    )
    .await;
    assert_eq!(answer.get("isMatched"), Some(&json!(false)));
}

fn binding(episode_id: i64) -> Binding {
    Binding {
        anime_id: 1,
        episode_id,
        anime_title: "A".into(),
        episode_title: String::new(),
        number: episode_id % 10_000,
        kind: "tvseries".into(),
        kind_description: String::new(),
        image: String::new(),
        confirmations: 1,
    }
}

fn device(name: &str) -> Voter {
    Voter {
        device: name.into(),
        trusted: false,
    }
}

#[test]
fn each_device_keeps_its_own_answer_and_others_hear_the_most_agreed() {
    let store = Store::in_memory();
    let owner = Voter {
        device: "owner".into(),
        trusted: true,
    };
    store
        .confirm(MD5, 1, &device("a"), "a.mkv", &binding(10_001))
        .unwrap();
    store
        .confirm(MD5, 1, &device("a"), "a.mkv", &binding(10_001))
        .unwrap();
    store
        .confirm(MD5, 1, &device("b"), "a.mkv", &binding(10_001))
        .unwrap();
    store
        .confirm(MD5, 1, &device("c"), "a.mkv", &binding(10_003))
        .unwrap();
    // Confirming again is one vote; c keeps its own answer.
    let heard = |who: &str| {
        let found = store.find(MD5, 1, who).unwrap();
        (found.episode_id, found.number, found.confirmations)
    };
    assert_eq!(heard("a"), (10_001, 1, 2));
    assert_eq!(heard("c"), (10_003, 3, 1));
    assert_eq!(heard("d"), (10_001, 1, 2));
    // The owner's word goes above any number of devices.
    store
        .confirm(MD5, 1, &owner, "a.mkv", &binding(10_003))
        .unwrap();
    assert_eq!(heard("d"), (10_003, 3, 2));
    assert_eq!(heard("a"), (10_001, 1, 2));
    assert_eq!(store.count(), 1);
    // A device unlinking takes its own vote back; the owner's takes all.
    store.forget(MD5, 1, &device("c")).unwrap();
    assert_eq!(heard("c"), (10_003, 3, 1));
    store.forget(MD5, 1, &owner).unwrap();
    assert_eq!(store.find(MD5, 1, "d"), None);
    assert_eq!(store.count(), 0);
}

#[tokio::test]
async fn shows_are_given_by_their_lasting_ids_with_every_episode_seen() {
    let (address, _gateway) = gateway().await;
    let api = format!("{address}/public/api/v2");
    let details = |id: &'static str| {
        let url = format!("{api}/bangumi/{id}");
        async move {
            reqwest::get(url)
                .await
                .unwrap()
                .json::<Value>()
                .await
                .unwrap()
        }
    };
    let titles = |answer: &Value| -> Vec<String> {
        answer
            .pointer("/bangumi/episodes")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|episode| {
                episode
                    .get("episodeTitle")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .collect()
    };
    // Before any search, Misaka lists only the episode it has danmaku of.
    assert_eq!(titles(&details("137").await), ["第2集"]);
    // A show a search found comes under the id its episodes carry.
    let found = details("900001").await;
    assert_eq!(found.pointer("/bangumi/animeId"), Some(&json!(137)));
    assert_eq!(found.pointer("/bangumi/animeTitle"), Some(&json!("测试剧")));
    assert_eq!(titles(&found), ["第1集", "第2集"]);
    // Asked again by that id, every episode seen is there.
    let again = details("A137").await;
    assert_eq!(titles(&again), ["第1集", "第2集"]);
    assert_eq!(
        again.pointer("/bangumi/imageUrl"),
        Some(&json!("https://img/137.jpg"))
    );
    assert_eq!(again.pointer("/bangumi/type"), Some(&json!("tvseries")));
    // A show Misaka does not have stays unknown.
    assert_eq!(details("136").await.get("bangumi"), Some(&Value::Null));
}

#[tokio::test]
async fn under_the_public_key_devices_vote_for_themselves_at_a_rate() {
    let (address, _gateway) = gateway_allowing(4).await;
    let api = format!("{address}/public/api/v2");
    let confirmed = json!({ "fileHash": MD5, "fileSize": 100, "fileName": "测试剧.S01E02.mkv", "animeId": 137, "episodeId": 25_000_137_010_002i64, "episodeNumber": 2, "animeTitle": "测试剧", "episodeTitle": "第2集" });
    let (status, _) = post_as(&format!("{api}/match/confirm"), Some("a"), confirmed).await;
    assert_eq!(status, 200);
    // Another device hears what a confirmed; b's unlinking takes nothing.
    let renamed = json!({ "fileName": "renamed.mkv", "fileHash": MD5, "fileSize": 100 });
    let (_, answer) = post_as(&format!("{api}/match"), Some("b"), renamed.clone()).await;
    assert_eq!(episode(&answer), Some(25_000_137_010_002));
    post_as(
        &format!("{api}/match/forget"),
        Some("b"),
        json!({ "fileHash": MD5, "fileSize": 100 }),
    )
    .await;
    let (_, answer) = post_as(&format!("{api}/match"), Some("b"), renamed.clone()).await;
    assert_eq!(episode(&answer), Some(25_000_137_010_002));
    // b has made three requests this minute: the fourth is let in, the
    // fifth refused; a's are not.
    let (status, _) = post_as(&format!("{api}/match"), Some("b"), renamed.clone()).await;
    assert_eq!(status, 200);
    let (status, _) = post_as(&format!("{api}/match"), Some("b"), renamed.clone()).await;
    assert_eq!(status, 429);
    let (status, _) = post_as(&format!("{api}/match"), Some("a"), renamed.clone()).await;
    assert_eq!(status, 200);
    // Naming itself anew each time, a device is held to its address's rate:
    // ten devices' worth, of which a and b made seven.
    let mut statuses = Vec::new();
    for n in 0..34 {
        let (status, _) = post_as(
            &format!("{api}/match"),
            Some(&format!("new-{n}")),
            renamed.clone(),
        )
        .await;
        statuses.push(status);
    }
    assert_eq!(statuses.iter().filter(|status| **status == 200).count(), 33);
    assert_eq!(statuses.last(), Some(&429));
    // The owner is held to no rate.
    for _ in 0..6 {
        let (status, _) =
            post_json(&format!("{address}/secret/api/v2/match"), renamed.clone()).await;
        assert_eq!(status, 200);
    }
}

/// Erika's own client before the gateway: what it is given carries the
/// server's ids negated, and it gives them back the same way.
#[tokio::test(flavor = "multi_thread")]
async fn erika_matches_confirms_and_reads_through_the_gateway() {
    use erika_dandanplay::custom;
    let (address, _gateway) = gateway().await;
    tokio::task::spawn_blocking(move || {
        custom::set_server(Some(format!("{address}/public/")));
        custom::set_device("erika-test");
        let matched = custom::match_video("测试剧.S01E02.mkv", MD5, 100)
            .unwrap()
            .unwrap();
        assert_eq!(
            (matched.anime_id, matched.episode_id, matched.number()),
            (-136, -25_000_136_010_002, 2)
        );
        assert_eq!(custom::match_video("renamed.mkv", MD5, 100).unwrap(), None);
        custom::confirm(&custom::Confirmed {
            file_name: "测试剧.S01E02.mkv",
            md5: MD5,
            size: 100,
            anime_id: matched.anime_id,
            episode_id: matched.episode_id,
            number: matched.number(),
            anime_title: &matched.anime_title,
            episode_title: &matched.episode_title,
            image: "",
        })
        .unwrap();
        // Known now by its fingerprint, under Misaka's new ids.
        let again = custom::match_video("renamed.mkv", MD5, 100)
            .unwrap()
            .unwrap();
        assert_eq!(
            (again.anime_id, again.episode_id),
            (-137, -25_000_137_010_002)
        );
        assert_eq!(again.image_url, "https://img/137.jpg");
        // Details and danmaku of negative ids come from the server.
        let details = erika_dandanplay::details(-137).unwrap();
        assert_eq!(
            (details.anime_id, details.episodes[0].episode_id),
            (-137, -25_000_137_010_002)
        );
        let (json, count) = erika_dandanplay::comments(-25_000_137_010_002).unwrap();
        assert_eq!(count, 1);
        assert!(json.contains("弹幕 25000137010002"));
        assert_eq!(custom::search("测试").unwrap()[0].anime_id, -137);
        custom::forget(MD5, 100).unwrap();
        assert_eq!(custom::match_video("renamed.mkv", MD5, 100).unwrap(), None);
        // A wrong key says so.
        custom::set_server(Some(format!("{address}/wrong")));
        assert!(
            custom::match_video("x.mkv", MD5, 100)
                .unwrap_err()
                .message
                .contains("密钥")
        );
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn season_warmer_enriches_bangumi_preserves_relay_path_and_warms_images() {
    use std::sync::{Arc as StdArc, Mutex as StdMutex};

    let warmed_requests: StdArc<StdMutex<Vec<(String, Option<String>)>>> =
        StdArc::new(StdMutex::new(Vec::new()));
    let warmed_log = StdArc::clone(&warmed_requests);
    let bgm_paths: StdArc<StdMutex<Vec<String>>> = StdArc::new(StdMutex::new(Vec::new()));
    let bgm_log = StdArc::clone(&bgm_paths);

    let mock_upstream = Router::new()
        .route(
            "/dandan/public/season",
            get(|| async {
                axum::Json(json!({
                    "success": true,
                    "bangumiList": [{
                        "animeId": 20001,
                        "animeTitle": "初始标题",
                        "summary": "dandan summary",
                        "isRestricted": false
                    }]
                }))
            }),
        )
        .route(
            "/dandan/public/details/20001",
            get(|| async {
                axum::Json(json!({
                    "success": true,
                    "bangumi": {
                        "animeId": 20001,
                        "animeTitle": "初始标题",
                        "type": "tvseries",
                        "bangumiUrl": "https://bgm.tv/subject/55555",
                        "summary": "详细简介",
                        "titles": [],
                        "seasons": [],
                        "episodes": []
                    }
                }))
            }),
        )
        .route(
            "/_bgm_relay/api/v0/subjects/55555",
            get(move |headers: HeaderMap| {
                let bgm_log = StdArc::clone(&bgm_log);
                async move {
                    let ua = headers
                        .get(header::USER_AGENT)
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or_default()
                        .to_string();
                    bgm_log.lock().unwrap().push(ua);
                    axum::Json(json!({
                        "id": 55555,
                        "name": "Original Bangumi Title",
                        "name_cn": "精确中文名",
                        "date": "2026-10-05",
                        "images": {
                            "large": "http://lain.bgm.tv/pic/cover/l/ab/cd/55555.jpg",
                            "medium": "http://lain.bgm.tv/pic/cover/m/ab/cd/55555.jpg"
                        },
                        "rating": { "score": 8.7 },
                        "summary": "Bangumi 简介"
                    }))
                }
            }),
        )
        .route(
            "/3/configuration",
            get(|| async {
                axum::Json(json!({
                    "images": {
                        "secure_base_url": "https://image.tmdb.org/t/p/",
                        "poster_sizes": ["w342", "w500", "original"],
                        "backdrop_sizes": ["w1280", "original"],
                        "logo_sizes": ["w300", "original"],
                        "still_sizes": ["w300", "original"]
                    }
                }))
            }),
        )
        .route(
            "/3/search/tv",
            get(|Query(q): Query<HashMap<String, String>>| async move {
                let query = q.get("query").map(String::as_str).unwrap_or_default();
                let results = if query == "精确中文名" {
                    json!([{
                        "id": 99001,
                        "name": "精确中文名",
                        "original_name": "Original Bangumi Title",
                        "first_air_date": "2026-10-05"
                    }])
                } else {
                    json!([])
                };
                axum::Json(json!({ "page": 1, "total_pages": 1, "results": results }))
            }),
        )
        .route(
            "/3/tv/99001",
            get(|| async {
                axum::Json(json!({
                    "id": 99001,
                    "name": "精确中文名",
                    "original_name": "Original Bangumi Title",
                    "original_language": "ja",
                    "first_air_date": "2026-10-05",
                    "overview": "TMDB 简介",
                    "poster_path": "/work_poster.jpg",
                    "backdrop_path": "/work_backdrop.jpg",
                    "seasons": [{
                        "id": 99002,
                        "season_number": 1,
                        "name": "第 1 季",
                        "air_date": "2026-10-05",
                        "poster_path": "/season_poster.jpg"
                    }]
                }))
            }),
        )
        .route(
            "/3/tv/99001/images",
            get(|| async {
                axum::Json(json!({
                    "id": 99001,
                    "posters": [{"file_path": "/work_poster.jpg", "iso_639_1": "ja", "width": 1000}],
                    "backdrops": [{"file_path": "/work_backdrop.jpg", "iso_639_1": null, "width": 1920}],
                    "logos": []
                }))
            }),
        )
        .route(
            "/erika/img/{*rest}",
            get(move |Path(rest): Path<String>, headers: HeaderMap| {
                let warmed_log = StdArc::clone(&warmed_log);
                async move {
                    let host = headers
                        .get(header::HOST)
                        .and_then(|v| v.to_str().ok())
                        .map(str::to_string);
                    warmed_log.lock().unwrap().push((rest, host));
                    "img-bytes"
                }
            }),
        );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, mock_upstream).await.unwrap();
    });

    let mut gateway = Gateway::new(
        "secret".into(),
        format!("http://{addr}/misaka"),
        Store::in_memory(),
    );
    gateway.metadata = metadata::Metadata::new(
        &format!("http://{addr}/3/"),
        Some("tmdb-token".into()),
        None,
    )
    .unwrap();
    let gateway = Arc::new(gateway);

    let client = reqwest::Client::new();
    let ddp_base = format!("http://{addr}/dandan");
    let bgm_base = format!("http://{addr}/_bgm_relay/api/");
    let warm_base = format!("http://{addr}/erika/img/");

    season::warm_once_with(
        Arc::clone(&gateway),
        &client,
        &ddp_base,
        "43.142.85.190",
        &bgm_base,
        Some(&warm_base),
    )
    .await;

    let bundle_raw = gateway.metadata.season_bundle_bytes("zh-CN");
    let bundle_json: Value = serde_json::from_slice(&bundle_raw).unwrap();
    let item = &bundle_json["data"]["items"][0];
    assert_eq!(item["anime_id"], 20001);
    assert_eq!(item["bangumi"]["subject_id"], 55555);
    assert_eq!(item["bangumi"]["name_cn"], "精确中文名");
    assert_eq!(
        item["bangumi"]["image_url"],
        "https://lain.bgm.tv/pic/cover/l/ab/cd/55555.jpg"
    );
    assert_eq!(item["bangumi"]["rating"], 8.7);
    assert!(
        bgm_paths
            .lock()
            .unwrap()
            .iter()
            .any(|ua| ua.starts_with("AimesSoft/Erika/"))
    );

    // Wait briefly for the spawned background image warming requests to complete.
    for _ in 0..40 {
        if warmed_requests.lock().unwrap().len() >= 6 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    let warmed = warmed_requests.lock().unwrap().clone();
    for expected in [
        "tmdb/w342/work_poster.jpg",
        "tmdb/w500/work_poster.jpg",
        "tmdb/w342/season_poster.jpg",
        "tmdb/w500/season_poster.jpg",
        "tmdb/w1280/work_backdrop.jpg",
        "bgm/pic/cover/l/ab/cd/55555.jpg",
    ] {
        assert!(
            warmed
                .iter()
                .any(|(path, host)| path == expected && host.as_deref() == Some("43.142.85.190")),
            "missing warmed image {expected} in {warmed:?}"
        );
    }

    server.abort();
}

#[test]
fn detail_cache_trims_entries_above_2200_down_to_latest_2000() {
    let store = Store::in_memory();
    for i in 1..=2201 {
        store.save_detail_entry(
            &format!("tv:{i}:zh-CN:s=1:m=false"),
            &format!("{{\"i\":{i}}}"),
        );
    }
    assert!(store.detail_entry("tv:1:zh-CN:s=1:m=false", 3600).is_none());
    assert!(
        store
            .detail_entry("tv:201:zh-CN:s=1:m=false", 3600)
            .is_none()
    );
    assert_eq!(
        store
            .detail_entry("tv:202:zh-CN:s=1:m=false", 3600)
            .as_deref(),
        Some("{\"i\":202}")
    );
    assert_eq!(
        store
            .detail_entry("tv:2201:zh-CN:s=1:m=false", 3600)
            .as_deref(),
        Some("{\"i\":2201}")
    );
}

#[test]
fn collect_warm_urls_includes_logo_with_original_for_svg_and_w500_for_raster() {
    use erika_catalog::{
        Kind, ProviderRef,
        artwork::{self, ArtworkKind},
        tmdb::{SeasonBundleItem, parse_work},
    };
    let tv_ref = ProviderRef::tmdb(Kind::Tv, 77).unwrap();
    let mut work = parse_work(
        Kind::Tv,
        77,
        &json!({
            "id": 77,
            "name": "Logo测试",
            "poster_path": "/p.jpg",
            "seasons": [{"id": 771, "season_number": 1, "name": "第 1 季"}]
        }),
    )
    .unwrap();
    work.node.artwork.logo = artwork::path_asset(&tv_ref, ArtworkKind::Logo, "/logo.svg");
    let item_svg = SeasonBundleItem {
        anime_id: 1,
        work: work.clone(),
        season: None,
        subjects: Vec::new(),
        summary: String::new(),
        bangumi: None,
    };
    let urls_svg = season::collect_warm_urls(&[item_svg], "http://127.0.0.1/erika/img/");
    assert!(urls_svg.contains(&"http://127.0.0.1/erika/img/tmdb/original/logo.svg".to_string()));

    work.node.artwork.logo = artwork::path_asset(&tv_ref, ArtworkKind::Logo, "/logo.png");
    let item_png = SeasonBundleItem {
        anime_id: 1,
        work,
        season: None,
        subjects: Vec::new(),
        summary: String::new(),
        bangumi: None,
    };
    let urls_png = season::collect_warm_urls(&[item_png], "http://127.0.0.1/erika/img/");
    assert!(urls_png.contains(&"http://127.0.0.1/erika/img/tmdb/w500/logo.png".to_string()));
}

#[tokio::test]
async fn detail_endpoint_uses_append_to_response_caches_6h_validates_params_and_warms_images() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc as StdArc, Mutex as StdMutex};

    let tmdb_calls = StdArc::new(AtomicUsize::new(0));
    let tmdb_calls_ref = StdArc::clone(&tmdb_calls);
    let append_queries: StdArc<StdMutex<Vec<(String, String)>>> =
        StdArc::new(StdMutex::new(Vec::new()));
    let append_queries_ref = StdArc::clone(&append_queries);
    let warmed_requests: StdArc<StdMutex<Vec<String>>> = StdArc::new(StdMutex::new(Vec::new()));
    let warmed_log = StdArc::clone(&warmed_requests);

    let mock_upstream = Router::new()
        .route(
            "/3/tv/300",
            get(move |Query(q): Query<HashMap<String, String>>| {
                let tmdb_calls = StdArc::clone(&tmdb_calls_ref);
                let append_queries = StdArc::clone(&append_queries_ref);
                async move {
                    tmdb_calls.fetch_add(1, Ordering::SeqCst);
                    append_queries.lock().unwrap().push((
                        q.get("append_to_response").cloned().unwrap_or_default(),
                        q.get("include_image_language").cloned().unwrap_or_default(),
                    ));
                    axum::Json(json!({
                        "id": 300,
                        "name": "聚合详情测试",
                        "original_name": "Detail Test",
                        "original_language": "ja",
                        "overview": "详情简介",
                        "seasons": [
                            {"id": 3001, "season_number": 1, "name": "第 1 季"},
                            {"id": 3002, "season_number": 2, "name": "第 2 季"}
                        ],
                        "images": {
                            "posters": [{"file_path": "/poster.jpg", "iso_639_1": "ja", "width": 1000}],
                            "backdrops": [{"file_path": "/backdrop.jpg", "iso_639_1": null, "width": 1920}],
                            "logos": [{"file_path": "/logo.svg", "iso_639_1": "ja", "width": 500}]
                        },
                        "episode_groups": { "results": [] },
                        "season/1": {
                            "id": 3001,
                            "name": "第 1 季",
                            "season_number": 1,
                            "episodes": [
                                {"id": 3101, "name": "E1", "season_number": 1, "episode_number": 1, "still_path": "/s1.jpg", "show_id": 300},
                                {"id": 3102, "name": "E2", "season_number": 1, "episode_number": 2, "still_path": "/s2.jpg", "show_id": 300},
                                {"id": 3103, "name": "E3", "season_number": 1, "episode_number": 3, "still_path": "/s3.jpg", "show_id": 300},
                                {"id": 3104, "name": "E4", "season_number": 1, "episode_number": 4, "still_path": "/s4.jpg", "show_id": 300},
                                {"id": 3105, "name": "E5", "season_number": 1, "episode_number": 5, "still_path": "/s5.jpg", "show_id": 300},
                                {"id": 3106, "name": "E6", "season_number": 1, "episode_number": 6, "still_path": "/s6.jpg", "show_id": 300},
                                {"id": 3107, "name": "E7", "season_number": 1, "episode_number": 7, "still_path": "/s7.jpg", "show_id": 300}
                            ]
                        }
                    }))
                }
            }),
        )
        .route(
            "/erika/img/{*rest}",
            get(move |Path(rest): Path<String>| {
                let warmed_log = StdArc::clone(&warmed_log);
                async move {
                    warmed_log.lock().unwrap().push(rest);
                    "ok"
                }
            }),
        );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let upstream_addr = listener.local_addr().unwrap();
    let upstream_server = tokio::spawn(async move {
        axum::serve(listener, mock_upstream).await.unwrap();
    });

    let mut gateway = Gateway::new(
        "secret".into(),
        format!("http://{upstream_addr}/misaka"),
        Store::in_memory(),
    );
    gateway.metadata = metadata::Metadata::new(
        &format!("http://{upstream_addr}/3/"),
        Some("tmdb-token".into()),
        None,
    )
    .unwrap();
    gateway
        .metadata
        .set_img_warm_base(Some(format!("http://{upstream_addr}/erika/img/")));
    let gateway = Arc::new(gateway);

    let gw_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let gw_addr = gw_listener.local_addr().unwrap();
    let gw_app = app(Arc::clone(&gateway));
    let gw_server = tokio::spawn(async move {
        axum::serve(gw_listener, gw_app).await.unwrap();
    });

    let client = reqwest::Client::new();
    // Invalid queries and paths must be rejected with 400.
    for bad in [
        format!("http://{gw_addr}/metadata/v1/detail/person/300"),
        format!("http://{gw_addr}/metadata/v1/detail/tv/0"),
        format!("http://{gw_addr}/metadata/v1/detail/movie/300?season=1"),
        format!("http://{gw_addr}/metadata/v1/detail/tv/300?season=10001"),
        format!("http://{gw_addr}/metadata/v1/detail/tv/300?merge_seasons=yes"),
        format!("http://{gw_addr}/metadata/v1/detail/tv/300?api_key=stolen"),
        format!("http://{gw_addr}/metadata/v1/detail/tv/300?language=zh-CN&language=en-US"),
    ] {
        let resp = client.get(&bad).send().await.unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "{bad}");
    }

    // First call hits TMDB once with append_to_response and populates 6h detail_cache.
    let url = format!("http://{gw_addr}/metadata/v1/detail/tv/300?language=zh-CN&season=1");
    let first = client.get(&url).send().await.unwrap();
    assert_eq!(first.status(), StatusCode::OK);
    assert_eq!(
        first
            .headers()
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("public, max-age=300")
    );
    let first_json: Value = first.json().await.unwrap();
    assert_eq!(first_json["schema_version"], 1);
    assert_eq!(first_json["data"]["work"]["node"]["title"], "聚合详情测试");
    assert_eq!(
        first_json["data"]["work"]["node"]["artwork"]["logo"]["file_path"],
        "/logo.svg"
    );
    assert_eq!(
        first_json["data"]["season"]["episodes"]
            .as_array()
            .unwrap()
            .len(),
        7
    );
    assert_eq!(tmdb_calls.load(Ordering::SeqCst), 1);
    let queries = append_queries.lock().unwrap().clone();
    assert_eq!(queries[0].0, "images,episode_groups,season/1");
    assert!(
        queries[0].1.contains("zh") && queries[0].1.contains("ja") && queries[0].1.contains("null")
    );

    // Second call hits 6h SQLite detail_cache even if in-memory cache is cleared.
    assert!(
        gateway
            .store
            .detail_entry("tv:300:zh-CN:s=1:m=false", 6 * 3600)
            .is_some()
    );
    let second = client.get(&url).send().await.unwrap();
    assert_eq!(second.status(), StatusCode::OK);
    let second_json: Value = second.json().await.unwrap();
    assert_eq!(second_json["data"], first_json["data"]);
    assert_eq!(tmdb_calls.load(Ordering::SeqCst), 1);

    // Wait briefly for async streaming image warming: poster w500, backdrop w1280, logo original, 6 stills w300 (not 7th).
    for _ in 0..40 {
        if warmed_requests.lock().unwrap().len() >= 9 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    let warmed = warmed_requests.lock().unwrap().clone();
    for expected in [
        "tmdb/w500/poster.jpg",
        "tmdb/w1280/backdrop.jpg",
        "tmdb/original/logo.svg",
        "tmdb/w300/s1.jpg",
        "tmdb/w300/s2.jpg",
        "tmdb/w300/s3.jpg",
        "tmdb/w300/s4.jpg",
        "tmdb/w300/s5.jpg",
        "tmdb/w300/s6.jpg",
    ] {
        assert!(
            warmed.contains(&expected.to_string()),
            "missing {expected} in {warmed:?}"
        );
    }
    assert!(!warmed.contains(&"tmdb/w300/s7.jpg".to_string()));

    gw_server.abort();
    upstream_server.abort();
}

#[tokio::test]
async fn season_warmer_prefills_detail_cache_and_warms_logo_and_first_6_stills() {
    use std::sync::{Arc as StdArc, Mutex as StdMutex};

    let warmed_requests: StdArc<StdMutex<Vec<String>>> = StdArc::new(StdMutex::new(Vec::new()));
    let warmed_log = StdArc::clone(&warmed_requests);

    let mock_upstream = Router::new()
        .route(
            "/dandan/public/season",
            get(|| async {
                axum::Json(json!({
                    "success": true,
                    "bangumiList": [{
                        "animeId": 20002,
                        "animeTitle": "预热详情番",
                        "summary": "dandan summary",
                        "isRestricted": false
                    }]
                }))
            }),
        )
        .route(
            "/dandan/public/details/20002",
            get(|| async {
                axum::Json(json!({
                    "success": true,
                    "bangumi": {
                        "animeId": 20002,
                        "animeTitle": "预热详情番",
                        "type": "tvseries",
                        "summary": "详细简介",
                        "titles": [],
                        "seasons": [{"airDate": "2026-10-05"}],
                        "episodes": [],
                        "onlineDatabases": [{"name": "TMDB", "url": "https://www.themoviedb.org/tv/99002"}]
                    }
                }))
            }),
        )
        .route(
            "/3/configuration",
            get(|| async {
                axum::Json(json!({
                    "images": {
                        "secure_base_url": "https://image.tmdb.org/t/p/",
                        "poster_sizes": ["w342", "w500", "original"],
                        "backdrop_sizes": ["w1280", "original"],
                        "logo_sizes": ["w300", "w500", "original"],
                        "still_sizes": ["w300", "original"]
                    }
                }))
            }),
        )
        .route(
            "/3/tv/99002",
            get(|| async {
                axum::Json(json!({
                    "id": 99002,
                    "name": "预热详情番",
                    "original_language": "ja",
                    "first_air_date": "2026-10-05",
                    "overview": "简介",
                    "seasons": [{
                        "id": 99021,
                        "season_number": 1,
                        "name": "第 1 季",
                        "air_date": "2026-10-05"
                    }],
                    "images": {
                        "posters": [{"file_path": "/p2.jpg", "iso_639_1": "ja", "width": 1000}],
                        "backdrops": [{"file_path": "/b2.jpg", "iso_639_1": null, "width": 1920}],
                        "logos": [{"file_path": "/l2.png", "iso_639_1": "ja", "width": 500}]
                    },
                    "episode_groups": {"results": []},
                    "season/1": {
                        "id": 99021,
                        "name": "第 1 季",
                        "season_number": 1,
                        "episodes": [
                            {"id": 1, "name": "E1", "season_number": 1, "episode_number": 1, "still_path": "/ep1.jpg", "show_id": 99002},
                            {"id": 2, "name": "E2", "season_number": 1, "episode_number": 2, "still_path": "/ep2.jpg", "show_id": 99002},
                            {"id": 3, "name": "E3", "season_number": 1, "episode_number": 3, "still_path": "/ep3.jpg", "show_id": 99002},
                            {"id": 4, "name": "E4", "season_number": 1, "episode_number": 4, "still_path": "/ep4.jpg", "show_id": 99002},
                            {"id": 5, "name": "E5", "season_number": 1, "episode_number": 5, "still_path": "/ep5.jpg", "show_id": 99002},
                            {"id": 6, "name": "E6", "season_number": 1, "episode_number": 6, "still_path": "/ep6.jpg", "show_id": 99002},
                            {"id": 7, "name": "E7", "season_number": 1, "episode_number": 7, "still_path": "/ep7.jpg", "show_id": 99002}
                        ]
                    }
                }))
            }),
        )
        .route(
            "/3/tv/99002/images",
            get(|| async {
                axum::Json(json!({
                    "id": 99002,
                    "posters": [{"file_path": "/p2.jpg", "iso_639_1": "ja", "width": 1000}],
                    "backdrops": [{"file_path": "/b2.jpg", "iso_639_1": null, "width": 1920}],
                    "logos": [{"file_path": "/l2.png", "iso_639_1": "ja", "width": 500}]
                }))
            }),
        )
        .route(
            "/erika/img/{*rest}",
            get(move |Path(rest): Path<String>| {
                let warmed_log = StdArc::clone(&warmed_log);
                async move {
                    warmed_log.lock().unwrap().push(rest);
                    "ok"
                }
            }),
        );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, mock_upstream).await.unwrap();
    });

    let mut gateway = Gateway::new(
        "secret".into(),
        format!("http://{addr}/misaka"),
        Store::in_memory(),
    );
    gateway.metadata = metadata::Metadata::new(
        &format!("http://{addr}/3/"),
        Some("tmdb-token".into()),
        None,
    )
    .unwrap();
    let gateway = Arc::new(gateway);

    let client = reqwest::Client::new();
    let ddp_base = format!("http://{addr}/dandan");
    let bgm_base = format!("http://{addr}/_bgm_relay/api/");
    let warm_base = format!("http://{addr}/erika/img/");

    season::warm_once_with(
        Arc::clone(&gateway),
        &client,
        &ddp_base,
        "43.142.85.190",
        &bgm_base,
        Some(&warm_base),
    )
    .await;

    assert!(
        gateway
            .store
            .detail_entry("tv:99002:zh-CN:s=1:m=false", 6 * 3600)
            .is_some()
    );

    for _ in 0..40 {
        if warmed_requests.lock().unwrap().len() >= 10 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    let warmed = warmed_requests.lock().unwrap().clone();
    for expected in [
        "tmdb/w500/l2.png",
        "tmdb/w300/ep1.jpg",
        "tmdb/w300/ep2.jpg",
        "tmdb/w300/ep3.jpg",
        "tmdb/w300/ep4.jpg",
        "tmdb/w300/ep5.jpg",
        "tmdb/w300/ep6.jpg",
    ] {
        assert!(
            warmed.contains(&expected.to_string()),
            "missing {expected} in {warmed:?}"
        );
    }
    assert!(!warmed.contains(&"tmdb/w300/ep7.jpg".to_string()));

    server.abort();
}
