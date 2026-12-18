//! Public Bangumi catalogue. Website login cookies are never sent to the API.
use crate::{Details, EpisodeInfo, Error, Found, Intro, Result, Tag};
use serde_json::Value;

pub mod site;

// Separate from positive dandanplay IDs and negative custom-server IDs, and
// exactly representable by JavaScript. Never send these IDs to dandanplay.
const ID_BASE: i64 = 1_000_000_000_000;

pub fn local_id(subject: i64) -> Option<i64> {
    (subject > 0 && subject < ID_BASE).then(|| ID_BASE + subject)
}

pub fn subject_id(id: i64) -> Option<i64> {
    (id > ID_BASE && id < 2 * ID_BASE).then(|| id - ID_BASE)
}

pub fn user_agent() -> String {
    format!(
        "AimesSoft/Erika/{} ({}) (https://github.com/AimesSoft/Erika)",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS
    )
}

#[cfg(not(target_arch = "wasm32"))]
static POSTER_AGENT: std::sync::LazyLock<ureq::Agent> = std::sync::LazyLock::new(|| {
    ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(15)))
        .user_agent(user_agent())
        .build()
        .into()
});

#[cfg(not(target_arch = "wasm32"))]
static REQUEST_AGENT: std::sync::LazyLock<ureq::Agent> = std::sync::LazyLock::new(|| {
    ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(10)))
        .user_agent(user_agent())
        .build()
        .into()
});

/// Public cover endpoint, including its CDN redirect. No login credentials are
/// attached; callers keep their existing cover until these bytes are validated.
pub fn poster(subject: i64) -> Result<Vec<u8>> {
    if local_id(subject).is_none() {
        return Err(Error::new("无效的 Bangumi 条目"));
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut response = POSTER_AGENT
            .get(format!(
                "https://api.bgm.tv/v0/subjects/{subject}/image?type=large"
            ))
            .header("Accept", "image/*")
            .call()
            .map_err(|_| Error::new("暂时取不到 Bangumi 高清海报"))?;
        if !response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.starts_with("image/"))
        {
            return Err(Error::new("Bangumi 海报格式不正确"));
        }
        response
            .body_mut()
            .with_config()
            .limit(12 * 1024 * 1024)
            .read_to_vec()
            .map_err(|_| Error::new("Bangumi 海报下载未完成"))
    }
    #[cfg(target_arch = "wasm32")]
    Err(Error::new("网页版暂时连不上 Bangumi"))
}

fn request(path: &str, body: Option<Value>) -> Result<Value> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let url = format!("https://api.bgm.tv{path}");
        let response = match body {
            Some(body) => REQUEST_AGENT
                .post(&url)
                .header("Accept", "application/json")
                .send_json(body),
            None => REQUEST_AGENT
                .get(&url)
                .header("Accept", "application/json")
                .call(),
        };
        let text = response
            .and_then(|mut r| {
                r.body_mut()
                    .with_config()
                    .limit(8 * 1024 * 1024)
                    .read_to_string()
            })
            .map_err(|_| Error::new("暂时连不上 Bangumi"))?;
        serde_json::from_str(&text).map_err(|_| Error::new("Bangumi 数据格式不正确"))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (path, body);
        Err(Error::new("网页版暂时连不上 Bangumi"))
    }
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
}

fn title(value: &Value) -> String {
    let chinese = text(value, "name_cn");
    if chinese.is_empty() {
        text(value, "name")
    } else {
        chinese
    }
    .into()
}

fn image(value: &Value) -> String {
    ["large", "common", "medium", "small"]
        .into_iter()
        .map(|key| text(&value["images"], key))
        .find(|url| !url.is_empty())
        .unwrap_or_default()
        .replacen("http://", "https://", 1)
}

fn anime_id(value: &Value) -> Option<i64> {
    if value["type"].as_i64() != Some(2) || value["nsfw"].as_bool() == Some(true) {
        return None;
    }
    local_id(value["id"].as_i64()?)
}

async fn read(path: &str) -> Result<Value> {
    let response = erika_catalog::http::get(
        &format!("https://api.bgm.tv{path}"),
        &[
            ("Accept", "application/json"),
            ("User-Agent", &user_agent()),
        ],
        std::time::Duration::from_secs(20),
        8 * 1024 * 1024,
        false,
    )
    .await
    .map_err(|_| Error::new("暂时连不上 Bangumi"))?;
    if !(200..300).contains(&response.status) {
        return Err(Error::new(format!(
            "Bangumi 请求失败（{}）",
            response.status
        )));
    }
    response
        .json()
        .map_err(|_| Error::new("Bangumi 数据格式不正确"))
}

