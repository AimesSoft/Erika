//! Anonymous, read-only metadata gateway. The TMDB credential never leaves this
//! process and is never sent to Bangumi. Fixed paths/parameters, bounded cache/body/concurrency and rates;
//! neither account cookies nor client-supplied upstream URLs are forwarded.
use axum::extract::{Path, RawQuery, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use erika_catalog::{
    Kind,
    artwork::{self, Artwork, ArtworkKind},
    tmdb::{self, DetailBundle},
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::Semaphore;

use crate::store::Store;

const MAX_BODY: usize = 8 * 1024 * 1024;
const MAX_CACHE: usize = 32 * 1024 * 1024;
const CACHE_TTL: Duration = Duration::from_secs(3600);
pub(crate) const DETAIL_CACHE_TTL_SECS: i64 = 6 * 3600;
const WARM_IMAGE_CONCURRENCY: usize = 4;
const WARM_URL_CACHE_LIMIT: usize = 5000;

struct Cached {
    at: Instant,
    bytes: Vec<u8>,
}
struct Inner {
    base: reqwest::Url,
    bangumi: reqwest::Url,
    bearer: Option<String>,
    key: Option<String>,
    client: reqwest::Client,
    cache: Mutex<HashMap<String, Cached>>,
    seasons: Mutex<HashMap<String, Vec<u8>>>,
    detail_fallback: Mutex<HashMap<String, (Instant, String)>>,
    store: Mutex<Option<Store>>,
    img_warm_base: Mutex<Option<String>>,
    warmed_urls: Mutex<HashSet<String>>,
    warm_slots: Semaphore,
    rates: Mutex<HashMap<String, (Instant, u32)>>,
    slots: Semaphore,
}
#[derive(Clone)]
pub struct Metadata(Arc<Inner>);
impl Default for Metadata {
    fn default() -> Self {
        Self::new("https://api.themoviedb.org/3/", None, None).expect("valid TMDB endpoint")
    }
}
impl Metadata {
    pub fn new(
        base: &str,
        bearer: Option<String>,
        key: Option<String>,
    ) -> Result<Self, &'static str> {
        let base = reqwest::Url::parse(base).map_err(|_| "invalid TMDB endpoint")?;
        let local = matches!(base.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
        if (base.scheme() != "https" && !(local && base.scheme() == "http"))
            || !base.username().is_empty()
            || base.password().is_some()
            || base.query().is_some()
            || base.fragment().is_some()
            || !base.path().ends_with('/')
        {
            return Err(
                "TMDB endpoint must be HTTPS (or loopback for tests), without credentials or query",
            );
        }
        let clean = |value: Option<String>| value.filter(|v| !v.trim().is_empty());
        let img_warm_base = std::env::var("IMG_WARM_BASE_URL")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());
        Ok(Self(Arc::new(Inner {
            base,
            bangumi: reqwest::Url::parse("https://next.bgm.tv/p1/")
                .expect("fixed public Bangumi URL"),
            bearer: clean(bearer),
            key: clean(key),
            client: reqwest::Client::builder()
                .timeout(Duration::from_secs(18))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .map_err(|_| "HTTP client failed")?,
            cache: Mutex::default(),
            seasons: Mutex::default(),
            detail_fallback: Mutex::default(),
            store: Mutex::default(),
            img_warm_base: Mutex::new(img_warm_base),
            warmed_urls: Mutex::default(),
            warm_slots: Semaphore::new(WARM_IMAGE_CONCURRENCY),
            rates: Mutex::default(),
            slots: Semaphore::new(8),
        })))
    }
    pub fn set_store(&self, store: Store) {
        *self.0.store.lock().unwrap_or_else(|p| p.into_inner()) = Some(store);
    }
    pub fn set_img_warm_base(&self, base: Option<String>) {
        let cleaned = base.map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        *self
            .0
            .img_warm_base
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = cleaned;
    }
    pub fn configured(&self) -> bool {
        self.0.bearer.is_some() || self.0.key.is_some()
    }
    pub fn set_season_bundle(&self, language: &str, bundle: &erika_catalog::tmdb::SeasonBundle) {
        let fetched_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        if let Ok(bytes) = serde_json::to_vec(
            &json!({"schema_version": 1, "fetched_at": fetched_at, "data": bundle}),
        ) {
            self.0
                .seasons
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .insert(language.into(), bytes);
        }
    }
    pub fn season_bundle_bytes(&self, language: &str) -> Vec<u8> {
        if let Some(bytes) = self
            .0
            .seasons
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(language)
            .cloned()
        {
            return bytes;
        }
        let fetched_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        serde_json::to_vec(&json!({
            "schema_version": 1,
            "fetched_at": fetched_at,
            "data": erika_catalog::tmdb::SeasonBundle::default(),
        }))
        .unwrap_or_default()
    }
    pub async fn tmdb_data(&self, path: &str, query: &[(&str, &str)]) -> Option<Value> {
        let encoded = url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(query.iter().copied())
            .finish();
        let route = route(path, &encoded).ok()?;
        let bytes = self.request(route).await.ok()?;
        let envelope: Value = serde_json::from_slice(&bytes).ok()?;
        envelope.get("data").cloned()
    }
    async fn tmdb_fetch(&self, path: &str, query: &[(&str, &str)]) -> Result<Value, Failure> {
        let mut args = BTreeMap::new();
        for (key, value) in query {
            args.insert((*key).to_string(), (*value).to_string());
        }
        let bytes = self
            .request(Route {
                upstream: Upstream::Tmdb,
                path: path.to_string(),
                query: args,
            })
            .await?;
        let envelope: Value = serde_json::from_slice(&bytes).map_err(|_| Failure::upstream())?;
        envelope.get("data").cloned().ok_or_else(Failure::upstream)
    }
    pub(crate) fn detail_cache_key(
        kind: Kind,
        id: u64,
        language: &str,
        season: Option<u32>,
        merge_seasons: bool,
    ) -> String {
        format!(
            "{}:{id}:{language}:s={}:m={merge_seasons}",
            kind.as_str(),
            season.map_or_else(|| "none".to_string(), |n| n.to_string())
        )
    }
    pub(crate) fn cached_detail(&self, cache_key: &str) -> Option<String> {
        let store = self
            .0
            .store
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        if let Some(store) = store {
            return store.detail_entry(cache_key, DETAIL_CACHE_TTL_SECS);
        }
        let ttl = Duration::from_secs(DETAIL_CACHE_TTL_SECS as u64);
        let mut fallback = self
            .0
            .detail_fallback
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        fallback.retain(|_, (at, _)| at.elapsed() < ttl);
        fallback.get(cache_key).map(|(_, payload)| payload.clone())
    }
    fn save_detail(&self, cache_key: &str, payload: &str) {
        let store = self
            .0
            .store
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        if let Some(store) = store {
            store.save_detail_entry(cache_key, payload);
            return;
        }
        let ttl = Duration::from_secs(DETAIL_CACHE_TTL_SECS as u64);
        let mut fallback = self
            .0
            .detail_fallback
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        fallback.retain(|_, (at, _)| at.elapsed() < ttl);
        if fallback.len() >= 128
            && !fallback.contains_key(cache_key)
            && let Some(oldest) = fallback
                .iter()
                .min_by_key(|(_, (at, _))| *at)
                .map(|(k, _)| k.clone())
        {
            fallback.remove(&oldest);
        }
        fallback.insert(cache_key.to_string(), (Instant::now(), payload.to_string()));
    }
    pub(crate) fn collect_detail_warm_urls(
        bundle: &DetailBundle,
        img_warm_base: &str,
    ) -> Vec<String> {
        let base = img_warm_base.trim_end_matches('/');
        if base.is_empty() {
            return Vec::new();
        }
        let mut urls = Vec::new();
        let mut seen = HashSet::new();
        let mut push_url = |url: String| {
            if seen.insert(url.clone()) {
                urls.push(url);
            }
        };
        if let Some(poster) = &bundle.work.node.artwork.poster
            && artwork::valid_path(&poster.file_path)
        {
            push_url(format!("{base}/tmdb/w500{}", poster.file_path));
        }
        if let Some(backdrop) = &bundle.work.node.artwork.backdrop
            && artwork::valid_path(&backdrop.file_path)
        {
            push_url(format!("{base}/tmdb/w1280{}", backdrop.file_path));
        }
        if let Some(logo) = &bundle.work.node.artwork.logo
            && artwork::valid_path(&logo.file_path)
        {
            let size = if logo.file_path.ends_with(".svg") {
                "original"
            } else {
                "w500"
            };
            push_url(format!("{base}/tmdb/{size}{}", logo.file_path));
        }
        if let Some(season) = &bundle.season {
            for episode in season.episodes.iter().take(6) {
                if let Some(still) = &episode.artwork.still
                    && artwork::valid_path(&still.file_path)
                {
                    push_url(format!("{base}/tmdb/w300{}", still.file_path));
                }
            }
        }
        urls
    }
    fn warm_detail_images(&self, bundle: &DetailBundle) {
        let base = self
            .0
            .img_warm_base
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        let Some(base) = base else {
            return;
        };
        let candidates = Self::collect_detail_warm_urls(bundle, &base);
        if candidates.is_empty() {
            return;
        }
        let pending: Vec<String> = {
            let mut guard = self.0.warmed_urls.lock().unwrap_or_else(|p| p.into_inner());
            if guard.len() >= WARM_URL_CACHE_LIMIT {
                guard.clear();
            }
            candidates
                .into_iter()
                .filter(|url| {
                    if guard.len() >= WARM_URL_CACHE_LIMIT {
                        false
                    } else {
                        guard.insert(url.clone())
                    }
                })
                .collect()
        };
        if pending.is_empty() {
            return;
        }
        let service = self.clone();
        tokio::spawn(async move {
            let mut set = tokio::task::JoinSet::new();
            for url in pending {
                let svc = service.clone();
                set.spawn(async move {
                    let Ok(_permit) = svc.0.warm_slots.acquire().await else {
                        return;
                    };
                    let Ok(mut resp) = svc
                        .0
                        .client
                        .get(&url)
                        .header(header::HOST, "43.142.85.190")
                        .send()
                        .await
                    else {
                        return;
                    };
                    while let Ok(Some(_)) = resp.chunk().await {}
                });
            }
            while set.join_next().await.is_some() {}
        });
    }
    pub(crate) async fn fetch_and_cache_detail(
        &self,
        kind: Kind,
        id: u64,
        language: &str,
        requested_season: Option<u32>,
        merge_seasons: bool,
    ) -> Result<(DetailBundle, String), Failure> {
        let append = match (kind, requested_season) {
            (Kind::Tv, Some(n)) => format!("images,episode_groups,season/{n}"),
            (Kind::Tv, None) => "images,episode_groups".to_string(),
            (Kind::Movie, _) => "images".to_string(),
            _ => return Err(Failure::bad()),
        };
        let initial_langs = artwork::languages(language, "ja");
        let initial_langs_param = initial_langs.join(",");
        let work_path = format!("{}/{id}", kind.as_str());
        let body = self
            .tmdb_fetch(
                &work_path,
                &[
                    ("language", language),
                    ("append_to_response", &append),
                    ("include_image_language", &initial_langs_param),
                ],
            )
            .await?;
        let mut work = tmdb::parse_work(kind, id, &body).map_err(|_| Failure::upstream())?;
        let reference = work.node.reference.clone().ok_or_else(Failure::upstream)?;

        if kind == Kind::Tv
            && work
                .seasons
                .iter()
                .filter(|s| s.season_number.is_some_and(|n| n > 0))
                .count()
                <= 1
        {
            let groups = match body
                .get("episode_groups")
                .filter(|v| v.get("results").is_some())
            {
                Some(v) => Some(v.clone()),
                None => self
                    .tmdb_fetch(&format!("tv/{id}/episode_groups"), &[])
                    .await
                    .ok(),
            };
            if let Some(group_id) = groups.as_ref().and_then(tmdb::choose_seasons_group)
                && let Ok(group_body) = self
                    .tmdb_fetch(
                        &format!("tv/episode_group/{group_id}"),
                        &[("language", language)],
                    )
                    .await
            {
                let _ = work.apply_episode_group(&group_body);
            }
        }

        let mut parsed_images = body
            .get("images")
            .and_then(|v| v.as_object())
            .and_then(|obj| {
                let mut cloned = Value::Object(obj.clone());
                if cloned.get("id").is_none() {
                    cloned["id"] = json!(id);
                }
                artwork::parse_images(&reference, &cloned).ok()
            });
        let orig = work.node.original_language.trim().to_string();
        let orig_tag = orig
            .split(['-', '_'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        let needs_extra_images = parsed_images.as_ref().is_none_or(Vec::is_empty)
            || (!orig_tag.is_empty()
                && orig_tag.len() == 2
                && orig_tag.bytes().all(|c| c.is_ascii_alphabetic())
                && !initial_langs.contains(&orig_tag));

        let same_language = language
            .split('-')
            .next()
            .is_some_and(|lang| lang.eq_ignore_ascii_case(&orig));
        let need_zh_tw = work.node.overview.is_empty()
            && !orig.is_empty()
            && language.eq_ignore_ascii_case("zh-CN");
        let need_orig_overview = work.node.overview.is_empty()
            && !orig.is_empty()
            && !same_language
            && orig.len() <= 16
            && orig.bytes().all(|c| c.is_ascii_alphabetic() || c == b'-');

        let split_season = if kind == Kind::Tv {
            requested_season.and_then(|n| {
                work.split_seasons
                    .iter()
                    .find(|s| s.node.season_number == Some(n))
                    .cloned()
            })
        } else {
            None
        };
        let appended_season = if kind == Kind::Tv && split_season.is_none() {
            if let Some(n) = requested_season {
                if !work.seasons.iter().any(|s| s.season_number == Some(n)) {
                    return Err(Failure::bad());
                }
                body.get(&format!("season/{n}"))
                    .and_then(|v| tmdb::parse_season(&work, n, v).ok())
            } else {
                None
            }
        } else {
            None
        };
        let need_season_fetch = kind == Kind::Tv
            && requested_season.is_some()
            && split_season.is_none()
            && appended_season.is_none();

        let img_langs = artwork::languages(language, &orig).join(",");
        let img_path = format!("{}/{id}/images", kind.as_str());

        let (extra_images_res, zh_tw_res, orig_res, season_res, merged_res) = tokio::join!(
            async {
                if !needs_extra_images {
                    return None;
                }
                let first = self
                    .tmdb_fetch(
                        &img_path,
                        &[
                            ("language", language),
                            ("include_image_language", &img_langs),
                        ],
                    )
                    .await
                    .ok()
                    .and_then(|v| artwork::parse_images(&reference, &v).ok())
                    .unwrap_or_default();
                if !first.is_empty() {
                    return Some(first);
                }
                self.tmdb_fetch(&img_path, &[])
                    .await
                    .ok()
                    .and_then(|v| artwork::parse_images(&reference, &v).ok())
            },
            async {
                if !need_zh_tw {
                    return None;
                }
                self.tmdb_fetch(&work_path, &[("language", "zh-TW")])
                    .await
                    .ok()
                    .and_then(|v| tmdb::parse_work(kind, id, &v).ok())
            },
            async {
                if !need_orig_overview {
                    return None;
                }
                self.tmdb_fetch(&work_path, &[("language", &orig)])
                    .await
                    .ok()
                    .and_then(|v| tmdb::parse_work(kind, id, &v).ok())
            },
            async {
                if !need_season_fetch {
                    return Ok(None);
                }
                let n = requested_season.expect("checked Some");
                let sb = self
                    .tmdb_fetch(&format!("tv/{id}/season/{n}"), &[("language", language)])
                    .await?;
                tmdb::parse_season(&work, n, &sb)
                    .map(Some)
                    .map_err(|_| Failure::upstream())
            },
            async {
                if kind != Kind::Tv || !merge_seasons || !work.split_seasons.is_empty() {
                    return Vec::new();
                }
                let regular_numbers: Vec<u32> = work
                    .seasons
                    .iter()
                    .filter_map(|s| s.season_number.filter(|n| *n > 0))
                    .collect();
                if regular_numbers.len() <= 1 {
                    return Vec::new();
                }
                let mut set = tokio::task::JoinSet::new();
                for n in regular_numbers.into_iter().take(12) {
                    if Some(n) == requested_season {
                        continue;
                    }
                    let svc = self.clone();
                    let lang = language.to_string();
                    let work_snapshot = work.clone();
                    set.spawn(async move {
                        let sb = svc
                            .tmdb_fetch(&format!("tv/{id}/season/{n}"), &[("language", &lang)])
                            .await
                            .ok()?;
                        tmdb::parse_season(&work_snapshot, n, &sb).ok()
                    });
                }
                let mut collected = Vec::new();
                while let Some(res) = set.join_next().await {
                    if let Ok(Some(s)) = res {
                        collected.push(s);
                    }
                }
                collected.sort_by_key(|s| s.node.season_number);
                collected
            }
        );

        if let Some(extra) = extra_images_res
            && !extra.is_empty()
        {
            parsed_images = Some(extra);
        }
        if let Some(parsed) = parsed_images.filter(|imgs| !imgs.is_empty()) {
            let preferred = artwork::languages(language, &work.node.original_language);
            let original_preferred =
                artwork::logo_languages(language, &work.node.original_language);
            work.node.artwork.refresh(Artwork {
                poster: artwork::choose(&parsed, ArtworkKind::Poster, &original_preferred, 780),
                backdrop: artwork::choose(&parsed, ArtworkKind::Backdrop, &preferred, 1920),
                logo: artwork::choose(&parsed, ArtworkKind::Logo, &original_preferred, 640),
                still: None,
            });
        }
        if let Some(chinese) = zh_tw_res {
            if !chinese.node.overview.is_empty() {
                work.node.overview = chinese.node.overview;
            }
            for season in &mut work.seasons {
                if season.overview.is_empty()
                    && let Some(found) = chinese
                        .seasons
                        .iter()
                        .find(|s| s.season_number == season.season_number)
                {
                    season.overview.clone_from(&found.overview);
                }
            }
        }
        if work.node.overview.is_empty()
            && let Some(original) = orig_res
        {
            work.original_overview = original.node.overview;
        }
        if !merged_res.is_empty() {
            work.split_seasons = merged_res;
        }
        let season = match season_res {
            Ok(Some(fetched)) => Some(fetched),
            Ok(None) => split_season.or(appended_season),
            Err(err) => return Err(err),
        };

        let bundle = DetailBundle { work, season };
        bundle.validate().map_err(|_| Failure::upstream())?;
        let payload = serde_json::to_string(&bundle).map_err(|_| Failure::upstream())?;
        let cache_key = Self::detail_cache_key(kind, id, language, requested_season, merge_seasons);
        self.save_detail(&cache_key, &payload);
        Ok((bundle, payload))
    }
    pub fn router(self) -> Router {
        Router::new()
            .route("/metadata/v1/{*path}", get(metadata).options(preflight))
            .with_state(self)
    }
    fn allow(&self, headers: &HeaderMap) -> bool {
        // X-Real-IP must be set/overwritten by the loopback reverse proxy.
        // The global bucket still bounds callers forging their own device IDs.
        let ip = headers
            .get("x-real-ip")
            .and_then(|v| v.to_str().ok())
            .filter(|v| v.len() <= 64)
            .unwrap_or("unknown");
        let mut rates = self.0.rates.lock().unwrap_or_else(|p| p.into_inner());
        rates.retain(|_, (at, _)| at.elapsed() < Duration::from_secs(60));
        if rates.len() >= 10000 && !rates.contains_key(ip) {
            return false;
        }
        let mut allowed = true;
        // A device opening the season calendar resolves about a hundred shows
        // at once (search, details, images); answers are cached for an hour.
        for (key, limit) in [("global", 1200), (ip, 600)] {
            let (_, count) = rates.entry(key.into()).or_insert((Instant::now(), 0));
            *count = count.saturating_add(1);
            allowed &= *count <= limit;
        }
        allowed
    }
    async fn request(&self, route: Route) -> Result<Vec<u8>, Failure> {
        let cache_key = format!(
            "{:?}:{}?{}",
            route.upstream,
            route.path,
            serde_json::to_string(&route.query).unwrap_or_default()
        );
        if let Some(cached) = self
            .0
            .cache
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&cache_key)
            .filter(|entry| entry.at.elapsed() < CACHE_TTL)
        {
            return Ok(cached.bytes.clone());
        }
        // Queue briefly for an upstream slot instead of refusing a burst.
        let _permit = tokio::time::timeout(Duration::from_secs(8), self.0.slots.acquire())
            .await
            .map_err(|_| Failure::busy())?
            .map_err(|_| Failure::busy())?;
        let base = match route.upstream {
            Upstream::Tmdb => &self.0.base,
            Upstream::Bangumi => &self.0.bangumi,
        };
        let url = base.join(&route.path).map_err(|_| Failure::bad())?;
        let mut request = self
            .0
            .client
            .get(url)
            .query(&route.query)
            .header(header::ACCEPT, "application/json");
        match route.upstream {
            Upstream::Tmdb => {
                if let Some(token) = &self.0.bearer {
                    request = request.bearer_auth(token);
                } else if let Some(key) = &self.0.key {
                    request = request.query(&[("api_key", key)]);
                } else {
                    return Err(Failure::disabled());
                }
            }
            Upstream::Bangumi => {
                request = request.header(
                    header::USER_AGENT,
                    format!(
                        "AimesSoft/Erika/{} (https://github.com/AimesSoft/Erika)",
                        env!("CARGO_PKG_VERSION")
                    ),
                );
            }
        }
        let mut response = request.send().await.map_err(|_| Failure::upstream())?;
        let status = response.status();
        if !status.is_success() {
            return Err(match status.as_u16() {
                404 => Failure {
                    status: StatusCode::NOT_FOUND,
                    code: "not_found",
                    retry: None,
                },
                429 => Failure {
                    status: StatusCode::TOO_MANY_REQUESTS,
                    code: "rate_limited",
                    retry: response
                        .headers()
                        .get(header::RETRY_AFTER)
                        .and_then(|v| v.to_str().ok())
                        .and_then(|v| v.parse().ok())
                        .map(|n: u64| n.min(3600))
                        .or(Some(60)),
                },
                _ => Failure::upstream(),
            });
        }
        if response
            .content_length()
            .is_some_and(|n| n > MAX_BODY as u64)
        {
            return Err(Failure::upstream());
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| Failure::upstream())? {
            if bytes.len() + chunk.len() > MAX_BODY {
                return Err(Failure::upstream());
            }
            bytes.extend_from_slice(&chunk);
        }
        let data: Value = serde_json::from_slice(&bytes).map_err(|_| Failure::upstream())?;
        if !data.is_object() || data.get("success") == Some(&Value::Bool(false)) {
            return Err(Failure::upstream());
        }
        let bytes = serde_json::to_vec(&json!({"schema_version":1,"fetched_at":SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs(),"data":data})).map_err(|_| Failure::upstream())?;
        let mut cache = self.0.cache.lock().unwrap_or_else(|p| p.into_inner());
        cache.retain(|_, entry| entry.at.elapsed() < CACHE_TTL);
        let mut occupied: usize = cache.values().map(|v| v.bytes.len()).sum();
        while occupied + bytes.len() > MAX_CACHE || cache.len() >= 1024 {
            let oldest = cache
                .iter()
                .min_by_key(|(_, v)| v.at)
                .map(|(key, _)| key.clone());
            let Some(oldest) = oldest else {
                break;
            };
            if let Some(removed) = cache.remove(&oldest) {
                occupied = occupied.saturating_sub(removed.bytes.len());
            }
        }
        cache.insert(
            cache_key,
            Cached {
                at: Instant::now(),
                bytes: bytes.clone(),
            },
        );
        Ok(bytes)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Upstream {
    Tmdb,
    Bangumi,
}
#[derive(Debug, PartialEq, Eq)]
struct Route {
    upstream: Upstream,
    path: String,
    query: BTreeMap<String, String>,
}
#[derive(Debug)]
pub(crate) struct Failure {
    status: StatusCode,
    code: &'static str,
    retry: Option<u64>,
}
impl Failure {
    fn bad() -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            code: "invalid_request",
            retry: None,
        }
    }
    fn busy() -> Self {
        Self {
            status: StatusCode::TOO_MANY_REQUESTS,
            code: "rate_limited",
            retry: Some(60),
        }
    }
    fn disabled() -> Self {
        Self {
            status: StatusCode::SERVICE_UNAVAILABLE,
            code: "not_configured",
            retry: Some(60),
        }
    }
    fn upstream() -> Self {
        Self {
            status: StatusCode::BAD_GATEWAY,
            code: "unavailable",
            retry: Some(30),
        }
    }
}
impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let mut response = (
            self.status,
            Json(json!({"schema_version":1,"error":{"code":self.code,"retry_after":self.retry}})),
        )
            .into_response();
        if let Some(retry) = self.retry {
            response.headers_mut().insert(
                header::RETRY_AFTER,
                HeaderValue::from_str(&retry.to_string()).unwrap(),
            );
        }
        cors(response)
    }
}
fn cors(mut response: Response) -> Response {
    response.headers_mut().insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    response.headers_mut().insert(
        header::ACCESS_CONTROL_EXPOSE_HEADERS,
        HeaderValue::from_static("Retry-After"),
    );
    response
}
async fn preflight() -> Response {
    let mut response = StatusCode::NO_CONTENT.into_response();
    response.headers_mut().insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("GET, OPTIONS"),
    );
    response.headers_mut().insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static("Accept, Content-Type"),
    );
    cors(response)
}
async fn metadata(
    State(service): State<Metadata>,
    Path(path): Path<String>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Response {
    if !service.allow(&headers) {
        return Failure::busy().into_response();
    }
    if path == "capabilities" {
        return cors(Json(json!({"schema_version":1,"data":{"tmdb":service.configured(),"images":service.configured(),"season":service.configured(),"bangumi_reviews":true,"credentials_required":false}})).into_response());
    }
    if path == "season" {
        if !service.configured() {
            return Failure::disabled().into_response();
        }
        let mut language = String::from("zh-CN");
        for (key, value) in
            url::form_urlencoded::parse(query.as_deref().unwrap_or_default().as_bytes())
        {
            if key != "language"
                || value.is_empty()
                || value.len() > 16
                || !value.bytes().all(|c| c.is_ascii_alphabetic() || c == b'-')
            {
                return Failure::bad().into_response();
            }
            language = value.into_owned();
        }
        let mut response = service.season_bundle_bytes(&language).into_response();
        response.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        response.headers_mut().insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("public, max-age=300"),
        );
        return cors(response);
    }
    if path == "detail" || path.starts_with("detail/") {
        if !service.configured() {
            return Failure::disabled().into_response();
        }
        let (kind, id, language, season, merge_seasons) =
            match parse_detail_request(&path, query.as_deref().unwrap_or_default()) {
                Ok(parsed) => parsed,
                Err(error) => return error.into_response(),
            };
        let cache_key = Metadata::detail_cache_key(kind, id, &language, season, merge_seasons);
        if let Some(payload) = service.cached_detail(&cache_key)
            && let Ok(data) = serde_json::from_str::<Value>(&payload)
        {
            return json_envelope_response(&data);
        }
        return match service
            .fetch_and_cache_detail(kind, id, &language, season, merge_seasons)
            .await
        {
            Ok((bundle, _)) => {
                service.warm_detail_images(&bundle);
                match serde_json::to_value(&bundle) {
                    Ok(data) => json_envelope_response(&data),
                    Err(_) => Failure::upstream().into_response(),
                }
            }
            Err(error) => error.into_response(),
        };
    }
    let route = match route(&path, query.as_deref().unwrap_or_default()) {
        Ok(route) => route,
        Err(error) => return error.into_response(),
    };
    if route.upstream == Upstream::Tmdb && !service.configured() {
        return Failure::disabled().into_response();
    }
    match service.request(route).await {
        Ok(bytes) => {
            let mut response = bytes.into_response();
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            );
            response.headers_mut().insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=300"),
            );
            cors(response)
        }
        Err(error) => error.into_response(),
    }
}
fn json_envelope_response(data: &Value) -> Response {
    let fetched_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let Ok(bytes) = serde_json::to_vec(&json!({
        "schema_version": 1,
        "fetched_at": fetched_at,
        "data": data,
    })) else {
        return Failure::upstream().into_response();
    };
    let mut response = bytes.into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=300"),
    );
    cors(response)
}
fn parse_detail_request(
    path: &str,
    query: &str,
) -> Result<(Kind, u64, String, Option<u32>, bool), Failure> {
    if path.len() > 256 || query.len() > 2048 {
        return Err(Failure::bad());
    }
    let pieces: Vec<_> = path.split('/').collect();
    let ["detail", kind_str, id_str] = pieces.as_slice() else {
        return Err(Failure::bad());
    };
    let kind = match *kind_str {
        "tv" => Kind::Tv,
        "movie" => Kind::Movie,
        _ => return Err(Failure::bad()),
    };
    if !positive(id_str) {
        return Err(Failure::bad());
    }
    let id: u64 = id_str.parse().map_err(|_| Failure::bad())?;
    let mut args = BTreeMap::new();
    for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
        if args.insert(key.into_owned(), value.into_owned()).is_some() {
            return Err(Failure::bad());
        }
    }
    if args
        .keys()
        .any(|key| !matches!(key.as_str(), "language" | "season" | "merge_seasons"))
    {
        return Err(Failure::bad());
    }
    let language = match args.get("language") {
        Some(value) => {
            if value.is_empty()
                || value.len() > 16
                || !value.bytes().all(|c| c.is_ascii_alphabetic() || c == b'-')
            {
                return Err(Failure::bad());
            }
            value.clone()
        }
        None => "zh-CN".to_string(),
    };
    let season = match args.get("season") {
        Some(value) => {
            if kind != Kind::Tv || !position(value) {
                return Err(Failure::bad());
            }
            Some(value.parse::<u32>().map_err(|_| Failure::bad())?)
        }
        None => None,
    };
    let merge_seasons = match args.get("merge_seasons").map(String::as_str) {
        None | Some("0" | "false") => false,
        Some("1" | "true") => true,
        Some(_) => return Err(Failure::bad()),
    };
    Ok((kind, id, language, season, merge_seasons))
}
fn positive(value: &str) -> bool {
    value.parse::<u64>().is_ok_and(|n| n > 0) && value.bytes().all(|c| c.is_ascii_digit())
}
fn position(value: &str) -> bool {
    value.parse::<u32>().is_ok_and(|n| n <= 10000) && value.bytes().all(|c| c.is_ascii_digit())
}
fn hex_group_id(value: &str) -> bool {
    value.len() == 24
        && value
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}
fn route(path: &str, query: &str) -> Result<Route, Failure> {
    if path.len() > 256 || query.len() > 2048 {
        return Err(Failure::bad());
    }
    let mut args = BTreeMap::new();
    for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
        if args.insert(key.into_owned(), value.into_owned()).is_some() {
            return Err(Failure::bad());
        }
    }
    let pieces: Vec<_> = path.split('/').collect();
    if let ["bangumi", "subjects", id, "comments"] = pieces.as_slice() {
        if !positive(id) || !args.is_empty() {
            return Err(Failure::bad());
        }
        return Ok(Route {
            upstream: Upstream::Bangumi,
            path: format!("subjects/{id}/comments"),
            query: BTreeMap::from([("limit".into(), "20".into()), ("offset".into(), "0".into())]),
        });
    }
    let (upstream, allowed): (String, &[&str]) = match pieces.as_slice() {
        ["search"] => {
            let kind = args
                .remove("kind")
                .filter(|s| matches!(s.as_str(), "tv" | "movie"))
                .ok_or_else(Failure::bad)?;
            let title = args
                .get("query")
                .filter(|s| {
                    !s.trim().is_empty() && s.len() <= 512 && !s.chars().any(char::is_control)
                })
                .ok_or_else(Failure::bad)?;
            let _ = title;
            if let Some(year) = args.get("year") {
                if !year
                    .parse::<u16>()
                    .is_ok_and(|y| (1800..=2200).contains(&y))
                {
                    return Err(Failure::bad());
                }
            }
            if let Some(page) = args.get("page") {
                if !page.parse::<u32>().is_ok_and(|p| (1..=500).contains(&p)) {
                    return Err(Failure::bad());
                }
            }
            (
                format!("search/{kind}"),
                &["query", "year", "language", "page"],
            )
        }
        ["tmdb", "images", "configuration"] => ("configuration".into(), &[]),
        ["tmdb", kind @ ("tv" | "movie"), id] if positive(id) => {
            (format!("{kind}/{id}"), &["language"])
        }
        ["tmdb", kind @ ("tv" | "movie"), id, "images"] if positive(id) => (
            format!("{kind}/{id}/images"),
            &["language", "include_image_language"],
        ),
        ["tmdb", "tv", id, "seasons", number] if positive(id) && position(number) => {
            (format!("tv/{id}/season/{number}"), &["language"])
        }
        ["tmdb", "tv", id, "seasons", number, "images"] if positive(id) && position(number) => (
            format!("tv/{id}/season/{number}/images"),
            &["language", "include_image_language"],
        ),
        ["tmdb", "tv", id, "episode_groups"] if positive(id) => {
            (format!("tv/{id}/episode_groups"), &[])
        }
        ["tmdb", "tv", "episode_group", id] if hex_group_id(id) => {
            (format!("tv/episode_group/{id}"), &["language"])
        }
        ["tmdb", "find"] => {
            let source = args
                .remove("source")
                .filter(|s| matches!(s.as_str(), "imdb_id" | "tvdb_id" | "wikidata_id"))
                .ok_or_else(Failure::bad)?;
            let id = args
                .remove("id")
                .filter(|s| {
                    !s.is_empty() && s.len() <= 64 && s.bytes().all(|c| c.is_ascii_alphanumeric())
                })
                .ok_or_else(Failure::bad)?;
            args.insert("external_source".into(), source);
            (format!("find/{id}"), &["external_source", "language"])
        }
        _ => return Err(Failure::bad()),
    };
    if args.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(Failure::bad());
    }
    if let Some(language) = args.get("language") {
        if language.is_empty()
            || language.len() > 16
            || !language
                .bytes()
                .all(|c| c.is_ascii_alphabetic() || c == b'-')
        {
            return Err(Failure::bad());
        }
    }
    if let Some(languages) = args.get_mut("include_image_language") {
        let mut values: Vec<_> = languages
            .split(',')
            .map(|v| v.trim().to_ascii_lowercase())
            .collect();
        if values.is_empty()
            || values.len() > 8
            || values.iter().any(|v| {
                v != "null" && (v.len() != 2 || !v.bytes().all(|c| c.is_ascii_alphabetic()))
            })
        {
            return Err(Failure::bad());
        }
        values.sort();
        values.dedup();
        *languages = values.join(",");
    }
    // Adult content isn't silently enabled by clients; requests stay in the
    // application's existing public catalogue policy.
    if upstream.starts_with("search/") {
        args.insert("include_adult".into(), "false".into());
    }
    Ok(Route {
        upstream: Upstream::Tmdb,
        path: upstream,
        query: args,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn whitelist_has_types_specials_languages_and_no_open_proxy() {
        assert_eq!(
            route("tmdb/tv/1/seasons/0", "language=zh-CN").unwrap().path,
            "tv/1/season/0"
        );
        assert_eq!(
            route(
                "tmdb/movie/1/images",
                "include_image_language=zh,ja,en,null,zh"
            )
            .unwrap()
            .query["include_image_language"],
            "en,ja,null,zh"
        );
        for (path, query) in [
            ("https://evil.invalid/", ""),
            ("tmdb/tv/../1", ""),
            ("tmdb/tv/1", "api_key=stolen"),
            ("search", "kind=tv&query=A&query=B"),
            ("tmdb/tv/1/images", "url=http://localhost/private"),
            ("tmdb/find", "source=bangumi&id=1"),
        ] {
            assert!(route(path, query).is_err(), "{path}: {query}");
        }
    }
    #[test]
    fn disabled_metadata_does_not_require_an_account_or_leak_credentials() {
        let metadata = Metadata::default();
        assert!(!metadata.configured());
        assert!(Metadata::new("http://public.example/3/", Some("secret".into()), None).is_err());
        assert!(Metadata::new("https://user:secret@example.com/3/", None, None).is_err());
    }
    #[tokio::test]
    async fn browser_reviews_use_a_fixed_public_route_without_any_credentials() {
        let upstream = Router::new().route(
            "/p1/subjects/9/comments",
            get(|headers: HeaderMap, RawQuery(query): RawQuery| async move {
                assert!(!headers.contains_key(header::AUTHORIZATION));
                assert!(!headers.contains_key(header::COOKIE));
                assert!(!headers.contains_key("x-appid"));
                assert_eq!(query.as_deref(), Some("limit=20&offset=0"));
                Json(json!({"data":[]}))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, upstream).await.unwrap();
        });
        let mut service = Metadata::default();
        Arc::get_mut(&mut service.0).unwrap().bangumi =
            reqwest::Url::parse(&format!("http://{addr}/p1/")).unwrap();
        assert!(!service.configured());
        let mut headers = HeaderMap::new();
        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_static("Bearer client-test"),
        );
        headers.insert(header::COOKIE, HeaderValue::from_static("test=private"));
        let response = metadata(
            State(service.clone()),
            Path("bangumi/subjects/9/comments".into()),
            RawQuery(None),
            headers.clone(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], "*");
        let bytes = axum::body::to_bytes(response.into_body(), MAX_BODY)
            .await
            .unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&bytes).unwrap()["data"],
            json!({"data":[]})
        );
        assert!(!String::from_utf8_lossy(&bytes).contains("private"));
        service.0.cache.lock().unwrap().clear();
        Arc::get_mut(&mut service.0).unwrap().bearer = Some("server-tmdb-test".into());
        assert!(
            service
                .request(route("bangumi/subjects/9/comments", "").unwrap())
                .await
                .is_ok()
        );
        for path in [
            "bangumi/subjects/0/comments",
            "bangumi/subjects/../comments",
            "bangumi/subjects/9/collection",
        ] {
            assert!(route(path, "").is_err());
        }
        for query in ["url=http://localhost/private", "limit=500", "token=secret"] {
            assert!(route("bangumi/subjects/9/comments", query).is_err());
        }
        let options = preflight().await;
        assert_eq!(
            options.headers()[header::ACCESS_CONTROL_ALLOW_METHODS],
            "GET, OPTIONS"
        );
        server.abort();
    }

    #[tokio::test]
    async fn requests_are_cached_and_credentials_stay_upstream() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let calls = Arc::new(AtomicUsize::new(0));
        let counted = calls.clone();
        let upstream = Router::new().route(
            "/3/tv/9",
            get(move |headers: HeaderMap| {
                let counted = counted.clone();
                async move {
                    assert_eq!(headers[header::AUTHORIZATION], "Bearer server-only-test");
                    counted.fetch_add(1, Ordering::SeqCst);
                    Json(json!({"id":9,"name":"作品","seasons":[]}))
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            axum::serve(listener, upstream).await.unwrap();
        });
        let service = Metadata::new(
            &format!("http://{addr}/3/"),
            Some("server-only-test".into()),
            None,
        )
        .unwrap();
        let first = service
            .request(route("tmdb/tv/9", "language=zh-CN").unwrap())
            .await
            .unwrap();
        let second = service
            .request(route("tmdb/tv/9", "language=zh-CN").unwrap())
            .await
            .unwrap();
        assert_eq!(first, second);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(
            !String::from_utf8(first)
                .unwrap()
                .contains("server-only-test")
        );
        server.abort();
    }
}
