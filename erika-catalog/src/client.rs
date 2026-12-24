//! Read-only metadata transport. Native requests run off the engine thread;
//! browser requests use fetch rather than a blocking native HTTP shim.
use crate::{Kind, ProviderRef, artwork, tmdb};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    InvalidPayload,
    NotFound,
    Ambiguous,
    Unauthorized,
    RateLimited,
    Unavailable,
    Conflict,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Error {
    pub code: ErrorCode,
    pub message: String,
    pub retry_after: Option<u64>,
}
pub type Result<T> = std::result::Result<T, Error>;
impl Error {
    pub fn invalid(message: &str) -> Self {
        Self {
            code: ErrorCode::InvalidPayload,
            message: message.into(),
            retry_after: None,
        }
    }
    pub fn unavailable() -> Self {
        Self {
            code: ErrorCode::Unavailable,
            message: "暂时连不上媒体资料服务".into(),
            retry_after: None,
        }
    }
    pub fn conflict(message: &str) -> Self {
        Self {
            code: ErrorCode::Conflict,
            message: message.into(),
            retry_after: None,
        }
    }
    fn status(status: u16, retry_after: Option<u64>) -> Self {
        let (code, message) = match status {
            400 => (ErrorCode::InvalidPayload, "元数据请求参数不正确"),
            401 | 403 => (ErrorCode::Unauthorized, "媒体资料服务暂不可访问"),
            404 => (ErrorCode::NotFound, "没有找到这条媒体资料"),
            429 => (ErrorCode::RateLimited, "媒体资料请求过于频繁，稍后重试"),
            _ => (ErrorCode::Unavailable, "媒体资料服务暂不可用"),
        };
        Self {
            code,
            message: message.into(),
            retry_after,
        }
    }
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.message.fmt(f)
    }
}
impl std::error::Error for Error {}