pub async fn season() -> Result<Vec<Intro>> {
    parse_calendar(&read("/calendar").await?)
}

fn parse_calendar(body: &Value) -> Result<Vec<Intro>> {
    let days = body
        .as_array()
        .ok_or_else(|| Error::new("Bangumi 新番列表格式不正确"))?;
    let mut seen = std::collections::HashSet::new();
    let mut result = Vec::new();
    for day in days {
        let weekday = day["weekday"]["id"]
            .as_i64()
            .filter(|n| (1..=7).contains(n));
        for item in day["items"].as_array().into_iter().flatten() {
            let Some(anime_id) = anime_id(item) else {
                continue;
            };
            if !seen.insert(anime_id) {
                continue;
            }
            result.push(Intro {
                anime_id,
                anime_title: title(item),
                image_url: image(item),
                summary: text(item, "summary").into(),
                air_day: weekday.map(|n| n % 7),
                rating: item["rating"]["score"].as_f64().unwrap_or_default(),
                is_on_air: true,
                is_favorited: false,
                is_restricted: false,
            });
        }
    }
    if result.is_empty() {
        return Err(Error::new("Bangumi 暂时没有新番数据"));
    }
    Ok(result)
}

pub fn search(keyword: &str) -> Result<Vec<Found>> {
    let body = request(
        "/v0/search/subjects?limit=6",
        Some(serde_json::json!({
            "keyword": keyword.trim(), "sort": "match", "filter": {"type": [2], "nsfw": false}
        })),
    )?;
    parse_search(&body)
}

fn parse_search(body: &Value) -> Result<Vec<Found>> {
    let rows = body["data"]
        .as_array()
        .ok_or_else(|| Error::new("Bangumi 搜索结果格式不正确"))?;
    Ok(rows
        .iter()
        .filter_map(|row| {
            Some(Found {
                anime_id: anime_id(row)?,
                anime_title: title(row),
                image_url: image(row),
                summary: text(row, "summary").into(),
                type_description: text(row, "platform").into(),
                episode_count: row["eps"]
                    .as_i64()
                    .or_else(|| row["total_episodes"].as_i64())
                    .unwrap_or_default(),
                rating: row["rating"]["score"].as_f64().unwrap_or_default(),
            })
        })
        .collect())
}

/// Public identity evidence only. Images and descriptions shown by the app
/// come from TMDB; this endpoint does not use the website login cookie.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Subject {
    pub id: i64,
    pub name: String,
    pub name_cn: String,
    pub image_url: String,
    pub titles: Vec<String>,
    pub aliases: Vec<String>,
    pub date: String,
    pub rating: f64,
    pub summary: String,
}

pub fn subject_blocking(subject: i64) -> Result<Subject> {
    if local_id(subject).is_none() {
        return Err(Error::new("无效的 Bangumi 条目"));
    }
    let body = request(&format!("/v0/subjects/{subject}"), None)?;
    parse_subject(subject, &body)
}

pub async fn subject(subject: i64) -> Result<Subject> {
    if local_id(subject).is_none() {
        return Err(Error::new("无效的 Bangumi 条目"));
    }
    let body = read(&format!("/v0/subjects/{subject}")).await?;
    parse_subject(subject, &body)
}

#[cfg(not(target_arch = "wasm32"))]
static SEARCH_AGENT: std::sync::LazyLock<ureq::Agent> = std::sync::LazyLock::new(|| {
    ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(15)))
        .http_status_as_error(false)
        .build()
        .into()
});

