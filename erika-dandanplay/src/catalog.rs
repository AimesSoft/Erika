//! Lossless recognition-side DTOs. These are deliberately separate from the
//! legacy UI DTOs: service season IDs and labels are not canonical episode IDs.
use super::{Error, Result};
use erika_catalog::{Kind, Provider, ProviderRef, resolve::Recognition};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

fn nullable_vec<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> std::result::Result<Vec<T>, D::Error> {
    Ok(Option::<Vec<T>>::deserialize(d)?.unwrap_or_default())
}
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OnlineDatabase {
    #[serde(default, deserialize_with = "super::text_or_null")]
    pub name: String,
    #[serde(default, deserialize_with = "super::text_or_null")]
    pub url: String,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Season {
    #[serde(default, deserialize_with = "super::text_or_null")]
    pub id: String,
    #[serde(default, deserialize_with = "super::text_or_null")]
    pub name: String,
    #[serde(default)]
    pub air_date: Option<String>,
    #[serde(default)]
    pub episode_count: u32,
    #[serde(default, deserialize_with = "super::text_or_null")]
    pub summary: String,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Episode {
    pub episode_id: u64,
    #[serde(default, deserialize_with = "super::text_or_null")]
    pub season_id: String,
    #[serde(default, deserialize_with = "super::text_or_null")]
    pub episode_title: String,
    #[serde(default, deserialize_with = "super::text_or_null")]
    pub episode_number: String,
    #[serde(default)]
    pub last_watched: Option<String>,
    #[serde(default)]
    pub air_date: Option<String>,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Title {
    #[serde(default, deserialize_with = "super::text_or_null")]
    pub language: String,
    #[serde(default, deserialize_with = "super::text_or_null")]
    pub title: String,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Details {
    pub anime_id: u64,
    #[serde(default, deserialize_with = "super::text_or_null")]
    pub bangumi_id: String,
    #[serde(default, deserialize_with = "super::text_or_null")]
    pub anime_title: String,
    #[serde(default, deserialize_with = "super::text_or_null")]
    pub image_url: String,
    #[serde(default, deserialize_with = "super::text_or_null")]
    pub summary: String,
    /// `tvseries`, `web`, `movie`, `ova` and the like.
    #[serde(default, rename = "type", deserialize_with = "super::text_or_null")]
    pub media_type: String,
    /// Main title, romanised and alias names, as the service lists them.
    #[serde(default, deserialize_with = "nullable_vec")]
    pub titles: Vec<Title>,
    #[serde(default, deserialize_with = "super::text_or_null")]
    pub bangumi_url: String,
    #[serde(default, deserialize_with = "nullable_vec")]
    pub online_databases: Vec<OnlineDatabase>,
    #[serde(default, deserialize_with = "nullable_vec")]
    pub seasons: Vec<Season>,
    #[serde(default, deserialize_with = "nullable_vec")]
    pub episodes: Vec<Episode>,
    #[serde(default)]
    pub is_favorited: bool,
    #[serde(default)]
    pub favorite_status: Option<String>,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Matched {
    pub episode_id: u64,
    pub anime_id: u64,
    #[serde(default, deserialize_with = "super::text_or_null")]
    pub anime_title: String,
    #[serde(default, deserialize_with = "super::text_or_null")]
    pub episode_title: String,
    #[serde(default, deserialize_with = "super::text_or_null")]
    pub image_url: String,
    #[serde(default, rename = "type", deserialize_with = "super::text_or_null")]
    pub media_type: String,
    #[serde(default)]
    pub shift: f64,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MatchReply {
    #[serde(default)]
    success: bool,
    #[serde(default)]
    is_matched: bool,
    #[serde(default, deserialize_with = "nullable_vec")]
    matches: Vec<Matched>,
}
#[derive(Deserialize)]
struct DetailsReply {
    success: bool,
    bangumi: Option<Details>,
}

/// Accept a validated external URL, not a number that happens to look like a
/// Bangumi subject ID. dandanplay's `bangumiId` lives in a different namespace.
pub fn bangumi_url(text: &str) -> Option<ProviderRef> {
    let url = url::Url::parse(text).ok()?;
    if !matches!(url.scheme(), "https" | "http")
        || !matches!(
            url.host_str(),
            Some(
                "bgm.tv"
                    | "bangumi.tv"
                    | "chii.in"
                    | "www.bgm.tv"
                    | "www.bangumi.tv"
                    | "www.chii.in"
            )
        )
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return None;
    }
    let segments: Vec<_> = url.path_segments()?.filter(|s| !s.is_empty()).collect();
    if segments.len() != 2 || segments[0] != "subject" {
        return None;
    }
    let id = segments[1].parse::<u64>().ok().filter(|id| *id > 0)?;
    Some(ProviderRef {
        provider: Provider::Bangumi,
        scope: String::new(),
        kind: Kind::Subject,
        id: id.to_string(),
    })
}
impl Details {
    pub fn tmdb_refs(&self) -> Vec<ProviderRef> {
        let mut refs = Vec::new();
        for link in &self.online_databases {
            if let Some(reference) = erika_catalog::resolve::tmdb_url(&link.url) {
                if !refs.contains(&reference) {
                    refs.push(reference);
                }
            }
        }
        refs
    }
    pub fn bangumi_ref(&self) -> Option<ProviderRef> {
        let mut refs = Vec::new();
        for value in std::iter::once(self.bangumi_url.as_str())
            .chain(self.online_databases.iter().map(|d| d.url.as_str()))
        {
            if let Some(reference) = bangumi_url(value) {
                if !refs.contains(&reference) {
                    refs.push(reference);
                }
            }
        }
        (refs.len() == 1).then(|| refs.remove(0))
    }
}
/// Missing details still leave the service's danmaku candidate, but never
/// manufacture a canonical episode by calculating `% 10000`. A successful
/// hashAndFileName request does not prove which input the service matched.
pub fn evidence(matched: &Matched, details: Option<&Details>) -> Result<Recognition> {
    if matched.episode_id == 0 || matched.anime_id == 0 || !matched.shift.is_finite() {
        return Err(Error::new("弹弹play 识别结果格式不正确"));
    }
    if details.is_some_and(|d| d.anime_id != matched.anime_id) {
        return Err(Error::new("弹弹play 详情与识别结果不一致"));
    }
    let mut result = Recognition {
        work: Some(ProviderRef {
            provider: Provider::Dandanplay,
            scope: String::new(),
            kind: Kind::Subject,
            id: details
                .filter(|d| !d.bangumi_id.is_empty())
                .map(|d| d.bangumi_id.clone())
                .unwrap_or_else(|| matched.anime_id.to_string()),
        }),
        episode: Some(ProviderRef {
            provider: Provider::Dandanplay,
            scope: String::new(),
            kind: Kind::Episode,
            id: matched.episode_id.to_string(),
        }),
        episode_title: (!matched.episode_title.trim().is_empty())
            .then(|| matched.episode_title.trim().to_owned()),
        image_url: (!matched.image_url.trim().is_empty())
            .then(|| matched.image_url.trim().to_owned()),
        shift_seconds: matched.shift,
        ..Default::default()
    };
    for title in std::iter::once(matched.anime_title.as_str())
        .chain(details.map(|d| d.anime_title.as_str()))
        .chain(
            details
                .into_iter()
                .flat_map(|d| d.titles.iter().map(|t| t.title.as_str())),
        )
    {
        if !title.trim().is_empty() && !result.titles.iter().any(|t| t == title.trim()) {
            result.titles.push(title.trim().to_owned());
        }
    }
    if let Some(details) = details {
        result.tmdb = details.tmdb_refs();
        result.bangumi_subject = details.bangumi_ref();
        if !details.summary.trim().is_empty() {
            result.summary = Some(details.summary.trim().to_owned());
        }
        if !details.image_url.trim().is_empty() {
            result.image_url = Some(details.image_url.trim().to_owned());
        }
        result.kind = match details.media_type.as_str() {
            "movie" | "jpmovie" => Some(Kind::Movie),
            "tvseries" | "web" | "tvspecial" | "jpdrama" => Some(Kind::Tv),
            _ => None,
        };
        let episodes: Vec<_> = details
            .episodes
            .iter()
            .filter(|e| e.episode_id == matched.episode_id)
            .collect();
        let matched_season_id = if episodes.len() == 1 {
            let episode = episodes[0];
            if !episode.episode_title.trim().is_empty() {
                result.episode_title = Some(episode.episode_title.trim().to_owned());
            }
            result.provider_season_id =
                (!episode.season_id.is_empty()).then(|| episode.season_id.clone());
            result.episode_label =
                (!episode.episode_number.is_empty()).then(|| episode.episode_number.clone());
            let label = episode.episode_number.trim();
            if !label.is_empty() && label.bytes().all(|b| b.is_ascii_digit()) {
                result.episode_number = label.parse().ok();
            } else if !label.is_empty() {
                let hints = erika_catalog::names::parse(&format!("Episode {label}"));
                if hints.season.is_some() && hints.episodes.len() == 1 {
                    result.season_number = hints.season;
                    result.episode_number = hints.episodes.first().copied();
                } else {
                    result.special_label = Some(label.into());
                }
            }
            (!episode.season_id.is_empty()).then_some(episode.season_id.as_str())
        } else {
            None
        };
        let season_premiere = matched_season_id.and_then(|sid| {
            erika_catalog::resolve::earliest_premiere(
                details
                    .seasons
                    .iter()
                    .filter(|s| s.id == sid)
                    .filter_map(|s| s.air_date.as_deref())
                    .chain(
                        details
                            .episodes
                            .iter()
                            .filter(|e| e.season_id == sid)
                            .filter_map(|e| e.air_date.as_deref()),
                    ),
            )
        });
        if let Some((year, date)) = season_premiere.or_else(|| {
            erika_catalog::resolve::earliest_premiere(
                details
                    .seasons
                    .iter()
                    .filter_map(|s| s.air_date.as_deref())
                    .chain(
                        details
                            .episodes
                            .iter()
                            .filter_map(|e| e.air_date.as_deref()),
                    ),
            )
        }) {
            result.year = Some(year);
            result.premiere_date = Some(date);
        }
    }
    Ok(result)
}

/// Calendar membership comes from the server even without an account. Display
/// metadata is resolved separately through the canonical TMDB catalogue.
pub async fn season(public: bool) -> Result<Vec<super::Intro>> {
    let token = if public {
        None
    } else {
        Some(super::token().ok_or_else(Error::sign_in)?)
    };
    let reply: super::ShinReply = request(
        "GET",
        if public {
            "/public/season"
        } else {
            "/api/v2/bangumi/shin"
        },
        if public {
            ""
        } else {
            "?filterAdultContent=true"
        },
        None,
        token.as_deref(),
    )
    .await?;
    if reply.success {
        Ok(reply.bangumi_list)
    } else {
        Err(Error::new("新番列表取不到"))
    }
}

pub async fn details(id: &str, public: bool) -> Result<Details> {
    if id.is_empty()
        || id.len() > 128
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err(Error::new("弹弹play 作品标识不正确"));
    }
    let token = super::token();
    if !public && token.is_none() {
        return Err(Error::sign_in());
    }
    let path = if public {
        format!("/public/details/{id}")
    } else {
        format!("/api/v2/bangumi/{id}")
    };
    let reply: DetailsReply = request(
        "GET",
        &path,
        "",
        None,
        if public { None } else { token.as_deref() },
    )
    .await?;
    reply
        .bangumi
        .filter(|_| reply.success)
        .ok_or_else(|| Error::new("弹弹play 详情取不到"))
}
/// Read a specific account with its captured credential, never the currently
/// signed-in account after a worker has already started.
pub async fn account_details(session: &super::auth::Session, id: &str) -> Result<Details> {
    session.check()?;
    if !session.account().starts_with("dandanplay:")
        || id.is_empty()
        || id.len() > 128
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err(Error::new("弹弹play 作品标识不正确"));
    }
    let reply: DetailsReply = request(
        "GET",
        &format!("/api/v2/bangumi/{id}"),
        "",
        None,
        Some(&session.secret),
    )
    .await?;
    session.check()?;
    reply
        .bangumi
        .filter(|d| reply.success && (d.anime_id.to_string() == id || d.bangumi_id == id))
        .ok_or_else(|| Error::new("弹弹play 返回的作品不一致"))
}

pub async fn account_watched(session: &super::auth::Session, episode: &str) -> Result<()> {
    session.check()?;
    if !session.account().starts_with("dandanplay:") {
        return Err(Error::new("账号来源不正确"));
    }
    let id = episode
        .parse::<u64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(|| Error::new("弹弹play 分集标识不正确"))?;
    let reply: serde_json::Value = request(
        "POST",
        "/api/v2/playhistory",
        "",
        Some(serde_json::json!({
            "episodeIdList":[id],"addToFavorite":false,"rating":0
        })),
        Some(&session.secret),
    )
    .await?;
    acknowledged(reply)
}

pub async fn account_follow(
    session: &super::auth::Session,
    anime: u64,
    status: &str,
) -> Result<()> {
    session.check()?;
    if !session.account().starts_with("dandanplay:")
        || anime == 0
        || !matches!(status, "favorited" | "finished" | "abandoned")
    {
        return Err(Error::new("弹弹play 收藏参数不正确"));
    }
    let reply: serde_json::Value = request(
        "POST",
        "/api/v2/favorite",
        "",
        Some(serde_json::json!({
            "animeId":anime,"favoriteStatus":status,"rating":0
        })),
        Some(&session.secret),
    )
    .await?;
    acknowledged(reply)
}
fn acknowledged(reply: serde_json::Value) -> Result<()> {
    if reply["success"].as_bool() == Some(true) {
        Ok(())
    } else {
        Err(Error::new("弹弹play 未确认保存结果，请回读后重试"))
    }
}

pub use erika_catalog::resolve::FileResolution;

/// Shared by folder scanning and direct playback. The default order is always
/// dandanplay recognition, then filename/directory evidence with TMDB search.
/// A trusted existing identity is validated without another recognition call.
pub async fn resolve_file(
    client: &erika_catalog::Client,
    filename: &str,
    directory: &str,
    fingerprint: Option<(&str, u64)>,
    kind: Option<Kind>,
    known: Option<ProviderRef>,
) -> FileResolution {
    let hints = erika_catalog::names::with_directory(filename, directory);
    let degenerate_fingerprint = fingerprint
        .is_some_and(|(hash, size)| is_degenerate_hash(hash, size));
    let mut recognition_error = None;
    let mut recognition = if known.is_none() && !degenerate_fingerprint {
        if let Some((hash, size)) = fingerprint {
            match recognize(filename, hash, size).await {
                Ok(value) => value,
                Err(error) => {
                    recognition_error = Some(error.message);
                    None
                }
            }
        } else {
            None
        }
    } else {
        None
    };
    // When dandanplay is signed out or has not indexed a fansub hash yet,
    // query public Bangumi anime entries for an exact, unique title match
    // (disambiguated by `hints.year` when present) to supply authoritative
    // multilingual titles and premiere date while keeping TMDB strict year +
    // uniqueness verification intact.
    if known.is_none()
        && !degenerate_fingerprint
        && recognition.is_none()
        && kind.is_none()
        && !client.is_loopback()
        && !hints.titles.is_empty()
    {
        recognition = recognize_from_public_bangumi(&hints).await;
    }
    let fallback_season = hints.season;
    let fallback_episode = (hints.special_label.is_none() && hints.episodes.len() == 1)
        .then(|| hints.episodes[0])
        .filter(|&n| n > 0);
    // Keep the independently obtained danmaku evidence even if TMDB is down.
    let resolution =
        erika_catalog::resolve::resolve(client, hints, kind, recognition.clone(), known).await;
    if !matches!(resolution, Ok(erika_catalog::resolve::Resolution::Bound { .. }))
        && !resolution
            .as_ref()
            .is_ok_and(erika_catalog::resolve::Resolution::is_conflict)
        && let Some(rec) = recognition.as_mut()
        && rec.episode.is_some()
        && rec.special_label.is_none()
    {
        if rec.episode_number.is_none() {
            rec.episode_number = fallback_episode;
        }
        if rec.season_number.is_none() {
            rec.season_number = fallback_season;
        }
    }
    FileResolution {
        recognition,
        recognition_error,
        resolution,
    }
}

fn norm_title(value: &str) -> String {
    value
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn subject_exact_matches(subject: &super::bangumi::Subject, targets: &[String]) -> bool {
    subject
        .titles
        .iter()
        .chain(subject.aliases.iter())
        .any(|candidate| {
            let candidate = norm_title(candidate);
            !candidate.is_empty() && targets.iter().any(|target| target == &candidate)
        })
}

pub(crate) fn recognition_from_bangumi_subjects(
    hints: &erika_catalog::names::NameHints,
    subjects: &[super::bangumi::Subject],
) -> Option<Recognition> {
    let base_targets: Vec<String> = hints
        .titles
        .iter()
        .map(|t| norm_title(t))
        .filter(|t| !t.is_empty())
        .collect();
    if base_targets.is_empty() {
        return None;
    }
    let season_targets: Vec<String> = if let Some(season) = hints.season.filter(|&s| s > 1) {
        let cn = match season {
            2 => Some("二"),
            3 => Some("三"),
            4 => Some("四"),
            5 => Some("五"),
            6 => Some("六"),
            7 => Some("七"),
            8 => Some("八"),
            9 => Some("九"),
            10 => Some("十"),
            _ => None,
        };
        hints
            .titles
            .iter()
            .flat_map(|t| {
                let mut forms = vec![
                    norm_title(&format!("{t} 第{season}季")),
                    norm_title(&format!("{t} 第{season}期")),
                    norm_title(&format!("{t} {season}期")),
                    norm_title(&format!("{t} Season {season}")),
                ];
                if let Some(cn) = cn {
                    forms.push(norm_title(&format!("{t} 第{cn}季")));
                    forms.push(norm_title(&format!("{t} 第{cn}期")));
                }
                forms
            })
            .filter(|t| !t.is_empty())
            .collect()
    } else {
        Vec::new()
    };

    let pick_unique = |targets: &[String]| -> Option<&super::bangumi::Subject> {
        if targets.is_empty() {
            return None;
        }
        let mut matched: Vec<&super::bangumi::Subject> = Vec::new();
        for subject in subjects {
            if subject_exact_matches(subject, targets)
                && !matched.iter().any(|existing| existing.id == subject.id)
            {
                matched.push(subject);
            }
        }
        if let Some(target_year) = hints.year {
            matched.retain(|subject| {
                erika_catalog::resolve::earliest_premiere([subject.date.as_str()])
                    .is_some_and(|(year, _)| year == target_year)
            });
        }
        (matched.len() == 1).then(|| matched[0])
    };

    let (subject, season_specific) = if let Some(s) = pick_unique(&season_targets) {
        (s, true)
    } else if let Some(s) = pick_unique(&base_targets) {
        (s, false)
    } else {
        return None;
    };

    let (year, date) = erika_catalog::resolve::earliest_premiere([subject.date.as_str()])?;
    if subject.titles.is_empty() {
        return None;
    }
    let episodic = !hints.episodes.is_empty() || hints.season.is_some();
    Some(Recognition {
        titles: subject.titles.clone(),
        bangumi_subject: Some(ProviderRef {
            provider: Provider::Bangumi,
            scope: String::new(),
            kind: Kind::Subject,
            id: subject.id.to_string(),
        }),
        year: Some(year),
        // When the filename already pins a later season (`S02E01`) and we
        // matched the Season 1 Bangumi entry for the show's first-air year,
        // avoid passing Season 1's premiere date as if it belonged to Season 2.
        premiere_date: if hints.season.is_some_and(|s| s > 1) && !season_specific {
            None
        } else {
            Some(date)
        },
        kind: episodic.then_some(Kind::Tv),
        ..Default::default()
    })
}

async fn recognize_from_public_bangumi(
    hints: &erika_catalog::names::NameHints,
) -> Option<Recognition> {
    let mut queries = Vec::new();
    if let Some(season) = hints.season.filter(|&s| s > 1)
        && let Some(first) = hints.titles.first()
        && erika_catalog::names::sequel_base(first).is_none()
    {
        queries.push(format!("{first} 第{season}季"));
    }
    for title in hints.titles.iter().take(2) {
        let trimmed = title.trim();
        if !trimmed.is_empty() && !queries.iter().any(|q| q == trimmed) {
            queries.push(trimmed.to_string());
        }
    }
    queries.truncate(2);
    let mut subjects = Vec::new();
    for query in queries {
        if let Ok(found) = super::bangumi::search_subjects(&query).await {
            for subject in found {
                if !subjects
                    .iter()
                    .any(|existing: &super::bangumi::Subject| existing.id == subject.id)
                {
                    subjects.push(subject);
                }
            }
        }
    }
    recognition_from_bangumi_subjects(hints, &subjects)
}

/// MD5 of 0 bytes (`""`) and MD5 of 16 MiB of all-zero bytes (`0x00 * 16 MiB`).
/// Public hash databases are heavily polluted with all-zero hashes from
/// preallocated torrent files, returning unrelated shows on `/api/v2/match`.
const EMPTY_MD5: &str = "d41d8cd98f00b204e9800998ecf8427e";
const ZERO_16MIB_MD5: &str = "2c7ab85a893283e98c931e9511add182";

pub(crate) fn is_degenerate_hash(md5: &str, size: u64) -> bool {
    size == 0 || md5.eq_ignore_ascii_case(EMPTY_MD5) || md5.eq_ignore_ascii_case(ZERO_16MIB_MD5)
}

pub async fn recognize(file_name: &str, md5: &str, size: u64) -> Result<Option<Recognition>> {
    if file_name.len() > 4096 || md5.len() != 32 || !md5.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Error::new("识别文件参数不正确"));
    }
    if is_degenerate_hash(md5, size) {
        return Ok(None);
    }
    let token = super::token().ok_or_else(Error::sign_in)?;
    let reply:MatchReply=request("POST","/api/v2/match","",Some(serde_json::json!({"fileName":file_name,"fileHash":md5,"fileSize":size,"matchMode":"hashAndFileName"})),Some(&token)).await?;
    if !reply.success {
        return Err(Error::new("弹弹play 没能匹配"));
    }
    if !reply.is_matched {
        return Ok(None);
    }
    let mut unique_matches: Vec<&Matched> = Vec::new();
    for m in &reply.matches {
        if !unique_matches
            .iter()
            .any(|existing| existing.anime_id == m.anime_id && existing.episode_id == m.episode_id)
        {
            unique_matches.push(m);
        }
    }
    if unique_matches.len() != 1 {
        return Ok(None);
    }
    let matched = unique_matches[0];
    let details_id = matched.anime_id.to_string();
    let details = match details(&details_id, false).await {
        Ok(d) => Some(d),
        Err(_) => details(&details_id, true).await.ok(),
    };
    let mut result = evidence(matched, details.as_ref())?;
    if result.tmdb.is_empty()
        && let Some(subject) = result
            .bangumi_subject
            .as_ref()
            .and_then(|r| r.id.parse::<i64>().ok())
        && let Ok(bgm) = super::bangumi::subject(subject).await
    {
        let insert_at = result.titles.len().min(1);
        for name in bgm.titles {
            if !result.titles.contains(&name) {
                result.titles.insert(insert_at, name);
            }
        }
        if result.image_url.is_none() && !bgm.image_url.trim().is_empty() {
            result.image_url = Some(bgm.image_url.trim().to_owned());
        }
        if result.summary.is_none() && !bgm.summary.trim().is_empty() {
            result.summary = Some(bgm.summary.trim().to_owned());
        }
        if result.premiere_date.is_none()
            && let Some((year, date)) =
                erika_catalog::resolve::earliest_premiere([bgm.date.as_str()])
        {
            result.year = Some(year);
            result.premiere_date = Some(date);
        }
    }
    Ok(Some(result))
}

/// Automatic TMDB → dandanplay → Bangumi read-only bridge result.
#[derive(Clone, Debug, PartialEq)]
pub struct Bridge {
    pub bangumi: ProviderRef,
    pub dandanplay: Option<ProviderRef>,
    pub summary: String,
}

fn premiere_diff_days(premiere_date: &str, details: &Details) -> Option<i64> {
    let (t_y, t_m, t_d) = erika_catalog::resolve::parse_ymd(premiere_date)?;
    let (_, entry_date) = erika_catalog::resolve::earliest_premiere(
        details
            .seasons
            .iter()
            .filter_map(|s| s.air_date.as_deref())
            .chain(details.episodes.iter().filter_map(|e| e.air_date.as_deref())),
    )?;
    let (e_y, e_m, e_d) = erika_catalog::resolve::parse_ymd(&entry_date)?;
    let approx = |y: u16, m: u8, day: u8| i64::from(y) * 365 + i64::from(m) * 30 + i64::from(day);
    Some((approx(t_y, t_m, t_d) - approx(e_y, e_m, e_d)).abs())
}

fn premiere_matches(premiere_date: &str, details: &Details) -> bool {
    premiere_diff_days(premiere_date, details).is_none_or(|diff| diff <= 75)
}

fn strict_premiere_matches(premiere_date: &str, details: &Details) -> bool {
    premiere_diff_days(premiere_date, details).is_some_and(|diff| diff <= 75)
}

fn dandanplay_search_queries(titles: &[String]) -> Vec<String> {
    let mut queries = Vec::new();
    let mut push = |value: &str| {
        let trimmed = value.trim();
        if !trimmed.is_empty() && !queries.iter().any(|q| q == trimmed) {
            queries.push(trimmed.to_string());
        }
    };
    for title in titles.iter().take(3) {
        let trimmed = title.trim();
        if trimmed.is_empty() {
            continue;
        }
        push(trimmed);
        if let Some(stripped) = trimmed
            .strip_suffix('篇')
            .or_else(|| trimmed.strip_suffix('編'))
            .map(str::trim)
            && stripped.chars().count() >= 2
        {
            push(stripped);
        }
    }
    queries.truncate(5);
    queries
}

fn prioritize_dandanplay_items(
    items: Vec<super::Found>,
    titles: &[String],
    limit: usize,
) -> Vec<super::Found> {
    let first_fragments = titles
        .first()
        .map(|t| super::bangumi::distinctive_arc_fragments(std::slice::from_ref(t)))
        .unwrap_or_default();
    let all_fragments = super::bangumi::distinctive_arc_fragments(titles);
    let mut seen = std::collections::HashSet::new();
    let mut ranked: Vec<(u8, usize, super::Found)> = items
        .into_iter()
        .filter(|item| item.anime_id > 0 && seen.insert(item.anime_id))
        .enumerate()
        .map(|(idx, item)| {
            let title_norm = super::bangumi::norm_title(&item.anime_title);
            let bucket = if !first_fragments.is_empty()
                && first_fragments
                    .iter()
                    .any(|frag| title_norm.contains(frag.as_str()))
            {
                0
            } else if all_fragments
                .iter()
                .any(|frag| title_norm.contains(frag.as_str()))
            {
                1
            } else {
                2
            };
            (bucket, idx, item)
        })
        .collect();
    ranked.sort_by_key(|(bucket, idx, _)| (*bucket, *idx));
    ranked
        .into_iter()
        .take(limit)
        .map(|(_, _, item)| item)
        .collect()
}

fn detail_titles(details: &Details) -> Vec<String> {
    let mut out = Vec::new();
    let mut push = |value: &str| {
        let trimmed = value.trim();
        if !trimmed.is_empty() && !out.iter().any(|t| t == trimmed) {
            out.push(trimmed.to_string());
        }
    };
    push(&details.anime_title);
    for alias in &details.titles {
        push(&alias.title);
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BridgeMatch {
    Verified,
    UnlinkedTmdbFallback,
}

fn classify_dandanplay_bridge(
    work_ref: &ProviderRef,
    titles: &[String],
    season_number: Option<u32>,
    premiere_date: &str,
    details: &Details,
) -> Option<(BridgeMatch, ProviderRef)> {
    let bangumi = details.bangumi_ref()?;
    let tmdb_refs = details.tmdb_refs();
    if tmdb_refs.contains(work_ref) {
        return premiere_matches(premiere_date, details).then_some((BridgeMatch::Verified, bangumi));
    }
    // Dandanplay's onlineDatabases sometimes omits the TMDB link on newly aired
    // or split-stage seasons even when it already carries the Bangumi link.
    // Accept it only when there is no conflicting TMDB link, the air date
    // strictly matches, and the title matches the season/series query.
    if tmdb_refs.is_empty()
        && strict_premiere_matches(premiere_date, details)
        && super::bangumi::title_matches_query(&detail_titles(details), titles, season_number)
    {
        return Some((BridgeMatch::UnlinkedTmdbFallback, bangumi));
    }
    None
}

const DANDANPLAY_BRIDGE_SCAN_LIMIT: usize = 30;

/// Resolved TMDB → dandanplay bridge along with the full dandanplay episode list
/// so callers can persist `ProviderLink` and batch-create `DanmakuBinding`s
/// without issuing a redundant details request.
#[derive(Clone, Debug, PartialEq)]
pub struct DandanplayBridge {
    pub reference: ProviderRef,
    pub details: Details,
}

fn is_generic_season_title(title: &str) -> bool {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "specials"
            | "special"
            | "ova"
            | "oad"
            | "ona"
            | "sp"
            | "extra"
            | "extras"
            | "特别篇"
            | "特別篇"
            | "特典"
            | "番外"
            | "番外篇"
    ) {
        return true;
    }
    for prefix in ["season", "series", "part", "cour"] {
        if let Some(rest) = lower.strip_prefix(prefix) {
            let rest = rest.trim();
            if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                return true;
            }
        }
    }
    if let Some(rest) = lower.strip_prefix('s')
        && !rest.is_empty()
        && rest.chars().all(|c| c.is_ascii_digit())
    {
        return true;
    }
    if let Some(rest) = trimmed.strip_prefix('第') {
        let rest = rest.trim();
        for suffix in ["季", "期", "部分", "部", "章", "クール"] {
            if let Some(mid) = rest.strip_suffix(suffix) {
                let mid = mid.trim();
                if !mid.is_empty()
                    && mid.chars().all(|c| {
                        c.is_ascii_digit()
                            || matches!(
                                c,
                                '零' | '〇'
                                    | '一'
                                    | '二'
                                    | '两'
                                    | '三'
                                    | '四'
                                    | '五'
                                    | '六'
                                    | '七'
                                    | '八'
                                    | '九'
                                    | '十'
                                    | '百'
                            )
                    })
                {
                    return true;
                }
            }
        }
    }
    false
}

/// Ordered titles to search dandanplay for a TMDB work/season: distinctive arc
/// season title first (skipping generic labels like "第 1 季"), then original
/// title and localized title.
pub fn bridge_titles(
    work: &erika_catalog::MediaNode,
    season: Option<&erika_catalog::MediaNode>,
) -> Vec<String> {
    let mut titles = Vec::new();
    let mut push = |value: &str| {
        let trimmed = value.trim();
        if !trimmed.is_empty() && !titles.iter().any(|t| t == trimmed) {
            titles.push(trimmed.to_string());
        }
    };
    if let Some(season) = season
        && !is_generic_season_title(&season.title)
    {
        push(&season.title);
    }
    push(&work.original_title);
    push(&work.title);
    titles
}

async fn fetch_details_with_fallback(id: &str) -> Result<Details> {
    match details(id, true).await {
        Ok(d) => Ok(d),
        Err(_) => details(id, false).await,
    }
}

fn classify_dandanplay_subject(
    work_ref: &ProviderRef,
    titles: &[String],
    season_number: Option<u32>,
    premiere_date: &str,
    expected_bgm: Option<&str>,
    d: &Details,
) -> Option<BridgeMatch> {
    let bgm_match = expected_bgm.is_some_and(|expected| {
        d.bangumi_ref().is_some_and(|r| r.id == expected)
    });
    if bgm_match {
        return Some(BridgeMatch::Verified);
    }
    let tmdb_refs = d.tmdb_refs();
    if tmdb_refs.contains(work_ref) {
        return premiere_matches(premiere_date, d).then_some(BridgeMatch::Verified);
    }
    if expected_bgm.is_none()
        && tmdb_refs.is_empty()
        && strict_premiere_matches(premiere_date, d)
        && super::bangumi::title_matches_query(&detail_titles(d), titles, season_number)
    {
        return Some(BridgeMatch::UnlinkedTmdbFallback);
    }
    None
}

/// Resolve a TMDB work/season to its unique dandanplay subject and full
/// episode list, reusing an existing persisted `dandanplay` subject ID when
/// present (only 1 details request). Requires a signed-in dandanplay account.
pub async fn resolve_dandanplay_bridge(
    work_ref: &ProviderRef,
    titles: &[String],
    season_number: Option<u32>,
    premiere_date: &str,
    bangumi_subject: Option<i64>,
    existing_dandanplay_id: Option<&str>,
) -> Option<DandanplayBridge> {
    let token = super::token()?;
    if let Some(ddp_id) = existing_dandanplay_id.map(str::trim).filter(|s| !s.is_empty())
        && let Ok(d) = fetch_details_with_fallback(ddp_id).await
        && d.anime_id > 0
        && premiere_matches(premiere_date, &d)
    {
        return Some(DandanplayBridge {
            reference: ProviderRef {
                provider: Provider::Dandanplay,
                scope: String::new(),
                kind: Kind::Subject,
                id: d.anime_id.to_string(),
            },
            details: d,
        });
    }
    let expected_bgm = bangumi_subject
        .filter(|id| *id > 0)
        .map(|id| id.to_string());
    let mut seen_ids = std::collections::HashSet::new();
    let mut fallback_candidates: Vec<DandanplayBridge> = Vec::new();
    for query_text in dandanplay_search_queries(titles) {
        let query = format!("?keyword={}", super::encode(&query_text));
        let Ok(reply) = read_from::<super::SearchReply>(
            GATEWAYS,
            "/api/v2/search/anime",
            &query,
            Some(&token),
        )
        .await
        else {
            continue;
        };
        if !reply.success {
            continue;
        }
        let mut verified: Vec<DandanplayBridge> = Vec::new();
        for item in prioritize_dandanplay_items(reply.animes, titles, DANDANPLAY_BRIDGE_SCAN_LIMIT)
        {
            if !seen_ids.insert(item.anime_id) {
                continue;
            }
            let id_str = item.anime_id.to_string();
            let Ok(d) = fetch_details_with_fallback(&id_str).await else {
                continue;
            };
            let Some(kind) = classify_dandanplay_subject(
                work_ref,
                titles,
                season_number,
                premiere_date,
                expected_bgm.as_deref(),
                &d,
            ) else {
                continue;
            };
            let bridge = DandanplayBridge {
                reference: ProviderRef {
                    provider: Provider::Dandanplay,
                    scope: String::new(),
                    kind: Kind::Subject,
                    id: id_str,
                },
                details: d,
            };
            match kind {
                BridgeMatch::Verified => verified.push(bridge),
                BridgeMatch::UnlinkedTmdbFallback => fallback_candidates.push(bridge),
            }
        }
        verified.dedup_by(|a, b| a.reference == b.reference);
        if verified.len() == 1 {
            return verified.pop();
        }
    }
    fallback_candidates.dedup_by(|a, b| a.reference == b.reference);
    (fallback_candidates.len() == 1)
        .then(|| fallback_candidates.pop())
        .flatten()
}

fn find_dandanplay_episode_by_number(details: &Details, episode_number: u32) -> Option<&Episode> {
    if episode_number == 0 {
        return None;
    }
    let mut matches: Vec<&Episode> = Vec::new();
    for ep in &details.episodes {
        if ep.episode_id == 0 {
            continue;
        }
        let label = ep.episode_number.trim();
        if !label.is_empty()
            && label.bytes().all(|b| b.is_ascii_digit())
            && label.parse::<u32>().ok() == Some(episode_number)
            && !matches.iter().any(|existing| existing.episode_id == ep.episode_id)
        {
            matches.push(ep);
        }
    }
    (matches.len() == 1).then(|| matches[0])
}

fn find_dandanplay_movie_episode(details: &Details) -> Option<&Episode> {
    let mut valid: Vec<&Episode> = Vec::new();
    for ep in &details.episodes {
        if ep.episode_id > 0 && !valid.iter().any(|existing| existing.episode_id == ep.episode_id) {
            valid.push(ep);
        }
    }
    if valid.len() == 1 {
        return Some(valid[0]);
    }
    if let Some(ep) = find_dandanplay_episode_by_number(details, 1) {
        return Some(ep);
    }
    let movie_labeled: Vec<&Episode> = valid
        .into_iter()
        .filter(|ep| {
            let label = ep.episode_number.trim();
            label.eq_ignore_ascii_case("movie") || label == "正片"
        })
        .collect();
    (movie_labeled.len() == 1).then(|| movie_labeled[0])
}

/// Map a bound TMDB `Episode` (regular season only) or `Movie` onto an exact,
/// unique dandanplay episode inside `details`, returning a non-manual
/// `DanmakuBinding` (`fingerprint_verified: false`).
pub fn danmaku_binding_for_media(
    file: i64,
    revision: u64,
    media: &erika_catalog::MediaNode,
    details: &Details,
) -> Option<erika_catalog::DanmakuBinding> {
    let ep = match media.kind {
        Kind::Episode => {
            if media.season_number == Some(0) {
                return None;
            }
            let episode_number = media.episode_number.filter(|&n| n > 0)?;
            find_dandanplay_episode_by_number(details, episode_number)?
        }
        Kind::Movie => find_dandanplay_movie_episode(details)?,
        _ => return None,
    };
    let anime_title = details.anime_title.trim();
    let ep_title = ep.episode_title.trim();
    let ep_label = ep.episode_number.trim();
    let display = (!anime_title.is_empty()).then(|| erika_catalog::DanmakuDisplay {
        anime_title: anime_title.to_owned(),
        episode_title: (!ep_title.is_empty()).then(|| ep_title.to_owned()),
        season_number: media.season_number,
        episode_number: media.episode_number,
        episode_label: (!ep_label.is_empty()).then(|| ep_label.to_owned()),
    });
    Some(erika_catalog::DanmakuBinding {
        file,
        reference: ProviderRef {
            provider: Provider::Dandanplay,
            scope: String::new(),
            kind: Kind::Episode,
            id: ep.episode_id.to_string(),
        },
        media: Some(media.id.clone()),
        manual: false,
        fingerprint_verified: false,
        shift_seconds: 0.0,
        user_shift_seconds: 0.0,
        revision,
        display,
    })
}

/// Bridge a TMDB work/season (optionally already linked to a Bangumi subject)
/// to its unique dandanplay subject using authenticated dandanplay search.
pub async fn bridge_dandanplay(
    work_ref: &ProviderRef,
    titles: &[String],
    premiere_date: &str,
    bangumi_subject: Option<i64>,
) -> Option<ProviderRef> {
    resolve_dandanplay_bridge(work_ref, titles, None, premiere_date, bangumi_subject, None)
        .await
        .map(|b| b.reference)
}

/// Bridge a TMDB work/season to its Bangumi subject using dandanplay first
/// (existing dandanplay link or authenticated dandanplay search whose
/// `onlineDatabases` verifies the TMDB work or strictly matches air date and
/// title when TMDB is not yet linked), then Bangumi's public date+title search.
pub async fn bridge_bangumi(
    work_ref: &ProviderRef,
    titles: &[String],
    season_number: Option<u32>,
    premiere_date: &str,
    existing_dandanplay_id: Option<&str>,
) -> Option<Bridge> {
    if let Some(ddp_id) = existing_dandanplay_id
        && let Ok(d) = details(ddp_id, true).await
        && premiere_matches(premiere_date, &d)
        && let Some(bangumi) = d.bangumi_ref()
    {
        return Some(Bridge {
            bangumi,
            dandanplay: None,
            summary: d.summary,
        });
    }
    if let Some(token) = super::token() {
        let mut seen_ids = std::collections::HashSet::new();
        let mut fallback_candidates = Vec::new();
        for query_text in dandanplay_search_queries(titles) {
            let query = format!("?keyword={}", super::encode(&query_text));
            let Ok(reply) = read_from::<super::SearchReply>(
                GATEWAYS,
                "/api/v2/search/anime",
                &query,
                Some(&token),
            )
            .await
            else {
                continue;
            };
            if !reply.success {
                continue;
            }
            let mut verified = Vec::new();
            for item in
                prioritize_dandanplay_items(reply.animes, titles, DANDANPLAY_BRIDGE_SCAN_LIMIT)
            {
                if !seen_ids.insert(item.anime_id) {
                    continue;
                }
                let id_str = item.anime_id.to_string();
                let Ok(d) = details(&id_str, true).await else {
                    continue;
                };
                let Some((kind, bangumi)) =
                    classify_dandanplay_bridge(work_ref, titles, season_number, premiere_date, &d)
                else {
                    continue;
                };
                let bridge = Bridge {
                    bangumi,
                    dandanplay: Some(ProviderRef {
                        provider: Provider::Dandanplay,
                        scope: String::new(),
                        kind: Kind::Subject,
                        id: id_str,
                    }),
                    summary: d.summary,
                };
                match kind {
                    BridgeMatch::Verified => verified.push(bridge),
                    BridgeMatch::UnlinkedTmdbFallback => fallback_candidates.push(bridge),
                }
            }
            verified.dedup_by(|a, b| a.bangumi == b.bangumi);
            if verified.len() == 1 {
                return verified.pop();
            }
        }
        fallback_candidates.dedup_by(|a, b| a.bangumi == b.bangumi);
        if fallback_candidates.len() == 1 {
            return fallback_candidates.pop();
        }
    }
    let subject = super::bangumi::find_subject(titles, season_number, premiere_date).await?;
    let dandanplay = bridge_dandanplay(work_ref, titles, premiere_date, Some(subject.id)).await;
    Some(Bridge {
        bangumi: ProviderRef {
            provider: Provider::Bangumi,
            scope: String::new(),
            kind: Kind::Subject,
            id: subject.id.to_string(),
        },
        dandanplay,
        summary: subject.summary,
    })
}

/// Read online danmaku independently from the TMDB content binding.
pub async fn comments(episode: i64) -> Result<(String, usize)> {
    if episode <= 0 {
        return Err(Error::new("弹弹play 集数标识不正确"));
    }
    let token = super::token().ok_or_else(Error::sign_in)?;
    let reply: super::CommentsReply = request(
        "GET",
        &format!("/api/v2/comment/{episode}"),
        "?withRelated=true&chConvert=1",
        None,
        Some(&token),
    )
    .await?;
    Ok(super::kernel_comments(reply.comments))
}

const GATEWAYS: &[&str] = &[
    "https://nipaplay.aimes-soft.com/dandanplay",
    "http://43.142.85.190/dandanplay",
];
static PREFERRED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// The public cache lives on the second gateway; try it first while keeping
/// full failover to the other gateway.
static PUBLIC_PREFERRED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);

async fn read_from<T: DeserializeOwned>(
    gateways: &[&str],
    path: &str,
    query: &str,
    token: Option<&str>,
) -> Result<T> {
    use base64::Engine as _;
    use sha2::Digest as _;
    use std::sync::atomic::Ordering;
    if gateways.is_empty() {
        return Err(Error::new("弹弹play 暂时无法连接"));
    }
    #[cfg(not(target_arch = "wasm32"))]
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    #[cfg(target_arch = "wasm32")]
    let timestamp = (js_sys::Date::now() / 1000.) as i64;
    let signature =
        base64::engine::general_purpose::STANDARD.encode(sha2::Sha256::digest(format!(
            "{}{}{}{}",
            super::APP_ID,
            timestamp,
            path,
            super::APP_SECRET
        )));
    let timestamp = timestamp.to_string();
    let public = path.starts_with("/public/");
    let authorization = token
        .filter(|_| !public)
        .map(|token| format!("Bearer {token}"));
    let mut headers = vec![
        ("Accept", "application/json"),
        ("User-Agent", "NipaPlay/1.0"),
        ("X-AppId", super::APP_ID),
        ("X-Timestamp", timestamp.as_str()),
        ("X-Signature", signature.as_str()),
    ];
    if let Some(value) = &authorization {
        headers.push(("Authorization", value));
    }
    let slot = if public {
        &PUBLIC_PREFERRED
    } else {
        &PREFERRED
    };
    let shared = std::ptr::eq(gateways, GATEWAYS);
    let first = if shared {
        slot.load(Ordering::Relaxed) % gateways.len()
    } else {
        0
    };
    let mut last = Error::new("弹弹play 暂时无法连接");
    for step in 0..gateways.len() {
        let index = (first + step) % gateways.len();
        let base = gateways[index];
        let response = erika_catalog::http::get(
            &format!("{base}{path}{query}"),
            &headers,
            std::time::Duration::from_secs(15),
            8 * 1024 * 1024,
            true,
        )
        .await;
        let Ok(response) = response else { continue };
        if matches!(response.status, 401 | 403) {
            return Err(Error::sign_in());
        }
        if !(200..300).contains(&response.status) {
            last = Error::new(format!("弹弹play 请求失败（{}）", response.status));
            continue;
        }
        if shared {
            slot.store(index, Ordering::Relaxed);
        }
        let parsed = if public && let Ok(text) = std::str::from_utf8(&response.body) {
            let origin = base.trim_end_matches("/dandanplay");
            let resolved = text.replace(
                "\"/dandanplay/public/images/",
                &format!("\"{origin}/dandanplay/public/images/"),
            );
            serde_json::from_str(&resolved)
        } else {
            serde_json::from_slice(&response.body)
        };
        match parsed {
            Ok(value) => return Ok(value),
            Err(_) => last = Error::new("弹弹play 回答格式不正确"),
        }
    }
    Err(last)
}

async fn request<T: DeserializeOwned>(
    method: &str,
    path: &str,
    query: &str,
    body: Option<serde_json::Value>,
    token: Option<&str>,
) -> Result<T> {
    if method == "GET" && body.is_none() {
        return read_from(GATEWAYS, path, query, token).await;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        super::request(method, path, query, body, token)
    }
    #[cfg(target_arch = "wasm32")]
    {
        use base64::Engine as _;
        use sha2::Digest as _;
        let timestamp = (js_sys::Date::now() / 1000.) as i64;
        let signature =
            base64::engine::general_purpose::STANDARD.encode(sha2::Sha256::digest(format!(
                "{}{}{}{}",
                super::APP_ID,
                timestamp,
                path,
                super::APP_SECRET
            )));
        let mut last = Error::new("弹弹play 暂时无法连接");
        for base in [
            "https://nipaplay.aimes-soft.com/dandanplay",
            "http://43.142.85.190/dandanplay",
        ]
        .into_iter()
        .take(if super::may_retry(method, path) { 2 } else { 1 })
        {
            let mut req = gloo_net::http::Request::get(&format!("{base}{path}{query}"))
                .method(
                    method
                        .try_into()
                        .map_err(|_| Error::new("请求方法不正确"))?,
                )
                .header("X-AppId", super::APP_ID)
                .header("X-Timestamp", &timestamp.to_string())
                .header("X-Signature", &signature);
            if let Some(token) = token {
                req = req.header("Authorization", &format!("Bearer {token}"));
            }
            let response = if let Some(body) = &body {
                req.json(body)
                    .map_err(|_| Error::new("请求格式不正确"))?
                    .send()
                    .await
            } else {
                req.send().await
            };
            let Ok(response) = response else { continue };
            if matches!(response.status(), 401 | 403) {
                return Err(Error::sign_in());
            }
            if !response.ok() {
                last = Error::new(format!("弹弹play 请求失败（{}）", response.status()));
                continue;
            }
            if response
                .headers()
                .get("Content-Length")
                .and_then(|n| n.parse::<usize>().ok())
                .is_some_and(|n| n > 8 * 1024 * 1024)
            {
                return Err(Error::new("弹弹play 回答过大"));
            }
            let text = response
                .text()
                .await
                .map_err(|_| Error::new("弹弹play 回答不完整"))?;
            if text.len() > 8 * 1024 * 1024 {
                return Err(Error::new("弹弹play 回答过大"));
            }
            return serde_json::from_str(&text).map_err(|_| Error::new("弹弹play 回答格式不正确"));
        }
        Err(last)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn public_calendar_is_signed_but_never_gets_account_credentials() {
        use std::{
            io::{Read, Write},
            net::TcpListener,
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let worker = std::thread::spawn(move || {
            for public in [true, false] {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(std::time::Duration::from_secs(3)))
                    .unwrap();
                let mut header = Vec::new();
                let mut byte = [0];
                while !header.ends_with(b"\r\n\r\n") {
                    assert!(header.len() < 8192);
                    stream.read_exact(&mut byte).unwrap();
                    header.push(byte[0]);
                }
                let header = String::from_utf8(header).unwrap().to_ascii_lowercase();
                assert!(header.contains("x-signature:"));
                assert!(header.contains("x-timestamp:"));
                assert_eq!(
                    header.contains("authorization: bearer test-only-token"),
                    !public
                );
                let body = "{\"success\":true,\"bangumiList\":[{\"animeId\":42,\"animeTitle\":\"Calendar\",\"imageUrl\":\"/dandanplay/public/images/cover.jpg\"}]}";
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        let base_with_prefix = format!("{base}/dandanplay");
        for path in ["/public/season", "/api/v2/bangumi/shin"] {
            let result: super::super::ShinReply = futures_lite::future::block_on(read_from(
                &[&base_with_prefix],
                path,
                "",
                Some("test-only-token"),
            ))
            .unwrap();
            assert!(result.success);
            assert_eq!(result.bangumi_list[0].anime_id, 42);
            if path.starts_with("/public/") {
                assert_eq!(
                    result.bangumi_list[0].image_url,
                    format!("{base}/dandanplay/public/images/cover.jpg")
                );
            } else {
                assert_eq!(
                    result.bangumi_list[0].image_url,
                    "/dandanplay/public/images/cover.jpg"
                );
            }
        }
        worker.join().unwrap();
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn comments_follows_302_redirect_without_forwarding_authorization() {
        use std::{
            io::{Read, Write},
            net::TcpListener,
        };
        let cdn = TcpListener::bind("127.0.0.1:0").unwrap();
        let cdn_addr = cdn.local_addr().unwrap();
        let gateway = TcpListener::bind("127.0.0.1:0").unwrap();
        let gateway_base = format!("http://{}/dandanplay", gateway.local_addr().unwrap());

        let gw_thread = std::thread::spawn(move || {
            let (mut stream, _) = gateway.accept().unwrap();
            let mut req = Vec::new();
            let mut byte = [0];
            while !req.ends_with(b"\r\n\r\n") {
                stream.read_exact(&mut byte).unwrap();
                req.push(byte[0]);
            }
            let text = String::from_utf8(req).unwrap().to_ascii_lowercase();
            assert!(text.contains("authorization: bearer secret-token"));
            let location = format!("http://{cdn_addr}/comments.json");
            write!(
                stream,
                "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
        });

        let cdn_thread = std::thread::spawn(move || {
            let (mut stream, _) = cdn.accept().unwrap();
            let mut req = Vec::new();
            let mut byte = [0];
            while !req.ends_with(b"\r\n\r\n") {
                stream.read_exact(&mut byte).unwrap();
                req.push(byte[0]);
            }
            let text = String::from_utf8(req).unwrap().to_ascii_lowercase();
            assert!(!text.contains("authorization:"));
            let body = r#"{"count":1,"comments":[{"cid":7,"p":"12.5,1,16777215,u","m":"hello"}]}"#;
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });

        let reply: super::super::CommentsReply = futures_lite::future::block_on(read_from(
            &[&gateway_base],
            "/api/v2/comment/123",
            "?withRelated=true&chConvert=1",
            Some("secret-token"),
        ))
        .unwrap();
        assert_eq!(reply.comments.len(), 1);
        assert_eq!(reply.comments[0].m, "hello");
        gw_thread.join().unwrap();
        cdn_thread.join().unwrap();
    }

    #[test]
    fn service_ids_special_labels_and_shifts_survive_without_arithmetic() {
        let details:Details=serde_json::from_value(serde_json::json!({"animeId":42,"bangumiId":"tmdb-tv-100","animeTitle":"Title","seasons":[{"id":"opaque-season","name":"SP"}],"episodes":[{"episodeId":42009999,"seasonId":"opaque-season","episodeNumber":"12.5"}],"onlineDatabases":[{"name":"TMDB","url":"https://www.themoviedb.org/tv/100-title"},{"name":"Bangumi","url":"https://bgm.tv/subject/123"}]})).unwrap();
        let matched = Matched {
            anime_id: 42,
            episode_id: 42009999,
            shift: -2.5,
            ..Default::default()
        };
        let r = evidence(&matched, Some(&details)).unwrap();
        assert_eq!(r.season_number, None);
        assert_eq!(r.episode_number, None);
        assert_eq!(r.special_label.as_deref(), Some("12.5"));
        assert_eq!(r.provider_season_id.as_deref(), Some("opaque-season"));
        assert_eq!(r.shift_seconds, -2.5);
        assert_eq!(r.tmdb[0].id, "100");
        assert_eq!(r.bangumi_subject.unwrap().id, "123");
        assert_eq!(r.work.unwrap().id, "tmdb-tv-100");
        assert_eq!(evidence(&matched, None).unwrap().episode_number, None);

        let dated: Details = serde_json::from_value(serde_json::json!({
            "animeId": 42,
            "animeTitle": "青之芦苇 第二季",
            "type": "tvseries",
            "titles": [{"language": "别名", "title": "Ao Ashi Season 2"}],
            "episodes": [{"episodeId": 42009999, "episodeNumber": "1", "airDate": "2026-10-04T00:00:00"}]
        }))
        .unwrap();
        let dated = evidence(&matched, Some(&dated)).unwrap();
        assert_eq!(dated.kind, Some(Kind::Tv));
        assert_eq!(dated.year, Some(2026));
        assert_eq!(dated.premiere_date.as_deref(), Some("2026-10-04"));
        assert!(dated.titles.iter().any(|t| t == "Ao Ashi Season 2"));
    }
    #[test]
    fn labels_are_not_inferred_from_provider_season_ids_or_url_lookalikes() {
        let mut details = Details {
            anime_id: 1,
            bangumi_id: "123".into(),
            episodes: vec![Episode {
                episode_id: 2,
                season_id: "0".into(),
                episode_number: "C1".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let matched = Matched {
            anime_id: 1,
            episode_id: 2,
            ..Default::default()
        };
        let r = evidence(&matched, Some(&details)).unwrap();
        assert!(r.bangumi_subject.is_none());
        assert!(r.season_number.is_none());
        assert!(r.episode_number.is_none());
        details.episodes[0].episode_number = "S00E01".into();
        let r = evidence(&matched, Some(&details)).unwrap();
        assert_eq!(r.season_number, Some(0));
        assert_eq!(r.episode_number, Some(1));
        assert!(bangumi_url("https://bgm.tv.evil.invalid/subject/123").is_none());
        assert!(bangumi_url("https://evil@bgm.tv/subject/123").is_none());
        details.anime_id = 3;
        assert!(evidence(&matched, Some(&details)).is_err());
        let nulls:Details=serde_json::from_value(serde_json::json!({"animeId":1,"bangumiId":null,"onlineDatabases":null,"episodes":null,"seasons":null})).unwrap();
        assert!(nulls.episodes.is_empty());
    }

    #[test]
    fn premiere_matches_accepts_same_season_and_rejects_other_season() {
        let mut s4 = Details::default();
        s4.episodes.push(Episode {
            episode_id: 192420001,
            episode_number: "1".into(),
            air_date: Some("2026-04-08T00:00:00".into()),
            ..Default::default()
        });
        assert!(premiere_matches("2026-04-08", &s4));
        assert!(premiere_matches("2026-04-01", &s4));
        // Season 1 (2016) must never accept Season 4 (2026) via an inherited root link.
        assert!(!premiere_matches("2016-04-04", &s4));
        assert!(!premiere_matches("2025-01-10", &s4));
        assert!(strict_premiere_matches("2026-04-08", &s4));
        assert!(!strict_premiere_matches("", &s4));
        assert!(!strict_premiere_matches("2026-04-08", &Details::default()));
    }

    #[test]
    fn dandanplay_bridge_queries_prioritization_and_unlinked_tmdb_fallback() {
        let titles = vec![
            "飙马野郎篇".to_string(),
            "ジョジョの奇妙な冒険".to_string(),
            "JOJO的奇妙冒险".to_string(),
        ];
        let queries = dandanplay_search_queries(&titles);
        assert_eq!(
            queries,
            vec![
                "飙马野郎篇",
                "飙马野郎",
                "ジョジョの奇妙な冒険",
                "JOJO的奇妙冒险"
            ]
        );

        // Long franchise list (> 10 items): the arc-matched season entry beyond index 10
        // is ranked first instead of being truncated.
        let mut found: Vec<crate::Found> = (1..=14)
            .map(|id| crate::Found {
                anime_id: id,
                anime_title: format!("JOJO的奇妙冒险 第{id}部"),
                image_url: String::new(),
                summary: String::new(),
                type_description: "tvseries".into(),
                episode_count: 24,
                rating: 0.0,
            })
            .collect();
        found.push(crate::Found {
            anime_id: 999,
            anime_title: "飙马野郎 JOJO的奇妙冒险 第一赛段".into(),
            image_url: String::new(),
            summary: String::new(),
            type_description: "web".into(),
            episode_count: 11,
            rating: 0.0,
        });
        let prioritized = prioritize_dandanplay_items(found, &titles, 10);
        assert_eq!(prioritized[0].anime_id, 999);

        let work_ref = ProviderRef {
            provider: Provider::Tmdb,
            scope: String::new(),
            kind: Kind::Tv,
            id: "45790".into(),
        };

        // Entry with Bangumi link + matching air date + matching title, but TMDB not yet linked.
        let unlinked_tmdb: Details = serde_json::from_value(serde_json::json!({
            "animeId": 999,
            "animeTitle": "飙马野郎 JOJO的奇妙冒险 第一赛段",
            "bangumiUrl": "https://bgm.tv/subject/551918",
            "episodes": [{"episodeId": 9990001, "episodeNumber": "1", "airDate": "2026-03-19T00:00:00"}]
        }))
        .unwrap();
        let (kind, bgm) =
            classify_dandanplay_bridge(&work_ref, &titles, Some(6), "2026-03-19", &unlinked_tmdb)
                .unwrap();
        assert_eq!(kind, BridgeMatch::UnlinkedTmdbFallback);
        assert_eq!(bgm.id, "551918");

        // Entry linked to a DIFFERENT TMDB show must be rejected even with same date & title.
        let conflicting_tmdb: Details = serde_json::from_value(serde_json::json!({
            "animeId": 998,
            "animeTitle": "飙马野郎 JOJO的奇妙冒险 第一赛段",
            "bangumiUrl": "https://bgm.tv/subject/551918",
            "onlineDatabases": [{"name": "TMDB", "url": "https://www.themoviedb.org/tv/999999"}],
            "episodes": [{"episodeId": 9980001, "episodeNumber": "1", "airDate": "2026-03-19T00:00:00"}]
        }))
        .unwrap();
        assert!(
            classify_dandanplay_bridge(
                &work_ref,
                &titles,
                Some(6),
                "2026-03-19",
                &conflicting_tmdb
            )
            .is_none()
        );
    }

    #[test]
    fn bangumi_public_recognition_supplies_year_and_titles_only_on_unique_exact_match() {
        let frieren = super::super::bangumi::Subject {
            id: 400602,
            name: "葬送のフリーレン".into(),
            name_cn: "葬送的芙莉莲".into(),
            titles: vec!["葬送的芙莉莲".into(), "葬送のフリーレン".into()],
            aliases: vec!["Sousou no Frieren".into()],
            date: "2023-09-29".into(),
            ..Default::default()
        };
        let frieren_s2 = super::super::bangumi::Subject {
            id: 515759,
            name: "葬送のフリーレン 第2期".into(),
            name_cn: "葬送的芙莉莲 第二季".into(),
            titles: vec!["葬送的芙莉莲 第二季".into(), "葬送のフリーレン 第2期".into()],
            aliases: vec!["Sousou no Frieren Season 2".into()],
            date: "2026-01-16".into(),
            ..Default::default()
        };

        // Romaji fansub filename matches via exact Bangumi alias.
        let hints = erika_catalog::names::parse(
            "[LoliHouse] Sousou no Frieren - 01 [WebRip 1080p HEVC-10bit AAC].mkv",
        );
        let rec = recognition_from_bangumi_subjects(&hints, &[frieren.clone(), frieren_s2.clone()])
            .unwrap();
        assert_eq!(rec.year, Some(2023));
        assert_eq!(rec.premiere_date.as_deref(), Some("2023-09-29"));
        assert_eq!(rec.kind, Some(Kind::Tv));
        assert_eq!(rec.titles, ["葬送的芙莉莲", "葬送のフリーレン"]);
        assert!(rec.episode.is_none());

        // Season 2 filename matches Season 2 entry and carries Season 2 premiere date.
        let hints_s2 = erika_catalog::names::parse("[ANi] 葬送的芙莉莲 第二季 - 01 [1080P].mp4");
        let rec_s2 =
            recognition_from_bangumi_subjects(&hints_s2, &[frieren.clone(), frieren_s2.clone()])
                .unwrap();
        assert_eq!(rec_s2.year, Some(2026));
        assert_eq!(rec_s2.premiere_date.as_deref(), Some("2026-01-16"));

        // Ambiguous duplicate exact matches must be rejected.
        let duplicate = super::super::bangumi::Subject {
            id: 999999,
            titles: vec!["葬送的芙莉莲".into()],
            aliases: vec!["Sousou no Frieren".into()],
            date: "2020-01-01".into(),
            ..Default::default()
        };
        assert!(
            recognition_from_bangumi_subjects(&hints, &[frieren.clone(), duplicate]).is_none()
        );

        // Year hint disambiguates identically titled remakes (e.g. 2003 FMA vs 2009 FA).
        let fma_2003 = super::super::bangumi::Subject {
            id: 315,
            name: "鋼の錬金術師".into(),
            name_cn: "钢之炼金术师".into(),
            titles: vec!["钢之炼金术师".into(), "鋼の錬金術師".into()],
            aliases: vec!["Fullmetal Alchemist".into()],
            date: "2003-10-04".into(),
            ..Default::default()
        };
        let fma_2009 = super::super::bangumi::Subject {
            id: 1428,
            name: "鋼の錬金術師 FULLMETAL ALCHEMIST".into(),
            name_cn: "钢之炼金术师 FULLMETAL ALCHEMIST".into(),
            titles: vec![
                "钢之炼金术师 FULLMETAL ALCHEMIST".into(),
                "鋼の錬金術師 FULLMETAL ALCHEMIST".into(),
            ],
            aliases: vec![
                "Fullmetal Alchemist".into(),
                "Fullmetal Alchemist: Brotherhood".into(),
            ],
            date: "2009-04-05".into(),
            ..Default::default()
        };
        let fma_hints = erika_catalog::names::with_directory(
            "[Anime Time] Fullmetal Alchemist - 015.mkv",
            "Fullmetal Alchemist (2003) Season 2",
        );
        let rec_2003 =
            recognition_from_bangumi_subjects(&fma_hints, &[fma_2003.clone(), fma_2009.clone()])
                .expect("year=2003 disambiguates FMA 2003");
        assert_eq!(rec_2003.bangumi_subject.unwrap().id, "315");
        assert_eq!(rec_2003.year, Some(2003));
        assert_eq!(rec_2003.titles, ["钢之炼金术师", "鋼の錬金術師"]);
        assert_eq!(rec_2003.premiere_date, None);

        // Wrong year must never force-bind across years.
        let wrong_year = erika_catalog::names::parse("Fullmetal Alchemist (2005) - 01.mkv");
        assert!(
            recognition_from_bangumi_subjects(&wrong_year, &[fma_2003, fma_2009]).is_none()
        );

        // Sequel with show's first-air year still resolves authoritative show titles via S1.
        let frieren_dir_s2 = erika_catalog::names::with_directory(
            "Sousou no Frieren - 01.mkv",
            "Sousou no Frieren (2023) Season 2",
        );
        let rec_seq =
            recognition_from_bangumi_subjects(&frieren_dir_s2, &[frieren, frieren_s2])
                .expect("S1 year=2023 resolves show titles for S2");
        assert_eq!(rec_seq.year, Some(2023));
        assert_eq!(rec_seq.premiere_date, None);
        assert_eq!(rec_seq.titles, ["葬送的芙莉莲", "葬送のフリーレン"]);
    }

    #[test]
    fn danmaku_binding_for_media_maps_regular_episodes_and_movies_without_guessing_specials() {
        let details = Details {
            anime_id: 136,
            anime_title: "钢之炼金术师".into(),
            episodes: vec![
                Episode {
                    episode_id: 1360001,
                    episode_number: "1".into(),
                    episode_title: "挑战太阳的人".into(),
                    ..Default::default()
                },
                Episode {
                    episode_id: 1360015,
                    episode_number: "15".into(),
                    episode_title: "伊修巴尔大屠杀".into(),
                    ..Default::default()
                },
                Episode {
                    episode_id: 1369001,
                    episode_number: "S1".into(),
                    episode_title: "特典".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let work_ref = ProviderRef::tmdb(Kind::Tv, 37863).unwrap();
        let work_id = erika_catalog::MediaId::for_ref(&work_ref);
        let s1_id = erika_catalog::MediaId::for_ref(&ProviderRef::tmdb(Kind::Season, 378631).unwrap());
        let ep15 = erika_catalog::MediaNode {
            id: erika_catalog::MediaId::for_ref(&ProviderRef::tmdb(Kind::Episode, 3786315).unwrap()),
            kind: Kind::Episode,
            parent: Some(s1_id.clone()),
            root: work_id.clone(),
            season_number: Some(1),
            episode_number: Some(15),
            original_label: "S01E15".into(),
            title: "伊修巴尔大屠杀".into(),
            original_title: String::new(),
            overview: String::new(),
            date: String::new(),
            original_language: "ja".into(),
            runtime_minutes: None,
            reference: Some(ProviderRef::tmdb(Kind::Episode, 3786315).unwrap()),
            artwork: Default::default(),
            revision: 0,
        };
        let binding = danmaku_binding_for_media(7, 2, &ep15, &details).unwrap();
        assert_eq!(binding.file, 7);
        assert_eq!(binding.revision, 2);
        assert_eq!(binding.reference.provider, Provider::Dandanplay);
        assert_eq!(binding.reference.id, "1360015");
        assert!(!binding.manual);
        assert!(!binding.fingerprint_verified);
        assert_eq!(binding.media.as_ref(), Some(&ep15.id));
        assert_eq!(
            binding.display.as_ref().unwrap().anime_title,
            "钢之炼金术师"
        );

        // Season 0 special must never map to regular episode 1.
        let mut s0_ep1 = ep15.clone();
        s0_ep1.season_number = Some(0);
        s0_ep1.episode_number = Some(1);
        assert!(danmaku_binding_for_media(7, 0, &s0_ep1, &details).is_none());

        // Movie maps to sole episode entry.
        let movie_details = Details {
            anime_id: 500,
            anime_title: "香巴拉的征服者".into(),
            episodes: vec![Episode {
                episode_id: 5000001,
                episode_number: "Movie".into(),
                episode_title: "正片".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let movie_ref = ProviderRef::tmdb(Kind::Movie, 1000).unwrap();
        let movie_id = erika_catalog::MediaId::for_ref(&movie_ref);
        let movie_node = erika_catalog::MediaNode {
            id: movie_id.clone(),
            kind: Kind::Movie,
            parent: None,
            root: movie_id,
            season_number: None,
            episode_number: None,
            original_label: String::new(),
            title: "香巴拉的征服者".into(),
            original_title: String::new(),
            overview: String::new(),
            date: "2005-07-23".into(),
            original_language: "ja".into(),
            runtime_minutes: None,
            reference: Some(movie_ref),
            artwork: Default::default(),
            revision: 0,
        };
        let movie_binding = danmaku_binding_for_media(9, 0, &movie_node, &movie_details).unwrap();
        assert_eq!(movie_binding.reference.id, "5000001");
    }

    #[test]
    fn recognize_ignores_degenerate_zero_and_empty_hashes() {
        assert!(is_degenerate_hash(ZERO_16MIB_MD5, 899_577_140));
        assert!(is_degenerate_hash(&ZERO_16MIB_MD5.to_ascii_uppercase(), 899_577_140));
        assert!(is_degenerate_hash(EMPTY_MD5, 100));
        assert!(is_degenerate_hash("13c7fb49bf975120626d213217357a0b", 0));
        assert!(!is_degenerate_hash("13c7fb49bf975120626d213217357a0b", 899_577_140));

        // Must short-circuit to Ok(None) before requiring a login token or HTTP call.
        let res_zero = futures_lite::future::block_on(recognize(
            "[Nix-Raws] Kusuriya no Hitorigoto S01E55.mkv",
            ZERO_16MIB_MD5,
            899_577_140,
        ))
        .unwrap();
        assert!(res_zero.is_none());

        let res_empty = futures_lite::future::block_on(recognize(
            "empty.mkv",
            EMPTY_MD5,
            0,
        ))
        .unwrap();
        assert!(res_empty.is_none());
    }
}