#[derive(Clone, Debug)]
pub struct Client {
    base: url::Url,
    pub language: String,
}
impl Client {
    /// Same built-in host as Erika's recognition service; no user account or
    /// client-side TMDB key is required. Deployment exposes this read-only route.
    pub fn built_in(language: &str) -> Result<Self> {
        Self::new("http://43.142.85.190/erika/metadata/v1/", language)
    }
    /// base is the application's trusted gateway root, ending in /metadata/v1/.
    pub fn new(base: &str, language: &str) -> Result<Self> {
        let base = url::Url::parse(&format!("{}/", base.trim_end_matches('/')))
            .map_err(|_| Error::invalid("元数据服务地址不正确"))?;
        if !matches!(base.scheme(), "https" | "http")
            || base.host_str().is_none()
            || !base.username().is_empty()
            || base.password().is_some()
            || base.query().is_some()
            || base.fragment().is_some()
        {
            return Err(Error::invalid("元数据服务地址不正确"));
        }
        if language.len() > 16
            || !language
                .bytes()
                .all(|c| c.is_ascii_alphabetic() || c == b'-')
        {
            return Err(Error::invalid("资料语言不正确"));
        }
        Ok(Self {
            base,
            language: language.into(),
        })
    }
    /// Whether this client targets a local loopback test/mock endpoint.
    pub fn is_loopback(&self) -> bool {
        matches!(
            self.base.host_str(),
            Some("127.0.0.1" | "localhost" | "::1" | "[::1]")
        )
    }
    pub async fn get(&self, path: &str, query: &[(&str, String)]) -> Result<Value> {
        if path.starts_with('/')
            || path.contains("..")
            || path.contains(":")
            || path.contains('?')
            || path.contains('#')
        {
            return Err(Error::invalid("元数据请求路径不正确"));
        }
        let mut url = self
            .base
            .join(path)
            .map_err(|_| Error::invalid("元数据请求路径不正确"))?;
        url.query_pairs_mut()
            .extend_pairs(query.iter().map(|(key, value)| (*key, value.as_str())));
        let body = fetch(url.as_str()).await?;
        if body["schema_version"].as_u64() != Some(1) {
            return Err(Error::invalid("媒体资料服务版本不兼容"));
        }
        body.get("data")
            .cloned()
            .ok_or_else(|| Error::invalid("媒体资料响应缺少内容"))
    }
    pub async fn search(
        &self,
        kind: Kind,
        query: &str,
        year: Option<u16>,
        page: u32,
    ) -> Result<tmdb::SearchPage> {
        self.search_with_language(kind, query, year, page, &self.language)
            .await
    }
    pub async fn search_with_language(
        &self,
        kind: Kind,
        query: &str,
        year: Option<u16>,
        page: u32,
        language: &str,
    ) -> Result<tmdb::SearchPage> {
        if !matches!(kind, Kind::Tv | Kind::Movie)
            || query.trim().is_empty()
            || query.len() > 512
            || !(1..=500).contains(&page)
            || language.is_empty()
            || language.len() > 16
            || !language
                .bytes()
                .all(|c| c.is_ascii_alphabetic() || c == b'-')
        {
            return Err(Error::invalid("搜索参数不正确"));
        }
        let mut params = vec![
            ("kind", kind.as_str().into()),
            ("query", query.trim().into()),
            ("language", language.into()),
            ("page", page.to_string()),
        ];
        if let Some(year) = year {
            params.push(("year", year.to_string()));
        }
        tmdb::parse_search(kind, &self.get("search", &params).await?)
    }
    pub async fn work(&self, reference: &ProviderRef) -> Result<tmdb::Work> {
        reference.validate()?;
        if reference.provider != crate::Provider::Tmdb
            || !matches!(reference.kind, Kind::Tv | Kind::Movie)
        {
            return Err(Error::invalid("需要TMDB作品标识"));
        }
        let id: u64 = reference
            .id
            .parse()
            .map_err(|_| Error::invalid("作品ID不正确"))?;
        let path = format!("tmdb/{}/{}", reference.kind.as_str(), reference.id);
        let body = self
            .get(&path, &[("language", self.language.clone())])
            .await?;
        tmdb::parse_work(reference.kind, id, &body)
    }
    pub async fn with_episode_groups(&self, mut work: tmdb::Work) -> tmdb::Work {
        if work.node.kind == Kind::Tv
            && work.split_seasons.is_empty()
            && work
                .seasons
                .iter()
                .filter(|s| s.season_number.is_some_and(|n| n > 0))
                .count()
                <= 1
            && let Some(reference) = work.node.reference.as_ref()
            && let Ok(id) = reference.id.parse::<u64>()
            && let Ok(groups) = self.get(&format!("tmdb/tv/{id}/episode_groups"), &[]).await
            && let Some(group_id) = tmdb::choose_seasons_group(&groups)
            && let Ok(group_body) = self
                .get(
                    &format!("tmdb/tv/episode_group/{group_id}"),
                    &[("language", self.language.clone())],
                )
                .await
        {
            let _ = work.apply_episode_group(&group_body);
        }
        work
    }
    pub async fn season(&self, work: &tmdb::Work, number: u32) -> Result<tmdb::Season> {
        let reference = work
            .node
            .reference
            .as_ref()
            .ok_or_else(|| Error::invalid("作品没有TMDB身份"))?;
        if reference.kind != Kind::Tv {
            return Err(Error::invalid("电影没有季"));
        }
        if let Some(split) = work
            .split_seasons
            .iter()
            .find(|s| s.node.season_number == Some(number))
        {
            return Ok(split.clone());
        }
        let body = self
            .get(
                &format!("tmdb/tv/{}/seasons/{number}", reference.id),
                &[("language", self.language.clone())],
            )
            .await?;
        tmdb::parse_season(work, number, &body)
    }
    pub async fn images(&self, work: &tmdb::Work) -> Result<Vec<artwork::Asset>> {
        let reference = work
            .node
            .reference
            .as_ref()
            .ok_or_else(|| Error::invalid("作品没有TMDB身份"))?;
        let path = format!("tmdb/{}/{}/images", reference.kind.as_str(), reference.id);
        let languages = artwork::languages(&self.language, &work.node.original_language).join(",");
        let body = self
            .get(
                &path,
                &[
                    ("language", self.language.clone()),
                    ("include_image_language", languages),
                ],
            )
            .await?;
        let images = artwork::parse_images(reference, &body)?;
        if images.is_empty() {
            return artwork::parse_images(reference, &self.get(&path, &[]).await?);
        }
        Ok(images)
    }
    pub async fn image_configuration(&self) -> Result<artwork::ImageConfiguration> {
        artwork::ImageConfiguration::parse(&self.get("tmdb/images/configuration", &[]).await?)
    }
    pub async fn season_bundle(&self) -> Result<tmdb::SeasonBundle> {
        let body = self
            .get("season", &[("language", self.language.clone())])
            .await?;
        let bundle: tmdb::SeasonBundle =
            serde_json::from_value(body).map_err(|_| Error::invalid("新番缓存响应格式不正确"))?;
        let mut bundle = bundle;
        bundle.items.retain(|item| item.validate().is_ok());
        Ok(bundle)
    }
    pub async fn detail(
        &self,
        reference: &ProviderRef,
        season: Option<u32>,
        merge_seasons: bool,
    ) -> Result<tmdb::DetailBundle> {
        reference.validate()?;
        if reference.provider != crate::Provider::Tmdb
            || !matches!(reference.kind, Kind::Tv | Kind::Movie)
        {
            return Err(Error::invalid("需要TMDB作品标识"));
        }
        if reference.kind == Kind::Movie && season.is_some() {
            return Err(Error::invalid("电影没有季"));
        }
        if season.is_some_and(|n| n > 10000) {
            return Err(Error::invalid("季号不正确"));
        }
        let path = format!("detail/{}/{}", reference.kind.as_str(), reference.id);
        let mut params = vec![("language", self.language.clone())];
        if let Some(n) = season {
            params.push(("season", n.to_string()));
        }
        if merge_seasons {
            params.push(("merge_seasons", "1".into()));
        }
        match self.get(&path, &params).await {
            Ok(body) => {
                let bundle: tmdb::DetailBundle = serde_json::from_value(body)
                    .map_err(|_| Error::invalid("媒体详情响应格式不正确"))?;
                bundle.validate()?;
                return Ok(bundle);
            }
            Err(err) if matches!(err.code, ErrorCode::NotFound | ErrorCode::InvalidPayload) => {}
            Err(err) => return Err(err),
        }
        let mut work = self.with_artwork(self.work(reference).await?).await;
        let season_detail = match season {
            Some(n) if work.node.kind == Kind::Tv => Some(self.season(&work, n).await?),
            _ => None,
        };
        if merge_seasons && work.node.kind == Kind::Tv && work.split_seasons.is_empty() {
            let regular_numbers: Vec<u32> = work
                .seasons
                .iter()
                .filter_map(|s| s.season_number.filter(|n| *n > 0))
                .collect();
            if regular_numbers.len() > 1 {
                for n in regular_numbers.into_iter().take(12) {
                    if Some(n) == season {
                        continue;
                    }
                    if let Ok(extra) = self.season(&work, n).await {
                        work.split_seasons.push(extra);
                    }
                }
                work.split_seasons.sort_by_key(|s| s.node.season_number);
            }
        }
        let bundle = tmdb::DetailBundle {
            work,
            season: season_detail,
        };
        bundle.validate()?;
        Ok(bundle)
    }
    pub async fn with_artwork(&self, work: tmdb::Work) -> tmdb::Work {
        let mut work = self.with_episode_groups(work).await;
        if let Ok(images) = self.images(&work).await {
            let preferred = artwork::languages(&self.language, &work.node.original_language);
            let original_preferred =
                artwork::logo_languages(&self.language, &work.node.original_language);
            work.node.artwork.refresh(artwork::Artwork {
                poster: artwork::choose(
                    &images,
                    artwork::ArtworkKind::Poster,
                    &original_preferred,
                    780,
                ),
                backdrop: artwork::choose(
                    &images,
                    artwork::ArtworkKind::Backdrop,
                    &preferred,
                    780,
                ),
                logo: artwork::choose(
                    &images,
                    artwork::ArtworkKind::Logo,
                    &original_preferred,
                    640,
                ),
                still: None,
            });
        }
        let orig = work.node.original_language.trim().to_string();
        if work.node.overview.is_empty()
            && !orig.is_empty()
            && let Some(reference) = work.node.reference.clone()
            && let Ok(id) = reference.id.parse::<u64>()
        {
            let path = format!("tmdb/{}/{}", reference.kind.as_str(), reference.id);
            if self.language.eq_ignore_ascii_case("zh-CN")
                && let Ok(zh_tw) = self.get(&path, &[("language", "zh-TW".into())]).await
                && let Ok(chinese) = tmdb::parse_work(reference.kind, id, &zh_tw)
            {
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
            let same_language = self
                .language
                .split('-')
                .next()
                .is_some_and(|lang| lang.eq_ignore_ascii_case(&orig));
            if work.node.overview.is_empty()
                && !same_language
                && orig.len() <= 16
                && orig.bytes().all(|c| c.is_ascii_alphabetic() || c == b'-')
                && let Ok(fallback) = self.get(&path, &[("language", orig)]).await
                && let Ok(original) = tmdb::parse_work(reference.kind, id, &fallback)
            {
                work.original_overview = original.node.overview;
            }
        }
        work
    }

    /// Fetch the `en-US` title for a TMDB work when verifying whether a Latin
    /// filename agrees with a recognized work whose aliases only listed CJK or
    /// Romaji names.
    pub async fn english_title(&self, reference: &ProviderRef) -> Option<String> {
        if reference.provider != crate::Provider::Tmdb
            || !matches!(reference.kind, Kind::Tv | Kind::Movie)
        {
            return None;
        }
        let id = reference.id.parse::<u64>().ok()?;
        let path = format!("tmdb/{}/{}", reference.kind.as_str(), reference.id);
        let value = self
            .get(&path, &[("language", "en-US".into())])
            .await
            .ok()?;
        let en = tmdb::parse_work(reference.kind, id, &value).ok()?;
        let title = en.node.title.trim();
        (!title.is_empty()).then(|| title.to_owned())
    }
}

const MAX_RESPONSE: usize = 8 * 1024 * 1024;
async fn fetch(url: &str) -> Result<Value> {
    let response = crate::http::get(
        url,
        &[("Accept", "application/json")],
        Duration::from_secs(20),
        MAX_RESPONSE,
        false,
    )
    .await?;
    if response.status != 200 {
        return Err(Error::status(response.status, response.retry_after));
    }
    response.json()
}

#[cfg(not(target_arch = "wasm32"))]
mod pool {
    use std::collections::VecDeque;
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::{Condvar, Mutex, OnceLock};
    use std::time::{Duration, Instant};