async fn post_search(keyword: &str) -> Result<Value> {
    let payload = serde_json::json!({
        "keyword": keyword.trim(),
        "sort": "match",
        "filter": { "type": [2], "nsfw": false }
    });
    #[cfg(not(target_arch = "wasm32"))]
    {
        let mut response = SEARCH_AGENT
            .post("https://api.bgm.tv/v0/search/subjects?limit=10")
            .header("Accept", "application/json")
            .header("User-Agent", &user_agent())
            .send_json(payload)
            .map_err(|_| Error::new("暂时连不上 Bangumi"))?;
        if !(200..300).contains(&response.status().as_u16()) {
            return Err(Error::new("Bangumi 搜索失败"));
        }
        let text = response
            .body_mut()
            .with_config()
            .limit(8 * 1024 * 1024)
            .read_to_string()
            .map_err(|_| Error::new("Bangumi 搜索未完成"))?;
        serde_json::from_str(&text).map_err(|_| Error::new("Bangumi 搜索格式不正确"))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let response =
            gloo_net::http::Request::post("https://api.bgm.tv/v0/search/subjects?limit=10")
                .header("Accept", "application/json")
                .json(&payload)
                .map_err(|_| Error::new("Bangumi 请求格式不正确"))?
                .send()
                .await
                .map_err(|_| Error::new("暂时连不上 Bangumi"))?;
        if !response.ok() {
            return Err(Error::new("Bangumi 搜索失败"));
        }
        let text = response
            .text()
            .await
            .map_err(|_| Error::new("Bangumi 搜索未完成"))?;
        serde_json::from_str(&text).map_err(|_| Error::new("Bangumi 搜索格式不正确"))
    }
}