    type Task = Pin<Box<dyn Future<Output = ()> + Send + 'static>>;

    const MAX_WORKERS: usize = 4;
    const WORKER_STACK_BYTES: usize = 512 * 1024;
    const IDLE_TIMEOUT: Duration = Duration::from_secs(15);

    struct Pool {
        state: Mutex<PoolState>,
        wake: Condvar,
    }

    struct PoolState {
        queue: VecDeque<Task>,
        workers: usize,
        idle: usize,
    }

    static POOL: OnceLock<Pool> = OnceLock::new();

    fn pool() -> &'static Pool {
        POOL.get_or_init(|| Pool {
            state: Mutex::new(PoolState {
                queue: VecDeque::new(),
                workers: 0,
                idle: 0,
            }),
            wake: Condvar::new(),
        })
    }

    pub fn spawn(work: impl Future<Output = ()> + Send + 'static) {
        let pool = pool();
        let mut state = pool
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.queue.push_back(Box::pin(work));
        if state.idle > 0 {
            pool.wake.notify_one();
            return;
        }
        if state.workers < MAX_WORKERS {
            state.workers += 1;
            drop(state);
            let spawn_result = std::thread::Builder::new()
                .name("erika-catalog".into())
                .stack_size(WORKER_STACK_BYTES)
                .spawn(worker_loop);
            if spawn_result.is_err() {
                let mut state = pool
                    .state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                state.workers = state.workers.saturating_sub(1);
            }
        }
    }