fn norm(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn days_from_ymd(text: &str) -> Option<i64> {
    let (y, m, d) = erika_catalog::resolve::parse_ymd(text)?;
    let (y, m, d) = (i64::from(y), i64::from(m), i64::from(d));
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

pub fn search_subjects_blocking(keyword: &str) -> Result<Vec<Subject>> {
    let keyword = keyword.trim();
    if keyword.is_empty() {
        return Ok(Vec::new());
    }
    let body = request(
        "/v0/search/subjects?limit=10",
        Some(serde_json::json!({
            "keyword": keyword,
            "sort": "match",
            "filter": {"type": [2], "nsfw": false}
        })),
    )?;
    parse_search_subjects(&body)
}

pub async fn search_subjects(keyword: &str) -> Result<Vec<Subject>> {
    let keyword = keyword.trim();
    if keyword.is_empty() {
        return Ok(Vec::new());
    }
    let body = post_search(keyword).await?;
    parse_search_subjects(&body)
}

fn parse_search_subjects(body: &Value) -> Result<Vec<Subject>> {
    let rows = body["data"]
        .as_array()
        .ok_or_else(|| Error::new("Bangumi 搜索结果格式不正确"))?;
    let mut seen = std::collections::HashSet::new();
    let mut subjects = Vec::new();
    for row in rows {
        let Some(id) = anime_id(row).and_then(subject_id) else {
            continue;
        };
        if !seen.insert(id) {
            continue;
        }
        if let Ok(subject) = parse_subject(id, row) {
            subjects.push(subject);
        }
    }
    Ok(subjects)
}

fn build_search_queries(titles: &[String], season_number: Option<u32>) -> Vec<String> {
    let mut base = Vec::new();
    for t in titles {
        let trimmed = t.trim();
        if !trimmed.is_empty() && !base.iter().any(|existing: &String| existing == trimmed) {
            base.push(trimmed.to_string());
            if base.len() >= 3 {
                break;
            }
        }
    }
    let mut queries = base.clone();
    if let Some(n) = season_number.filter(|n| *n > 1) {
        for title in &base {
            if erika_catalog::names::sequel_base(title).is_none() {
                let sq = format!("{title} 第{n}季");
                if !queries.contains(&sq) {
                    queries.push(sq);
                }
            }
        }
    }
    queries.truncate(5);
    queries
}

fn strip_arc_suffix(normed: &str) -> Option<&str> {
    normed
        .strip_suffix('篇')
        .or_else(|| normed.strip_suffix('編'))
        .filter(|base| !base.is_empty())
}

fn is_generic_season_label(normed: &str) -> bool {
    if normed.is_empty() {
        return true;
    }
    if matches!(
        normed,
        "特别篇" | "特别" | "番外篇" | "番外" | "special" | "specials" | "ova" | "oad" | "sp"
    ) {
        return true;
    }
    if let Some(rest) = normed.strip_prefix("season")
        && !rest.is_empty()
        && rest.chars().all(|c| c.is_ascii_digit())
    {
        return true;
    }
    if let Some(rest) = normed.strip_prefix("part")
        && !rest.is_empty()
        && rest.chars().all(|c| c.is_ascii_digit())
    {
        return true;
    }
    if let Some(rest) = normed.strip_prefix('第')
        && let Some(mid) = rest
            .strip_suffix('季')
            .or_else(|| rest.strip_suffix('期'))
            .or_else(|| rest.strip_suffix('部'))
            .or_else(|| rest.strip_suffix('章'))
        && !mid.is_empty()
        && mid
            .chars()
            .all(|c| c.is_ascii_digit() || "一二三四五六七八九十百零两".contains(c))
    {
        return true;
    }
    false
}

fn is_distinctive_fragment(normed: &str) -> bool {
    if is_generic_season_label(normed) {
        return false;
    }
    let non_ascii = normed.chars().filter(|c| !c.is_ascii()).count();
    let total = normed.chars().count();
    non_ascii >= 2 || total >= 4
}

pub(crate) fn norm_title(value: &str) -> String {
    norm(value)
}

pub(crate) fn distinctive_arc_fragments(titles: &[String]) -> Vec<String> {
    let mut raw_norms = Vec::new();
    let mut base_norms = Vec::new();
    for t in titles {
        let rn = norm(t);
        if !rn.is_empty() && !raw_norms.contains(&rn) {
            raw_norms.push(rn);
        }
        if let Some((base, _)) = erika_catalog::names::sequel_base(t) {
            let bn = norm(&base);
            if !bn.is_empty() && !base_norms.contains(&bn) {
                base_norms.push(bn);
            }
        }
    }
    collect_arc_norms(&raw_norms, &base_norms)
}

pub(crate) fn title_matches_query(
    subject_titles: &[String],
    query_titles: &[String],
    season_number: Option<u32>,
) -> bool {
    let mut raw_norms = Vec::new();
    let mut base_norms = Vec::new();
    for t in query_titles {
        let rn = norm(t);
        if !rn.is_empty() && !raw_norms.contains(&rn) {
            raw_norms.push(rn);
        }
        for candidate in [
            Some(t.as_str()),
            erika_catalog::names::sequel_base(t)
                .as_ref()
                .map(|(b, _)| b.as_str()),
        ]
        .into_iter()
        .flatten()
        {
            let n = norm(candidate);
            if !n.is_empty() && !base_norms.contains(&n) {
                base_norms.push(n);
            }
        }
    }
    if base_norms.is_empty() {
        return false;
    }
    rank_subject_match(subject_titles, &raw_norms, &base_norms, season_number) > 0
}

fn collect_arc_norms(raw_norms: &[String], base_norms: &[String]) -> Vec<String> {
    let mut fragments = Vec::new();
    for src in raw_norms.iter().chain(base_norms.iter()) {
        for candidate in [Some(src.as_str()), strip_arc_suffix(src)]
            .into_iter()
            .flatten()
        {
            if is_distinctive_fragment(candidate) && !fragments.iter().any(|f| f == candidate) {
                fragments.push(candidate.to_string());
            }
        }
    }
    fragments
}

fn rank_subject_match(
    subject_titles: &[String],
    raw_norms: &[String],
    base_norms: &[String],
    season_number: Option<u32>,
) -> u8 {
    if season_number.is_some_and(|n| n > 1)
        && subject_titles.iter().any(|st| {
            erika_catalog::names::sequel_base(st)
                .is_some_and(|(b, s)| s == season_number && base_norms.contains(&norm(&b)))
        })
    {
        return 3;
    }
    let no_season_conflict = |st: &str| {
        !season_number.is_some_and(|n| n > 1)
            || erika_catalog::names::sequel_base(st)
                .is_none_or(|(_, s)| s.is_none() || s == season_number)
    };
    if subject_titles.iter().any(|st| {
        let full = norm(st);
        !full.is_empty() && raw_norms.contains(&full) && no_season_conflict(st)
    }) {
        return 2;
    }
    let arc_norms = collect_arc_norms(raw_norms, base_norms);
    if subject_titles.iter().any(|st| {
        let full = norm(st);
        if full.is_empty() || !no_season_conflict(st) {
            return false;
        }
        let stripped = erika_catalog::names::sequel_base(st)
            .map(|(b, _)| norm(&b))
            .unwrap_or_default();
        if base_norms.contains(&full) || (!stripped.is_empty() && base_norms.contains(&stripped)) {
            return true;
        }
        // Arc / subtitle composite titles (e.g. TMDB season "飙马野郎篇" +
        // series "JOJO的奇妙冒险" vs Bangumi "飙马野郎 JOJO的奇妙冒险 第一赛段").
        arc_norms
            .iter()
            .any(|frag| full.contains(frag.as_str()))
    }) {
        return 1;
    }
    0
}

/// Locate the unique Bangumi anime subject matching `titles` and premiering
/// within 45 days of `premiere_date`. Used as a fallback when no explicit
/// Bangumi link is stored yet.
pub async fn find_subject(
    titles: &[String],
    season_number: Option<u32>,
    premiere_date: &str,
) -> Option<Subject> {
    let target_days = days_from_ymd(premiere_date)?;
    let mut raw_norms = Vec::new();
    let mut base_norms = Vec::new();
    for t in titles {
        let rn = norm(t);
        if !rn.is_empty() && !raw_norms.contains(&rn) {
            raw_norms.push(rn);
        }
        for candidate in [
            Some(t.as_str()),
            erika_catalog::names::sequel_base(t)
                .as_ref()
                .map(|(b, _)| b.as_str()),
        ]
        .into_iter()
        .flatten()
        {
            let n = norm(candidate);
            if !n.is_empty() && !base_norms.contains(&n) {
                base_norms.push(n);
            }
        }
    }
    if base_norms.is_empty() {
        return None;
    }
    let queries = build_search_queries(titles, season_number);
    let mut matched: Vec<(Subject, u8, i64)> = Vec::new();
    for query in queries {
        let Ok(body) = post_search(&query).await else {
            continue;
        };
        for row in body["data"].as_array().into_iter().flatten() {
            let Some(local) = anime_id(row) else {
                continue;
            };
            let Some(id) = subject_id(local) else {
                continue;
            };
            let Ok(subject) = parse_subject(id, row) else {
                continue;
            };
            let Some(days) = days_from_ymd(&subject.date) else {
                continue;
            };
            let diff = (days - target_days).abs();
            if diff > 45 {
                continue;
            }
            let tier = rank_subject_match(&subject.titles, &raw_norms, &base_norms, season_number);
            if tier > 0 && !matched.iter().any(|(s, _, _)| s.id == subject.id) {
                matched.push((subject, tier, diff));
            }
        }
        if matched.iter().filter(|(_, tier, _)| *tier >= 2).count() == 1 {
            break;
        }
    }
    let sequel_exact: Vec<_> = matched.iter().filter(|(_, tier, _)| *tier == 3).collect();
    if sequel_exact.len() == 1 {
        return Some(sequel_exact[0].0.clone());
    }
    let exact: Vec<_> = matched.iter().filter(|(_, tier, _)| *tier >= 2).collect();
    if exact.len() == 1 {
        return Some(exact[0].0.clone());
    }
    if matched.len() == 1 {
        return Some(matched.remove(0).0);
    }
    let zero_day: Vec<_> = matched.into_iter().filter(|(_, _, d)| *d == 0).collect();
    (zero_day.len() == 1).then(|| zero_day.into_iter().next().unwrap().0)
}

fn parse_subject(subject: i64, body: &Value) -> Result<Subject> {
    if anime_id(body).and_then(subject_id) != Some(subject) {
        return Err(Error::new("未找到对应的 Bangumi 动画条目"));
    }
    let mut titles = Vec::new();
    for name in [text(body, "name_cn"), text(body, "name")] {
        if !name.is_empty() && !titles.iter().any(|value| value == name) {
            titles.push(name.to_owned());
        }
    }
    let mut aliases = Vec::new();
    if let Some(entries) = body["infobox"].as_array() {
        for entry in entries {
            if entry["key"].as_str().map(str::trim) != Some("别名") {
                continue;
            }
            if let Some(single) = entry["value"].as_str().map(str::trim) {
                if !single.is_empty() && !aliases.iter().any(|value| value == single) {
                    aliases.push(single.to_owned());
                }
            } else if let Some(items) = entry["value"].as_array() {
                for item in items {
                    if let Some(v) = item["v"].as_str().map(str::trim)
                        && !v.is_empty()
                        && !aliases.iter().any(|value| value == v)
                    {
                        aliases.push(v.to_owned());
                    }
                }
            }
        }
    }
    Ok(Subject {
        id: subject,
        name: text(body, "name").into(),
        name_cn: text(body, "name_cn").into(),
        image_url: image(body),
        titles,
        aliases,
        date: text(body, "date").into(),
        rating: body["rating"]["score"]
            .as_f64()
            .filter(|n| (0.0..=10.0).contains(n))
            .unwrap_or_default(),
        summary: text(body, "summary").into(),
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EpisodeMeta {
    pub id: i64,
    pub kind: site::EpisodeKind,
    pub number: Option<i64>,
    pub air_date: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SubjectEpisode {
    pub id: i64,
    pub number: f64,
    pub name: String,
    pub air_date: String,
    pub kind: site::EpisodeKind,
}

/// Public episode list (raw Bangumi episode IDs, titles, air dates, and types)
/// for direct Bangumi operations that do not require a local library entry.
pub fn subject_episodes_blocking(subject: i64) -> Result<Vec<SubjectEpisode>> {
    if subject <= 0 {
        return Ok(Vec::new());
    }
    let mut episodes = Vec::new();
    for offset in (0..2000).step_by(100) {
        let page = request(
            &format!("/v0/episodes?subject_id={subject}&limit=100&offset={offset}"),
            None,
        )?;
        let Some(rows) = page["data"].as_array() else {
            break;
        };
        for row in rows {
            let Some(id) = row["id"].as_i64().filter(|id| *id > 0) else {
                continue;
            };
            let ep_type = row["type"].as_i64().unwrap_or(-1);
            let sort = row["sort"].as_f64().unwrap_or_default();
            let is_integer = sort >= 1.0 && sort.fract() == 0.0;
            let kind = match ep_type {
                0 if is_integer => site::EpisodeKind::Main,
                0 | 1 => site::EpisodeKind::Special,
                _ => site::EpisodeKind::Other,
            };
            episodes.push(SubjectEpisode {
                id,
                number: sort,
                name: title(row),
                air_date: text(row, "airdate").into(),
                kind,
            });
        }
        if rows.len() < 100
            || offset + rows.len() >= page["total"].as_u64().unwrap_or_default() as usize
        {
            break;
        }
    }
    Ok(episodes)
}

/// Public episode list metadata (type, integer sort number, airdate) used as a
/// read-only fallback when the logged-in HTML grid omits popup air dates.
pub async fn subject_episode_meta(subject: i64) -> Result<Vec<EpisodeMeta>> {
    if subject <= 0 {
        return Ok(Vec::new());
    }
    let mut episodes = Vec::new();
    for offset in (0..2000).step_by(100) {
        let page = read(&format!(
            "/v0/episodes?subject_id={subject}&limit=100&offset={offset}"
        ))
        .await?;
        let Some(rows) = page["data"].as_array() else {
            break;
        };
        for row in rows {
            let Some(id) = row["id"].as_i64().filter(|id| *id > 0) else {
                continue;
            };
            let ep_type = row["type"].as_i64().unwrap_or(-1);
            let sort = row["sort"].as_f64();
            let is_integer = sort.is_some_and(|n| n >= 1.0 && n.fract() == 0.0);
            let kind = match ep_type {
                0 if is_integer => site::EpisodeKind::Main,
                0 | 1 => site::EpisodeKind::Special,
                _ => site::EpisodeKind::Other,
            };
            let number = is_integer.then(|| sort.unwrap() as i64);
            let air_date = {
                let raw = text(row, "airdate");
                (!raw.is_empty()).then(|| raw.to_string())
            };
            episodes.push(EpisodeMeta {
                id,
                kind,
                number,
                air_date,
            });
        }
        if rows.len() < 100
            || offset + rows.len() >= page["total"].as_u64().unwrap_or_default() as usize
        {
            break;
        }
    }
    Ok(episodes)
}

pub fn details(subject: i64) -> Result<Details> {
    let body = request(&format!("/v0/subjects/{subject}"), None)?;
    let mut details = parse_details(subject, &body)?;
    // Metadata remains useful even if the separate episode endpoint is down.
    let mut episodes = Vec::new();
    for offset in (0..2000).step_by(100) {
        let Ok(page) = request(
            &format!("/v0/episodes?subject_id={subject}&type=0&limit=100&offset={offset}"),
            None,
        ) else {
            break;
        };
        let Some(rows) = page["data"].as_array() else {
            break;
        };
        episodes.extend(rows.iter().filter_map(parse_episode));
        if rows.len() < 100
            || offset + rows.len() >= page["total"].as_u64().unwrap_or_default() as usize
        {
            break;
        }
    }
    if !episodes.is_empty() {
        episodes.sort_by_key(|e| e.episode_number.parse::<i64>().unwrap_or_default());
        episodes.dedup_by(|a, b| a.episode_number == b.episode_number);
        details.episodes = episodes;
    }
    Ok(details)
}

fn parse_episode(row: &Value) -> Option<EpisodeInfo> {
    let number = row["sort"].as_f64()?;
    // The player addresses normal episodes by integer number. Specials stay out.
    if row["type"].as_i64() != Some(0) || number < 1.0 || number.fract() != 0.0 {
        return None;
    }
    Some(EpisodeInfo {
        episode_id: local_id(row["id"].as_i64()?)?,
        episode_title: title(row),
        episode_number: (number as i64).to_string(),
        air_date: date(text(row, "airdate")),
        last_watched: None,
    })
}

fn date(date: &str) -> Option<String> {
    (!date.is_empty()).then(|| format!("{date}T00:00:00"))
}

fn parse_details(subject: i64, body: &Value) -> Result<Details> {
    let id = anime_id(body)
        .filter(|id| subject_id(*id) == Some(subject))
        .ok_or_else(|| Error::new("未找到对应的 Bangumi 动画条目"))?;
    let count = body["eps"]
        .as_i64()
        .or_else(|| body["total_episodes"].as_i64())
        .unwrap_or_default()
        .clamp(0, 2000);
    Ok(Details {
        anime_id: id,
        anime_title: title(body),
        image_url: image(body),
        summary: text(body, "summary").into(),
        bangumi_url: format!("https://bgm.tv/subject/{subject}"),
        rating: body["rating"]["score"].as_f64().unwrap_or_default(),
        tags: body["tags"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|tag| Tag {
                name: text(tag, "name").into(),
            })
            .collect(),
        type_description: text(body, "platform").into(),
        episodes: (1..=count)
            .map(|number| EpisodeInfo {
                episode_id: 0,
                episode_number: number.to_string(),
                episode_title: String::new(),
                air_date: if number == 1 {
                    date(text(body, "date"))
                } else {
                    None
                },
                last_watched: None,
            })
            .collect(),
        is_on_air: false,
        air_day: None,
        is_favorited: false,
        user_rating: 0,
        favorite_status: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn public_subject_evidence_validates_identity_without_fabricating_episode_ids() {
        let body = json!({"id":42,"type":2,"name":"Original","name_cn":"中文", "date":"2024-02-29","rating":{"score":8.3}});
        let subject = parse_subject(42, &body).unwrap();
        assert_eq!(subject.titles, ["中文", "Original"]);
        assert_eq!(subject.date, "2024-02-29");
        assert_eq!(subject.rating, 8.3);
        assert!(parse_subject(43, &body).is_err());
        assert!(parse_subject(42, &json!({"id":42,"type":1})).is_err());
        assert!(parse_subject(42, &json!({"id":42,"type":2,"nsfw":true})).is_err());
        let subject = parse_subject(
            42,
            &json!({"id":42,"type":2,"name":"Same","name_cn":"Same"}),
        )
        .unwrap();
        assert_eq!(subject.titles, ["Same"]);
        assert!(subject.date.is_empty());
    }

    #[test]
    fn ids_do_not_overlap_other_providers_or_lose_web_precision() {
        assert_eq!(subject_id(local_id(393010).unwrap()), Some(393010));
        for id in [-393010, 0, 17527, ID_BASE, 2 * ID_BASE, i64::MAX] {
            assert_eq!(subject_id(id), None);
        }
        assert!(local_id(0).is_none());
        assert!(local_id(ID_BASE).is_none());
        let id = local_id(ID_BASE - 1).unwrap();
        assert_eq!((id as f64) as i64, id);
    }

    #[test]
    fn calendar_normalizes_sunday_images_and_filters_other_types() {
        let item = json!({"id": 393010, "type": 2, "name": "original", "name_cn": "中文", "images":{"large":"http://lain.bgm.tv/a.jpg"}});
        let rows = parse_calendar(&json!([{"weekday":{"id":7},"items":[item, item, {"id":4,"type":1}, {"id":5,"type":2,"nsfw":true}]}])).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].air_day, Some(0));
        assert_eq!(rows[0].anime_title, "中文");
        assert!(rows[0].image_url.starts_with("https://"));
        assert!(parse_calendar(&json!({"error":"offline"})).is_err());
    }

    #[test]
    fn search_and_details_preserve_summary_and_episode_identity() {
        let body = json!({"id":393010,"type":2,"name":"原名","summary":"简介","eps":13,"date":"2026-10-07","tags":[{"name":"奇幻"}]});
        let result = parse_search(&json!({"data":[body]})).unwrap();
        assert_eq!(result[0].summary, "简介");
        let details = parse_details(393010, &body).unwrap();
        assert_eq!(details.episodes.len(), 13);
        assert_eq!(details.bangumi_url, "https://bgm.tv/subject/393010");
        assert!(parse_details(17527, &body).is_err());
        assert!(parse_episode(&json!({"id":1,"sort":1.5,"type":0})).is_none());
        let episode = parse_episode(
            &json!({"id":1743433,"sort":1,"type":0,"name_cn":"第一集","airdate":"2026-10-07"}),
        )
        .unwrap();
        assert_eq!(episode.episode_number, "1");
        assert_eq!(episode.air_date.as_deref(), Some("2026-10-07T00:00:00"));
        assert_ne!(episode.episode_id, 1743433);
    }

    #[test]
    fn season_title_queries_lead_and_rank_exact_matches() {
        let titles = vec![
            "伪物语".to_string(),
            "物語シリーズ".to_string(),
            "物语系列".to_string(),
        ];
        let queries = build_search_queries(&titles, Some(2));
        assert_eq!(queries[0], "伪物语");
        assert_eq!(queries[1], "物語シリーズ");
        assert_eq!(queries[2], "物语系列");
        let raw_norms: Vec<_> = titles.iter().map(|t| norm(t)).collect();
        let base_norms = raw_norms.clone();
        assert_eq!(
            rank_subject_match(
                &["伪物语".into(), "偽物語".into()],
                &raw_norms,
                &base_norms,
                Some(2),
            ),
            2
        );
        // Standard numbered sequel outranks a plain title on season > 1.
        let series_titles = vec!["青之芦苇".to_string()];
        let series_norms: Vec<_> = series_titles.iter().map(|t| norm(t)).collect();
        assert_eq!(
            rank_subject_match(
                &["青之芦苇 第二季".into()],
                &series_norms,
                &series_norms,
                Some(2),
            ),
            3
        );
        // parse_search_subjects preserves raw Bangumi subject IDs and air dates.
        let parsed = parse_search_subjects(&json!({
            "data": [
                {"id": 1671, "type": 2, "name": "化物語", "name_cn": "化物语", "date": "2009-07-03"},
                {"id": 1671, "type": 2, "name": "化物語", "name_cn": "化物语", "date": "2009-07-03"},
                {"id": 9999, "type": 1, "name": "Manga"}
            ]
        }))
        .unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].id, 1671);
        assert_eq!(parsed[0].name_cn, "化物语");
        assert_eq!(parsed[0].date, "2009-07-03");
    }

    #[test]
    fn subtitle_arc_season_titles_match_bangumi_composite_subjects() {
        let titles = vec![
            "飙马野郎篇".to_string(),
            "ジョジョの奇妙な冒険".to_string(),
            "JOJO的奇妙冒险".to_string(),
        ];
        let raw_norms: Vec<_> = titles.iter().map(|t| norm(t)).collect();
        let base_norms = raw_norms.clone();

        // Bangumi subject 551918 combines series name, arc name, and stage suffix.
        assert_eq!(
            rank_subject_match(
                &[
                    "飙马野郎 JOJO的奇妙冒险 第一赛段".into(),
                    "スティール・ボール・ラン ジョジョの奇妙な冒険 1st STAGE".into(),
                ],
                &raw_norms,
                &base_norms,
                Some(6),
            ),
            1
        );

        // Unrelated anime on the same air date must not match.
        assert_eq!(
            rank_subject_match(
                &["某异世界转生日常".into()],
                &raw_norms,
                &base_norms,
                Some(6),
            ),
            0
        );

        // Generic season labels alone must not match unrelated titles.
        let generic = vec!["第6季".to_string(), "Season 6".to_string(), "特别篇".to_string()];
        let generic_norms: Vec<_> = generic.iter().map(|t| norm(t)).collect();
        assert_eq!(
            rank_subject_match(
                &["某某动画 第6季 特别篇".into()],
                &generic_norms,
                &generic_norms,
                Some(6),
            ),
            0
        );
    }
}