    fn worker_loop() {
        let pool = pool();
        loop {
            let task = {
                let mut state = pool
                    .state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                loop {
                    if let Some(task) = state.queue.pop_front() {
                        break Some(task);
                    }
                    state.idle += 1;
                    let (guard, timeout) = pool
                        .wake
                        .wait_timeout(state, IDLE_TIMEOUT)
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    state = guard;
                    state.idle = state.idle.saturating_sub(1);
                    if let Some(task) = state.queue.pop_front() {
                        break Some(task);
                    }
                    if timeout.timed_out() {
                        state.workers = state.workers.saturating_sub(1);
                        break None;
                    }
                }
            };
            let Some(task) = task else {
                return;
            };
            futures_lite::future::block_on(task);
        }
    }

    type DelayedCallback = Box<dyn FnOnce() + Send + 'static>;

    struct Delayed {
        state: Mutex<DelayedState>,
        wake: Condvar,
    }

    struct DelayedState {
        pending: Vec<(Instant, DelayedCallback)>,
        running: bool,
    }

    static DELAYED: OnceLock<Delayed> = OnceLock::new();

    fn delayed() -> &'static Delayed {
        DELAYED.get_or_init(|| Delayed {
            state: Mutex::new(DelayedState {
                pending: Vec::new(),
                running: false,
            }),
            wake: Condvar::new(),
        })
    }

    /// Run a lightweight non-blocking callback on the dedicated timer thread
    /// once `delay` elapses, without queueing behind the bounded HTTP worker
    /// pool.
    pub fn after(delay: Duration, work: impl FnOnce() + Send + 'static) {
        let d = delayed();
        let mut state = d
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        state.pending.push((Instant::now() + delay, Box::new(work)));
        if state.running {
            d.wake.notify_one();
            return;
        }
        state.running = true;
        drop(state);
        let spawn_result = std::thread::Builder::new()
            .name("erika-catalog-timer".into())
            .stack_size(256 * 1024)
            .spawn(delay_loop);
        if spawn_result.is_err() {
            let mut state = d
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            state.running = false;
        }
    }

    pub fn spawn_after(delay: Duration, work: impl Future<Output = ()> + Send + 'static) {
        if delay.is_zero() {
            spawn(work);
            return;
        }
        after(delay, move || spawn(work));
    }

    fn delay_loop() {
        let d = delayed();
        loop {
            let ready = {
                let mut state = d
                    .state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                loop {
                    let now = Instant::now();
                    let mut due = Vec::new();
                    let mut next: Option<Instant> = None;
                    let mut i = 0;
                    while i < state.pending.len() {
                        if state.pending[i].0 <= now {
                            due.push(state.pending.swap_remove(i).1);
                        } else {
                            let at = state.pending[i].0;
                            next = Some(next.map_or(at, |cur| cur.min(at)));
                            i += 1;
                        }
                    }
                    if !due.is_empty() {
                        break Some(due);
                    }
                    let Some(at) = next else {
                        state.running = false;
                        break None;
                    };
                    let wait = at.saturating_duration_since(now);
                    let (guard, _) = d
                        .wake
                        .wait_timeout(state, wait)
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    state = guard;
                }
            };
            let Some(tasks) = ready else {
                return;
            };
            for task in tasks {
                task();
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn spawn(work: impl std::future::Future<Output = ()> + Send + 'static) {
    pool::spawn(work);
}
#[cfg(not(target_arch = "wasm32"))]
pub fn after(delay: Duration, work: impl FnOnce() + Send + 'static) {
    pool::after(delay, work);
}
#[cfg(not(target_arch = "wasm32"))]
pub fn spawn_after(delay: Duration, work: impl std::future::Future<Output = ()> + Send + 'static) {
    pool::spawn_after(delay, work);
}
#[cfg(target_arch = "wasm32")]
pub fn spawn(work: impl std::future::Future<Output = ()> + 'static) {
    wasm_bindgen_futures::spawn_local(work);
}
#[cfg(target_arch = "wasm32")]
pub fn after(delay: Duration, work: impl FnOnce() + 'static) {
    wasm_bindgen_futures::spawn_local(async move {
        if !delay.is_zero() {
            gloo_timers::future::TimeoutFuture::new(delay.as_millis().min(u32::MAX as u128) as u32)
                .await;
        }
        work();
    });
}
#[cfg(target_arch = "wasm32")]
pub fn spawn_after(delay: Duration, work: impl std::future::Future<Output = ()> + 'static) {
    wasm_bindgen_futures::spawn_local(async move {
        if !delay.is_zero() {
            gloo_timers::future::TimeoutFuture::new(delay.as_millis().min(u32::MAX as u128) as u32)
                .await;
        }
        work.await;
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transport_errors_are_not_empty_catalogues() {
        assert_eq!(Error::status(400, None).code, ErrorCode::InvalidPayload);
        assert_eq!(Error::status(429, Some(60)).code, ErrorCode::RateLimited);
        assert_eq!(Error::status(503, None).code, ErrorCode::Unavailable);
        assert_eq!(Error::status(404, None).code, ErrorCode::NotFound);
        assert!(Client::new("https://user:secret@example.com", "zh-CN").is_err());
        assert!(Client::new("file:///etc/passwd", "zh-CN").is_err());
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn spawn_mock_server(
        handler: impl Fn(&str) -> (u16, String, Value) + Send + Sync + 'static,
    ) -> String {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::sync::Arc;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handler = Arc::new(handler);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let handler = Arc::clone(&handler);
                std::thread::spawn(move || {
                    let mut stream = stream;
                    let mut buf = [0u8; 4096];
                    let Ok(n) = stream.read(&mut buf) else {
                        return;
                    };
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let target = req
                        .lines()
                        .next()
                        .and_then(|l| l.split_whitespace().nth(1))
                        .unwrap_or("/");
                    let (status, extra_headers, body) = handler(target);
                    let json = body.to_string();
                    let reason = match status {
                        200 => "OK",
                        400 => "Bad Request",
                        404 => "Not Found",
                        429 => "Too Many Requests",
                        _ => "Error",
                    };
                    let resp = format!(
                        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{extra_headers}Connection: close\r\n\r\n{json}",
                        json.len()
                    );
                    let _ = stream.write_all(resp.as_bytes());
                });
            }
        });
        format!("http://{addr}/metadata/v1/")
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn detail_falls_back_on_legacy_gateway_and_does_not_swallow_rate_limit() {
        use serde_json::json;
        use std::sync::{Arc, Mutex};

        let seen = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen_legacy = Arc::clone(&seen);
        let legacy_base = spawn_mock_server(move |target| {
            seen_legacy.lock().unwrap().push(target.to_string());
            let path = target.split('?').next().unwrap_or(target);
            match path {
                "/metadata/v1/detail/tv/10" => (
                    400,
                    String::new(),
                    json!({"schema_version":1,"error":{"code":"invalid_request","retry_after":null}}),
                ),
                "/metadata/v1/tmdb/tv/10" => (
                    200,
                    String::new(),
                    json!({
                        "schema_version": 1,
                        "data": {
                            "id": 10,
                            "name": "旧网关番剧",
                            "original_language": "ja",
                            "overview": "简介",
                            "seasons": [
                                {"id": 101, "season_number": 1, "name": "第 1 季"},
                                {"id": 102, "season_number": 2, "name": "第 2 季"}
                            ]
                        }
                    }),
                ),
                "/metadata/v1/tmdb/tv/10/images" => (
                    200,
                    String::new(),
                    json!({
                        "schema_version": 1,
                        "data": {
                            "id": 10,
                            "posters": [{"file_path": "/p.jpg", "iso_639_1": "ja", "width": 800}],
                            "backdrops": [],
                            "logos": []
                        }
                    }),
                ),
                "/metadata/v1/tmdb/tv/10/seasons/1" => (
                    200,
                    String::new(),
                    json!({
                        "schema_version": 1,
                        "data": {
                            "id": 101,
                            "name": "第 1 季",
                            "season_number": 1,
                            "episodes": [{"id": 1001, "name": "E1", "season_number": 1, "episode_number": 1, "show_id": 10}]
                        }
                    }),
                ),
                "/metadata/v1/tmdb/tv/10/seasons/2" => (
                    200,
                    String::new(),
                    json!({
                        "schema_version": 1,
                        "data": {
                            "id": 102,
                            "name": "第 2 季",
                            "season_number": 2,
                            "episodes": [{"id": 1002, "name": "E2", "season_number": 2, "episode_number": 1, "show_id": 10}]
                        }
                    }),
                ),
                _ => (404, String::new(), json!({})),
            }
        });

        let client = Client::new(&legacy_base, "zh-CN").unwrap();
        let tv_ref = ProviderRef::tmdb(Kind::Tv, 10).unwrap();
        let bundle = futures_lite::future::block_on(client.detail(&tv_ref, Some(1), true)).unwrap();
        assert_eq!(bundle.work.node.title, "旧网关番剧");
        assert_eq!(bundle.work.node.artwork.poster.unwrap().file_path, "/p.jpg");
        assert_eq!(bundle.season.as_ref().unwrap().node.season_number, Some(1));
        assert_eq!(bundle.work.split_seasons.len(), 1);
        assert_eq!(bundle.work.split_seasons[0].node.season_number, Some(2));
        assert!(
            seen.lock()
                .unwrap()
                .iter()
                .any(|p| p.starts_with("/metadata/v1/detail/tv/10?"))
        );

        let rate_base = spawn_mock_server(|_| {
            (
                429,
                "Retry-After: 30\r\n".into(),
                json!({"schema_version":1,"error":{"code":"rate_limited","retry_after":30}}),
            )
        });
        let rate_client = Client::new(&rate_base, "zh-CN").unwrap();
        let err = futures_lite::future::block_on(rate_client.detail(&tv_ref, Some(1), false))
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::RateLimited);
        assert_eq!(err.retry_after, Some(30));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn after_runs_without_waiting_on_saturated_http_pool() {
        use std::sync::{Arc, Barrier, Condvar, Mutex};

        let release = Arc::new((Mutex::new(false), Condvar::new()));
        let entered = Arc::new(Barrier::new(5));
        for _ in 0..4 {
            let release = Arc::clone(&release);
            let entered = Arc::clone(&entered);
            spawn(async move {
                entered.wait();
                let (lock, cv) = &*release;
                let mut done = lock.lock().unwrap();
                while !*done {
                    done = cv.wait(done).unwrap();
                }
            });
        }
        entered.wait();

        let (tx, rx) = std::sync::mpsc::channel();
        after(Duration::from_millis(10), move || {
            let _ = tx.send(());
        });
        let fired = rx.recv_timeout(Duration::from_secs(1)).is_ok();

        let (lock, cv) = &*release;
        *lock.lock().unwrap() = true;
        cv.notify_all();
        assert!(
            fired,
            "lightweight timer callback must not stall behind saturated HTTP workers"
        );
    }
}
