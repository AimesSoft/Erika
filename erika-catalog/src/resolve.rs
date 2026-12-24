//! Evidence-based resolution. File recognition is supplied by the dandanplay
//! adapter first; only its unresolved result proceeds to filename/TMDB search.
use crate::names::NameHints;
use crate::{
    BindingItem, Client, DanmakuDisplay, Kind, MediaId, MediaNode, Provider, ProviderRef, Result,
    artwork::Artwork, tmdb,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Recognition {
    pub work: Option<ProviderRef>,
    pub episode: Option<ProviderRef>,
    pub tmdb: Vec<ProviderRef>,
    pub titles: Vec<String>,
    pub season_number: Option<u32>,
    pub episode_number: Option<u32>,
    /// Opaque provider season ID and original episode label, never TMDB positions.
    #[serde(default)]
    pub provider_season_id: Option<String>,
    #[serde(default)]
    pub episode_label: Option<String>,
    #[serde(default)]
    pub episode_title: Option<String>,
    #[serde(default)]
    pub summary: Option<String>,
    #[serde(default)]
    pub image_url: Option<String>,
    pub special_label: Option<String>,
    pub shift_seconds: f64,
    pub bangumi_subject: Option<ProviderRef>,
    /// Earliest premiere year and date (`YYYY-MM-DD`) reported for the
    /// recognized provider entry, and its media kind when unambiguous.
    #[serde(default)]
    pub year: Option<u16>,
    #[serde(default)]
    pub premiere_date: Option<String>,
    #[serde(default)]
    pub kind: Option<Kind>,
}

/// Fallback library nodes synthesized from a verified dandanplay recognition
/// when TMDB is unreachable or cannot uniquely resolve the show yet.
#[derive(Clone, Debug, PartialEq)]
pub struct FallbackResolved {
    pub root: MediaNode,
    pub nodes: Vec<MediaNode>,
    pub items: Vec<BindingItem>,
    pub evidence: String,
}

pub fn danmaku_display(recognition: &Recognition) -> Option<DanmakuDisplay> {
    let anime_title = recognition
        .titles
        .iter()
        .map(|s| s.trim())
        .find(|s| !s.is_empty())?
        .to_owned();
    let episode_title = recognition
        .episode_title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let episode_label = recognition
        .episode_label
        .as_deref()
        .or(recognition.special_label.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    Some(DanmakuDisplay {
        anime_title,
        episode_title,
        season_number: recognition.season_number,
        episode_number: recognition.episode_number,
        episode_label,
    })
}

/// Build deterministic fallback library nodes (`Provider::Dandanplay`) from a
/// verified dandanplay recognition. Never invents episode numbers for unnumbered
/// specials or incomplete recognitions.
pub fn fallback_from_recognition(recognition: &Recognition) -> Option<FallbackResolved> {
    let work_provider = recognition
        .work
        .as_ref()
        .filter(|r| r.provider == Provider::Dandanplay && !r.id.trim().is_empty())?;
    let ep_provider = recognition
        .episode
        .as_ref()
        .filter(|r| r.provider == Provider::Dandanplay && !r.id.trim().is_empty())?;
    let title = recognition
        .titles
        .iter()
        .map(|s| s.trim())
        .find(|s| !s.is_empty())?
        .to_owned();
    let original_title = recognition
        .titles
        .iter()
        .map(|s| s.trim())
        .find(|s| !s.is_empty() && *s != title.as_str())
        .unwrap_or("")
        .to_owned();
    let overview = recognition
        .summary
        .as_deref()
        .map(str::trim)
        .unwrap_or("")
        .to_owned();
    let date = recognition
        .premiere_date
        .clone()
        .or_else(|| recognition.year.map(|y| format!("{y:04}-01-01")))
        .unwrap_or_default();

    if recognition.kind == Some(Kind::Movie) {
        let work_ref = ProviderRef::dandanplay(Kind::Movie, work_provider.id.trim()).ok()?;
        let work_id = MediaId::for_ref(&work_ref);
        let root = MediaNode {
            id: work_id.clone(),
            kind: Kind::Movie,
            parent: None,
            root: work_id.clone(),
            season_number: None,
            episode_number: None,
            original_label: String::new(),
            title,
            original_title,
            overview,
            date,
            original_language: String::new(),
            runtime_minutes: None,
            reference: Some(work_ref),
            artwork: Artwork::default(),
            revision: 0,
        };
        root.validate().ok()?;
        return Some(FallbackResolved {
            nodes: vec![root.clone()],
            items: vec![BindingItem {
                media: work_id,
                start_seconds: None,
                end_seconds: None,
            }],
            root,
            evidence: "弹弹play识别兜底入库（待TMDB升级）".into(),
        });
    }

    if recognition.special_label.is_some() {
        return None;
    }
    let episode_number = recognition.episode_number.filter(|&n| n > 0)?;
    let season_number = recognition.season_number.unwrap_or(1);
    let work_ref = ProviderRef::dandanplay(Kind::Tv, work_provider.id.trim()).ok()?;
    let season_ref = ProviderRef::dandanplay(
        Kind::Season,
        format!("{}:s{season_number}", work_provider.id.trim()),
    )
    .ok()?;
    let episode_ref = ProviderRef::dandanplay(Kind::Episode, ep_provider.id.trim()).ok()?;
    let work_id = MediaId::for_ref(&work_ref);
    let season_id = MediaId::for_ref(&season_ref);
    let episode_id = MediaId::for_ref(&episode_ref);
    let root = MediaNode {
        id: work_id.clone(),
        kind: Kind::Tv,
        parent: None,
        root: work_id.clone(),
        season_number: None,
        episode_number: None,
        original_label: String::new(),
        title,
        original_title,
        overview,
        date: date.clone(),
        original_language: String::new(),
        runtime_minutes: None,
        reference: Some(work_ref),
        artwork: Artwork::default(),
        revision: 0,
    };
    let season = MediaNode {
        id: season_id.clone(),
        kind: Kind::Season,
        parent: Some(work_id.clone()),
        root: work_id.clone(),
        season_number: Some(season_number),
        episode_number: None,
        original_label: String::new(),
        title: if season_number == 0 {
            "特别篇".into()
        } else {
            format!("第 {season_number} 季")
        },
        original_title: String::new(),
        overview: String::new(),
        date,
        original_language: String::new(),
        runtime_minutes: None,
        reference: Some(season_ref),
        artwork: Artwork::default(),
        revision: 0,
    };
    let ep_title = recognition
        .episode_title
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("第 {episode_number} 集"));
    let episode = MediaNode {
        id: episode_id.clone(),
        kind: Kind::Episode,
        parent: Some(season_id),
        root: work_id,
        season_number: Some(season_number),
        episode_number: Some(episode_number),
        original_label: recognition.episode_label.clone().unwrap_or_default(),
        title: ep_title,
        original_title: String::new(),
        overview: String::new(),
        date: String::new(),
        original_language: String::new(),
        runtime_minutes: None,
        reference: Some(episode_ref),
        artwork: Artwork::default(),
        revision: 0,
    };
    root.validate().ok()?;
    season.validate().ok()?;
    episode.validate().ok()?;
    Some(FallbackResolved {
        nodes: vec![root.clone(), season, episode],
        items: vec![BindingItem {
            media: episode_id,
            start_seconds: None,
            end_seconds: None,
        }],
        root,
        evidence: "弹弹play识别兜底入库（待TMDB升级）".into(),
    })
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Resolved {
    pub work: tmdb::Work,
    pub season: Option<tmdb::Season>,
    pub items: Vec<BindingItem>,
    pub recognition: Option<Recognition>,
    pub evidence: String,
}
impl Resolved {
    pub fn nodes(&self) -> Vec<MediaNode> {
        let mut nodes = vec![self.work.node.clone()];
        nodes.extend(self.work.seasons.clone());
        if let Some(season) = &self.season {
            if let Some(known) = nodes.iter_mut().find(|n| n.id == season.node.id) {
                *known = season.node.clone();
            }
            nodes.extend(season.episodes.clone());
        }
        nodes
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Resolution {
    Bound {
        result: Resolved,
    },
    Pending {
        candidates: Vec<MediaNode>,
        recognition: Option<Recognition>,
        reason: String,
        /// True when filename/directory evidence contradicts provider
        /// recognition (work title, kind, season/episode, or conflicting TMDB
        /// identities). Conflicting results must never fallback-bind into the
        /// library or auto-attach danmaku.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        conflict: bool,
    },
}

impl Resolution {
    /// Whether this resolution recorded an explicit conflict between local
    /// file evidence and provider recognition. Also recognizes legacy
    /// serialized pending reasons containing `"冲突"`.
    pub fn is_conflict(&self) -> bool {
        match self {
            Resolution::Pending { conflict: true, .. } => true,
            Resolution::Pending { reason, .. } => reason.contains("冲突"),
            Resolution::Bound { .. } => false,
        }
    }
}

/// Independent recognition evidence survives a failed metadata request.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FileResolution {
    pub recognition: Option<Recognition>,
    pub recognition_error: Option<String>,
    pub resolution: Result<Resolution>,
}

pub fn tmdb_url(value: &str) -> Option<ProviderRef> {
    let url = url::Url::parse(value).ok()?;
    if !matches!(url.scheme(), "https" | "http")
        || !matches!(
            url.host_str(),
            Some("www.themoviedb.org" | "themoviedb.org")
        )
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return None;
    }
    let pieces: Vec<_> = url.path_segments()?.filter(|s| !s.is_empty()).collect();
    if pieces.len() != 2 {
        return None;
    }
    let kind = match pieces[0] {
        "tv" => Kind::Tv,
        "movie" => Kind::Movie,
        _ => return None,
    };
    let id = pieces[1].split('-').next()?.parse().ok()?;
    ProviderRef::tmdb(kind, id).ok()
}
fn normal(value: &str) -> String {
    value
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}
/// Name equality alone is insufficient. An explicit year is required for an
/// automatic search binding; a verified source reference bypasses name search.
pub fn accept_search(hints: &NameHints, page: &tmdb::SearchPage) -> Option<ProviderRef> {
    if page.total_pages > 1 || page.page != 1 {
        return None;
    }
    let year = hints.year?.to_string();
    let candidates: Vec<_> = page
        .results
        .iter()
        .filter(|node| {
            node.date.starts_with(&format!("{year}-"))
                && hints.titles.iter().any(|name| {
                    let name = normal(name);
                    !name.is_empty()
                        && (name == normal(&node.title) || name == normal(&node.original_title))
                })
        })
        .collect();
    if candidates.len() != 1 {
        return None;
    }
    candidates[0].reference.clone()
}

#[derive(Clone, Debug)]
pub struct WorkSearch {
    pub candidates: Vec<MediaNode>,
    pub accepted: Option<ProviderRef>,
}

/// The file resolver and calendar enrichment use the same identity rule. A
/// competing failed, ambiguous or paginated query cannot prove uniqueness.
/// Sequel labels search for the work name; a TV work found that way is only
/// accepted when its own season list shows a season airing in the hinted year.
pub async fn search_work(
    client: &Client,
    hints: &NameHints,
    kind: Option<Kind>,
) -> Result<WorkSearch> {
    let kinds: Vec<_> = kind
        .filter(|k| matches!(k, Kind::Tv | Kind::Movie))
        .map_or(vec![Kind::Tv, Kind::Movie], |k| vec![k]);
    let bases = base_titles(hints);
    let mut queries: Vec<&String> = Vec::new();
    for title in hints.titles.iter() {
        let query = bases
            .iter()
            .find(|(full, _)| full == title)
            .map_or(title, |(_, base)| base);
        if !queries.contains(&query) {
            queries.push(query);
        }
    }
    let mut pages = Vec::new();
    let mut last_error = None;
    let query_list: Vec<&String> = queries.into_iter().take(4).collect();
    for title in &query_list {
        let mut title_pages = Vec::new();
        let mut title_error = None;
        for kind in &kinds {
            match client.search(*kind, title, hints.year, 1).await {
                Ok(page) => title_pages.push(page),
                Err(error) => {
                    title_error = Some(error.clone());
                    last_error = Some(error);
                }
            }
        }
        let title_complete = title_error.is_none()
            && !title_pages.is_empty()
            && title_pages
                .iter()
                .all(|p| p.page == 1 && p.total_pages <= 1);
        if title_complete {
            let mut probe = combine_search(hints, title_pages.clone(), true);
            if probe.accepted.is_none() {
                probe.accepted = continuing(client, hints, &probe.candidates).await?;
            }
            if probe.accepted.is_some() {
                return Ok(probe);
            }
        }
        pages.extend(title_pages);
    }
    if pages.is_empty()
        && let Some(error) = last_error
    {
        return Err(error);
    }
    let complete = last_error.is_none() && pages.iter().all(|p| p.page == 1 && p.total_pages <= 1);
    let mut search = combine_search(hints, pages, complete);
    if search.accepted.is_none() && complete {
        search.accepted = continuing(client, hints, &search.candidates).await?;
    }
    if search.accepted.is_none() && complete {
        search.accepted =
            verify_english_search(client, hints, &kinds, &query_list, &search.candidates).await?;
    }
    Ok(search)
}

fn has_ascii_alphabetic(text: &str) -> bool {
    text.chars().any(|c| c.is_ascii_alphabetic())
}

/// When the client queries TMDB in a non-English locale (such as `zh-CN`), a
/// foreign-language show (e.g. `ja`) returns localized Chinese and original
/// Japanese titles that cannot literally match an English filename title like
/// `Fullmetal Alchemist (2003)`. Re-verify using TMDB's `en-US` search while
/// enforcing the exact same completeness, year, title equality and uniqueness
/// rules.
async fn verify_english_search(
    client: &Client,
    hints: &NameHints,
    kinds: &[Kind],
    queries: &[&String],
    candidates: &[MediaNode],
) -> Result<Option<ProviderRef>> {
    if client.language.to_ascii_lowercase().starts_with("en") {
        return Ok(None);
    }
    let Some(year) = hints.year else {
        return Ok(None);
    };
    let year_prefix = format!("{year}-");
    let has_verifiable_candidate = candidates.iter().any(|node| {
        !node.original_language.eq_ignore_ascii_case("en")
            && (node.date.starts_with(&year_prefix)
                || (node.kind == Kind::Tv
                    && node
                        .date
                        .get(..4)
                        .and_then(|y| y.parse::<u16>().ok())
                        .is_none_or(|y| y < year)))
    });
    if !has_verifiable_candidate {
        return Ok(None);
    }
    let latin_queries: Vec<&String> = queries
        .iter()
        .copied()
        .filter(|q| has_ascii_alphabetic(q))
        .collect();
    if latin_queries.is_empty() {
        return Ok(None);
    }
    let mut en_pages = Vec::new();
    let mut had_error = false;
    for title in latin_queries {
        let mut title_pages = Vec::new();
        let mut title_error = false;
        for kind in kinds {
            match client
                .search_with_language(*kind, title, hints.year, 1, "en-US")
                .await
            {
                Ok(page) => title_pages.push(page),
                Err(_) => {
                    title_error = true;
                    had_error = true;
                }
            }
        }
        let title_complete = !title_error
            && !title_pages.is_empty()
            && title_pages
                .iter()
                .all(|p| p.page == 1 && p.total_pages <= 1);
        if title_complete {
            let mut probe = combine_search(hints, title_pages.clone(), true);
            if probe.accepted.is_none() {
                probe.accepted = continuing(client, hints, &probe.candidates).await?;
            }
            if probe.accepted.is_some() {
                return Ok(probe.accepted);
            }
        }
        en_pages.extend(title_pages);
    }
    let en_complete = !had_error
        && !en_pages.is_empty()
        && en_pages.iter().all(|p| p.page == 1 && p.total_pages <= 1);
    if !en_complete {
        return Ok(None);
    }
    let mut search = combine_search(hints, en_pages, true);
    if search.accepted.is_none() {
        search.accepted = continuing(client, hints, &search.candidates).await?;
    }
    Ok(search.accepted)
}

fn base_titles(hints: &NameHints) -> Vec<(String, String)> {
    hints
        .titles
        .iter()
        .filter_map(|t| crate::names::sequel_base(t).map(|(base, _)| (t.clone(), base)))
        .collect()
}

fn named(node: &MediaNode, names: &[String]) -> bool {
    names.iter().any(|name| {
        let name = normal(name);
        !name.is_empty() && (name == normal(&node.title) || name == normal(&node.original_title))
    })
}

/// A long-running series is listed under its first air date. Candidates with
/// the exact (then the sequel-free) name that started before the hinted year,
/// or whose date is unknown, must show a regular season airing that year.
async fn continuing(
    client: &Client,
    hints: &NameHints,
    candidates: &[MediaNode],
) -> Result<Option<ProviderRef>> {
    let Some(year) = hints.year else {
        return Ok(None);
    };
    let bases: Vec<String> = base_titles(hints).into_iter().map(|(_, b)| b).collect();
    for names in [&hints.titles, &bases] {
        let earlier: Vec<_> = candidates
            .iter()
            .filter(|n| n.kind == Kind::Tv && named(n, names))
            .filter(|n| {
                n.date
                    .get(..4)
                    .and_then(|y| y.parse::<u16>().ok())
                    .is_none_or(|y| y < year)
            })
            .take(4)
            .collect();
        let mut found = Vec::new();
        for node in earlier {
            let Some(reference) = &node.reference else {
                continue;
            };
            let mut work = client.work(reference).await?;
            if !work.airs_in(year) {
                let regular_count = work
                    .seasons
                    .iter()
                    .filter(|s| s.season_number.is_some_and(|n| n > 0))
                    .count();
                if regular_count <= 1 {
                    work = client.with_episode_groups(work).await;
                }
            }
            if work.airs_in(year) {
                found.push(reference.clone());
            }
        }
        match found.len() {
            0 => continue,
            1 => return Ok(found.pop()),
            _ => return Ok(None),
        }
    }
    Ok(None)
}

fn combine_search(hints: &NameHints, pages: Vec<tmdb::SearchPage>, complete: bool) -> WorkSearch {
    let complete = complete && pages.iter().all(|p| p.page == 1 && p.total_pages <= 1);
    let mut candidates = Vec::new();
    for page in pages {
        for candidate in page.results {
            if !candidates.iter().any(|n: &MediaNode| n.id == candidate.id) {
                candidates.push(candidate);
            }
        }
    }
    let accepted = if complete {
        let page = tmdb::SearchPage {
            results: candidates.clone(),
            page: 1,
            total_pages: 1,
        };
        accept_search(hints, &page).or_else(|| {
            // A separate catalogue entry for the sequel, under the work name.
            let bases: Vec<String> = base_titles(hints).into_iter().map(|(_, b)| b).collect();
            (!bases.is_empty())
                .then(|| {
                    accept_search(
                        &NameHints {
                            titles: bases,
                            ..hints.clone()
                        },
                        &page,
                    )
                })
                .flatten()
        })
    } else {
        None
    };
    WorkSearch {
        candidates,
        accepted,
    }
}

fn is_cjk_char(c: char) -> bool {
    matches!(
        c as u32,
        0x3040..=0x30FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xF900..=0xFAFF
            | 0xAC00..=0xD7AF
    )
}

fn is_cjk_stop_char(c: char) -> bool {
    matches!(
        c,
        '的' | '之' | 'の' | '与' | '和' | '在' | '第' | '季' | '期' | '篇' | '话' | '話'
            | '集' | '新' | '剧' | '劇' | '场' | '場' | '版' | '动' | '動' | '画' | '畫'
            | '续' | '續' | '完' | '结' | '結' | '前' | '后' | '後' | '上' | '中' | '下'
            | '全' | '部' | '章' | '回' | '物' | '语' | '語'
    )
}

fn cjk_chars(value: &str) -> Vec<char> {
    value
        .chars()
        .filter(|&c| is_cjk_char(c) && !is_cjk_stop_char(c))
        .collect()
}

fn is_latin_stop_word(word: &str) -> bool {
    matches!(
        word,
        "the" | "of" | "no" | "to" | "wa" | "ga" | "ni" | "wo" | "de" | "mo" | "in" | "on"
            | "at" | "and" | "or" | "for" | "with" | "from" | "by" | "is" | "are" | "was"
            | "be" | "season" | "part" | "cour" | "tv" | "movie" | "film" | "ova" | "oad"
            | "sp" | "special" | "vol" | "bd" | "bdrip" | "web" | "webrip" | "webdl" | "raws"
            | "sub" | "dub" | "dual" | "audio" | "eng" | "chs" | "cht" | "jp" | "jpn" | "sc"
            | "tc" | "new" | "2nd" | "3rd" | "4th" | "ii" | "iii" | "iv"
    )
}

fn latin_words(value: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for ch in value.chars() {
        if ch.is_ascii_alphabetic() {
            cur.push(ch.to_ascii_lowercase());
        } else if !cur.is_empty() {
            let word = std::mem::take(&mut cur);
            if word.len() >= 2 && !is_latin_stop_word(&word) {
                out.push(word);
            }
        }
    }
    if cur.len() >= 2 && !is_latin_stop_word(&cur) {
        out.push(cur);
    }
    out
}

fn latin_word_matches(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let a_stem = a.strip_suffix('s').filter(|s| s.len() >= 3).unwrap_or(a);
    let b_stem = b.strip_suffix('s').filter(|s| s.len() >= 3).unwrap_or(b);
    if a_stem == b_stem {
        return true;
    }
    let (short, long) = if a_stem.len() <= b_stem.len() {
        (a_stem, b_stem)
    } else {
        (b_stem, a_stem)
    };
    short.len() >= 4 && (long.starts_with(short) || long.contains(short))
}

fn is_acronym_of(short: &str, long: &str) -> bool {
    let s: String = short
        .chars()
        .filter(|c| c.is_ascii_alphabetic())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    if !(2..=6).contains(&s.len()) || short.contains(' ') {
        return false;
    }
    let initials: String = long
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter_map(|w| w.chars().find(|c| c.is_ascii_alphabetic()))
        .map(|c| c.to_ascii_lowercase())
        .collect();
    initials.len() >= s.len() && (initials == s || initials.starts_with(&s))
}

/// Returns `true` only when filename/directory titles and recognized work
/// titles share a script family (both have substantive CJK or both have
/// substantive Latin) and have zero overlap. When `require_multi_latin` is
/// `true` (used when no TMDB `en-US` title can be consulted), Latin-only
/// disagreement requires at least two distinct Latin candidate titles so an
/// English filename vs a Romaji-only alias list is never falsely rejected.
fn titles_conflict(
    hint_titles: &[String],
    candidate_titles: &[String],
    require_multi_latin: bool,
) -> bool {
    let expand = |titles: &[String]| -> Vec<String> {
        let mut out = Vec::new();
        for t in titles {
            let trimmed = t.trim();
            if !trimmed.is_empty() {
                out.push(trimmed.to_owned());
                if let Some((base, _)) = crate::names::sequel_base(trimmed)
                    && !base.trim().is_empty()
                {
                    out.push(base.trim().to_owned());
                }
            }
        }
        out
    };
    let hints = expand(hint_titles);
    let cands = expand(candidate_titles);
    if hints.is_empty() || cands.is_empty() {
        return false;
    }
    for h in &hints {
        let nh = normal(h);
        if nh.is_empty() {
            continue;
        }
        let nh_chars = nh.chars().count();
        for c in &cands {
            let nc = normal(c);
            if nc.is_empty() {
                continue;
            }
            let nc_chars = nc.chars().count();
            if nh == nc
                || (nh_chars >= 3 && nc.contains(&nh))
                || (nc_chars >= 3 && nh.contains(&nc))
                || is_acronym_of(h, c)
                || is_acronym_of(c, h)
            {
                return false;
            }
        }
    }
    let hint_cjk: Vec<char> = hints.iter().flat_map(|t| cjk_chars(t)).collect();
    let cand_cjk: Vec<char> = cands.iter().flat_map(|t| cjk_chars(t)).collect();
    let comparable_cjk = hint_cjk.len() >= 2 && cand_cjk.len() >= 2;
    if comparable_cjk && hint_cjk.iter().any(|ch| cand_cjk.contains(ch)) {
        return false;
    }
    let hint_latin: Vec<String> = hints.iter().flat_map(|t| latin_words(t)).collect();
    let cand_latin: Vec<String> = cands.iter().flat_map(|t| latin_words(t)).collect();
    let hint_latin_letters: usize = hint_latin.iter().map(|w| w.len()).sum();
    let distinct_cand_latin_titles = cands
        .iter()
        .filter(|t| !latin_words(t).is_empty())
        .map(|t| normal(t))
        .collect::<std::collections::HashSet<_>>()
        .len();
    let hint_latin_substantive = hint_latin.len() >= 2 || hint_latin_letters >= 5;
    let cand_latin_sufficient = if require_multi_latin {
        distinct_cand_latin_titles >= 2
    } else {
        !cand_latin.is_empty()
    };
    let comparable_latin = hint_latin_substantive && cand_latin_sufficient;
    if comparable_latin
        && hint_latin
            .iter()
            .any(|hw| cand_latin.iter().any(|cw| latin_word_matches(hw, cw)))
    {
        return false;
    }
    comparable_cjk || comparable_latin
}

async fn work_title_conflicts(
    client: &Client,
    filename_titles: &[String],
    recognition: &Recognition,
    work: &tmdb::Work,
) -> bool {
    if filename_titles.is_empty() {
        return false;
    }
    let mut candidate_titles = recognition.titles.clone();
    if !work.node.title.trim().is_empty() {
        candidate_titles.push(work.node.title.clone());
    }
    if !work.node.original_title.trim().is_empty() {
        candidate_titles.push(work.node.original_title.clone());
    }
    if !titles_conflict(filename_titles, &candidate_titles, false) {
        return false;
    }
    // Give Latin/English filenames a chance to match the work's TMDB `en-US`
    // title before declaring a conflict (e.g. `Demon Slayer` vs Romaji-only
    // `Kimetsu no Yaiba`).
    if let Some(reference) = &work.node.reference
        && let Some(en) = client.english_title(reference).await
    {
        candidate_titles.push(en);
        return titles_conflict(filename_titles, &candidate_titles, false);
    }
    true
}

pub async fn resolve(
    client: &Client,
    hints: NameHints,
    kind: Option<Kind>,
    recognition: Option<Recognition>,
    known: Option<ProviderRef>,
) -> Result<Resolution> {
    let filename_titles = hints.titles.clone();
    let mut references = Vec::new();
    if let Some(known) = &known {
        references.push(known.clone());
    } else if let Some(recognition) = &recognition {
        for reference in &recognition.tmdb {
            if !references.contains(reference) {
                references.push(reference.clone());
            }
        }
    }
    if references.len() == 1 {
        let work = client.work(&references[0]).await?;
        if known.is_none()
            && let Some(rec) = &recognition
            && work_title_conflicts(client, &filename_titles, rec, &work).await
        {
            return Ok(Resolution::Pending {
                candidates: vec![work.node],
                recognition,
                reason: "文件名与识别结果的作品冲突".into(),
                conflict: true,
            });
        }
        return locate(client, work, &hints, recognition, "明确TMDB身份").await;
    }
    if references.len() > 1 {
        return Ok(Resolution::Pending {
            candidates: Vec::new(),
            recognition,
            reason: "来源给出了互相冲突的 TMDB 身份，请确认作品".into(),
            conflict: true,
        });
    }
    let mut hints = hints;
    let mut kind = kind;
    if let Some(recognition) = &recognition {
        hints.year = hints.year.or(recognition.year);
        kind = kind.or(recognition.kind);
        // Try authoritative provider titles first so noisy filename/folder
        // variants cannot crowd them out of `.take(4)` or break pagination
        // completeness on an otherwise unambiguous match.
        if !recognition.titles.is_empty() {
            let provider_hints = NameHints {
                titles: recognition.titles.clone(),
                ..hints.clone()
            };
            let provider_search = search_work(client, &provider_hints, kind).await?;
            if let Some(reference) = provider_search.accepted {
                let work = client.work(&reference).await?;
                if work_title_conflicts(client, &filename_titles, recognition, &work).await {
                    return Ok(Resolution::Pending {
                        candidates: vec![work.node],
                        recognition: Some(recognition.clone()),
                        reason: "文件名与识别结果的作品冲突".into(),
                        conflict: true,
                    });
                }
                return locate(
                    client,
                    work,
                    &hints,
                    Some(recognition.clone()),
                    "识别标题、年份及唯一TMDB候选一致",
                )
                .await;
            }
            let mut merged_titles = recognition.titles.clone();
            for title in &hints.titles {
                if !merged_titles.contains(title) {
                    merged_titles.push(title.clone());
                }
            }
            hints.titles = merged_titles;
        }
    }
    let search = search_work(client, &hints, kind).await?;
    if let Some(reference) = search.accepted {
        let work = client.work(&reference).await?;
        if let Some(rec) = &recognition
            && work_title_conflicts(client, &filename_titles, rec, &work).await
        {
            return Ok(Resolution::Pending {
                candidates: vec![work.node],
                recognition,
                reason: "文件名与识别结果的作品冲突".into(),
                conflict: true,
            });
        }
        return locate(
            client,
            work,
            &hints,
            recognition,
            "文件名、年份及唯一TMDB候选一致",
        )
        .await;
    }
    if let Some(rec) = &recognition {
        if titles_conflict(&filename_titles, &rec.titles, true) {
            return Ok(Resolution::Pending {
                candidates: search.candidates,
                recognition,
                reason: "文件名与识别结果的作品冲突".into(),
                conflict: true,
            });
        }
        if hints.season.is_some()
            && hints.episodes.len() == 1
            && rec.episode_number.is_some_and(|n| hints.episodes[0] != n)
        {
            return Ok(Resolution::Pending {
                candidates: search.candidates,
                recognition,
                reason: "文件名与识别结果的集位置冲突".into(),
                conflict: true,
            });
        }
    }
    Ok(Resolution::Pending {
        candidates: search.candidates,
        recognition,
        reason: "作品不唯一或缺少年份等证据，请选择作品".into(),
        conflict: false,
    })
}

pub async fn locate(
    client: &Client,
    work: tmdb::Work,
    hints: &NameHints,
    recognition: Option<Recognition>,
    evidence: &str,
) -> Result<Resolution> {
    if work.node.kind == Kind::Movie {
        if !hints.episodes.is_empty() || hints.season.is_some() {
            return Ok(Resolution::Pending {
                candidates: vec![work.node],
                recognition,
                reason: "电影候选与文件季集信息冲突".into(),
                conflict: true,
            });
        }
        let work = client.with_artwork(work).await;
        let items = vec![BindingItem {
            media: work.node.id.clone(),
            start_seconds: None,
            end_seconds: None,
        }];
        return Ok(Resolution::Bound {
            result: Resolved {
                work,
                season: None,
                items,
                recognition,
                evidence: evidence.into(),
            },
        });
    }
    let mut season_number = hints.season;
    if let Some(recognized) = &recognition {
        if season_number.is_some()
            && recognized.season_number.is_some()
            && season_number != recognized.season_number
        {
            return Ok(Resolution::Pending {
                candidates: vec![work.node],
                recognition,
                reason: "文件名与识别结果的季位置冲突".into(),
                conflict: true,
            });
        }
        season_number = season_number.or(recognized.season_number);
    }
    // SP1 is not S00E01. Only an explicit season/episode or verified mapping
    // locates specials. A single real regular season can disambiguate an
    // ordinary episode, without inventing season 1.
    let special = hints.special_label.is_some()
        || recognition
            .as_ref()
            .is_some_and(|r| r.special_label.is_some());
    let premiere_days = recognition
        .as_ref()
        .and_then(|r| r.premiere_date.as_deref())
        .and_then(parse_days);
    let abs_gt_recognized = hints.season.is_none()
        && hints.episodes.len() == 1
        && hints.absolute.zip(recognition.as_ref().and_then(|r| r.episode_number)).is_some_and(
            |(abs, ep)| abs > ep,
        );
    let needs_group_split = {
        let regular: Vec<_> = work
            .seasons
            .iter()
            .filter(|s| s.season_number != Some(0))
            .collect();
        regular.len() <= 1
            && (season_number.is_some_and(|n| n > 1)
                || abs_gt_recognized
                || (!regular.is_empty()
                    && premiere_days
                        .zip(parse_days(&regular[0].date))
                        .is_some_and(|(entry, season)| entry - season > 120)))
    };
    let work = if needs_group_split {
        client.with_episode_groups(work).await
    } else {
        work
    };
    if season_number.is_none() && !special {
        let regular: Vec<_> = work
            .seasons
            .iter()
            .filter(|s| s.season_number != Some(0))
            .collect();
        let premiere = premiere_days;
        if regular.len() == 1 {
            // A provider subject premiering a cour or more after TMDB's sole
            // season uses relative episode numbers, not S01E01.
            let combined_later_cour = premiere
                .zip(parse_days(&regular[0].date))
                .is_some_and(|(entry, season)| entry - season > 120);
            if !combined_later_cour {
                season_number = regular[0].season_number;
            }
        } else if let Some(premiere) = premiere {
            let matching: Vec<_> = regular
                .iter()
                .filter(|s| {
                    parse_days(&s.date).is_some_and(|season| (season - premiere).abs() <= 75)
                })
                .collect();
            if matching.len() == 1 {
                season_number = matching[0].season_number;
            }
        }
        // When filename carries a fansub absolute episode number (`- 57`) and
        // recognition carries a smaller season-relative episode number (`9`),
        // align against cumulative prior season episode counts if unique.
        if season_number.is_none()
            && hints.season.is_none()
            && hints.episodes.len() == 1
            && let (Some(abs), Some(rec_ep)) = (
                hints.absolute,
                recognition.as_ref().and_then(|r| r.episode_number),
            )
            && abs > rec_ep
        {
            let mut matched_seasons = Vec::new();
            for s in &regular {
                let Some(sno) = s.season_number.filter(|&n| n > 1) else {
                    continue;
                };
                if let Some(prior) = prior_regular_episodes(client, &work, sno).await
                    && prior.checked_add(rec_ep) == Some(abs)
                {
                    matched_seasons.push(sno);
                }
            }
            if matched_seasons.len() == 1 {
                season_number = Some(matched_seasons[0]);
            }
        }
    }
    let mut numbers = hints.episodes.clone();
    let mut absolute_converted = false;
    if let Some(s) = season_number.filter(|&n| n > 1)
        && hints.season.is_none()
        && numbers.len() == 1
        && hints.absolute == Some(numbers[0])
    {
        let abs = numbers[0];
        if let Some(prior) = prior_regular_episodes(client, &work, s).await
            && abs > prior
        {
            let relative = abs - prior;
            let rec_ep = recognition.as_ref().and_then(|r| r.episode_number);
            if rec_ep == Some(relative) || rec_ep.is_none() {
                numbers = vec![relative];
                absolute_converted = true;
            }
        }
    }
    if let Some(recognized) = &recognition {
        if numbers.is_empty() && !special {
            numbers.extend(recognized.episode_number);
        } else if numbers.len() == 1
            && !absolute_converted
            && recognized.episode_number.is_some_and(|n| numbers[0] != n)
        {
            return Ok(Resolution::Pending {
                candidates: vec![work.node],
                recognition,
                reason: "文件名与识别结果的集位置冲突".into(),
                conflict: true,
            });
        }
    }
    let Some(number) = season_number.filter(|_| !numbers.is_empty()) else {
        return Ok(Resolution::Pending {
            candidates: vec![work.node],
            recognition,
            reason: "作品已找到，季集位置仍需确认".into(),
            conflict: false,
        });
    };
    let mut number = number;
    if !work.seasons.iter().any(|s| s.season_number == Some(number)) {
        let regular: Vec<_> = work
            .seasons
            .iter()
            .filter(|s| s.season_number.is_some_and(|n| n > 0))
            .collect();
        let combined_later_cour = regular.len() == 1
            && premiere_days
                .zip(parse_days(&regular[0].date))
                .is_some_and(|(entry, season)| entry - season > 120);
        // Long-running single-season anime (e.g. 51-episode shows organized
        // into `Season 2/`..`Season 4/` folders with absolute filenames like
        // `- 015`) have only one regular TMDB season. Map onto that sole
        // regular season only when `season` came strictly from the directory
        // (never explicit `S02E15`/`S02E01`), the filename uses an absolute
        // episode number past the first cour (>= 13) so relative `Season 2/01`
        // cannot be misbound as `S01E01`, and no later-cour conflict exists.
        let directory_absolute_fallback = !special
            && hints.season_from_directory
            && recognition
                .as_ref()
                .and_then(|r| r.season_number)
                .is_none()
            && numbers.len() == 1
            && hints.absolute == Some(numbers[0])
            && numbers[0] >= 13
            && regular.len() == 1
            && !combined_later_cour
            && regular[0].season_number.is_some_and(|sole| number > sole);
        if directory_absolute_fallback {
            number = regular[0].season_number.unwrap();
        } else {
            return Ok(Resolution::Pending {
                candidates: vec![work.node],
                recognition,
                reason: "作品没有指定的季".into(),
                conflict: false,
            });
        }
    }
    let season = client.season(&work, number).await?;
    let items: Option<Vec<_>> = numbers
        .iter()
        .map(|number| {
            season
                .episodes
                .iter()
                .find(|e| e.episode_number == Some(*number))
                .map(|node| BindingItem {
                    media: node.id.clone(),
                    start_seconds: None,
                    end_seconds: None,
                })
        })
        .collect();
    let Some(items) = items else {
        return Ok(Resolution::Pending {
            candidates: vec![work.node],
            recognition,
            reason: "该季没有对应的分集，不能按编号生成".into(),
            conflict: false,
        });
    };
    let work = client.with_artwork(work).await;
    Ok(Resolution::Bound {
        result: Resolved {
            work,
            season: Some(season),
            items,
            recognition,
            evidence: evidence.into(),
        },
    })
}

/// Sum episode counts for all regular seasons strictly preceding `season_number`.
/// Returns `None` if any prior regular season count is unknown or zero.
async fn prior_regular_episodes(
    client: &Client,
    work: &tmdb::Work,
    season_number: u32,
) -> Option<u32> {
    if season_number <= 1 {
        return Some(0);
    }
    let prior_seasons: Vec<u32> = work
        .seasons
        .iter()
        .filter_map(|s| s.season_number)
        .filter(|&n| n >= 1 && n < season_number)
        .collect();
    if prior_seasons.is_empty() {
        return None;
    }
    let mut total: u32 = 0;
    for prev in prior_seasons {
        let count = if let Some(&c) = work.season_episode_counts.get(&prev).filter(|&&c| c > 0) {
            c
        } else if let Some(split) = work
            .split_seasons
            .iter()
            .find(|s| s.node.season_number == Some(prev) && !s.episodes.is_empty())
        {
            u32::try_from(split.episodes.len()).ok()?
        } else {
            let loaded = client.season(work, prev).await.ok()?;
            let c = u32::try_from(loaded.episodes.len()).ok()?;
            if c == 0 {
                return None;
            }
            c
        };
        total = total.checked_add(count)?;
    }
    (total > 0).then_some(total)
}

pub fn parse_ymd(text: &str) -> Option<(u16, u8, u8)> {
    let head = text.trim().get(..10)?;
    let mut parts = head.split('-');
    let (y, m, d) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some()
        || y.len() != 4
        || m.len() != 2
        || d.len() != 2
        || ![y, m, d]
            .iter()
            .all(|s| s.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let (year, month, day): (u16, u8, u8) = (y.parse().ok()?, m.parse().ok()?, d.parse().ok()?);
    if !(1800..=2200).contains(&year) || !(1..=12).contains(&month) || day == 0 {
        return None;
    }
    let leap = (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400);
    let max_day = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (day <= max_day).then_some((year, month, day))
}

fn parse_days(text: &str) -> Option<i64> {
    let (y, m, d) = parse_ymd(text)?;
    let (y, m, d) = (i64::from(y), i64::from(m), i64::from(d));
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

pub fn earliest_premiere<'a>(dates: impl IntoIterator<Item = &'a str>) -> Option<(u16, String)> {
    dates
        .into_iter()
        .filter_map(|text| {
            let (year, month, day) = parse_ymd(text)?;
            Some((
                parse_days(text)?,
                year,
                format!("{year:04}-{month:02}-{day:02}"),
            ))
        })
        .min_by_key(|(days, _, _)| *days)
        .map(|(_, year, date)| (year, date))
}

/// A source's explicit identity may be used only at its own hierarchy level.
pub fn same_episode(node: &MediaNode, reference: &ProviderRef, root: &MediaId) -> bool {
    reference.provider == Provider::Tmdb
        && reference.kind == Kind::Episode
        && node.reference.as_ref() == Some(reference)
        && &node.root == root
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn exact_name_needs_year_and_complete_results() {
        let mut hints = crate::names::parse("Show (2024) S01E01.mkv");
        let mut page = tmdb::parse_search(Kind::Tv, &json!({"page":1,"total_pages":1,"results":[{"id":1,"name":"Show","first_air_date":"2024-01-01"}]})).unwrap();
        assert!(accept_search(&hints, &page).is_some());
        page.total_pages = 2;
        assert!(accept_search(&hints, &page).is_none());
        page.total_pages = 1;
        hints.year = None;
        assert!(accept_search(&hints, &page).is_none());
    }
    #[test]
    fn all_competing_searches_must_agree_before_an_automatic_binding() {
        let hints = crate::names::parse("Show (2024) S01E01.mkv");
        let page = |id| {
            tmdb::parse_search(
                Kind::Tv,
                &json!({
                    "page":1,"total_pages":1,
                    "results":[{"id":id,"name":"Show","first_air_date":"2024-01-01"}]
                }),
            )
            .unwrap()
        };
        let same = combine_search(&hints, vec![page(1), page(1)], true);
        assert_eq!(same.candidates.len(), 1);
        assert_eq!(same.accepted.unwrap().id, "1");
        let conflicting = combine_search(&hints, vec![page(1), page(2)], true);
        assert_eq!(conflicting.candidates.len(), 2);
        assert!(conflicting.accepted.is_none());
        assert!(
            combine_search(&hints, vec![page(1)], false)
                .accepted
                .is_none()
        );
        let mut paginated = page(1);
        paginated.total_pages = 2;
        assert!(
            combine_search(&hints, vec![page(1), paginated], true)
                .accepted
                .is_none()
        );
        let movie = tmdb::parse_search(
            Kind::Movie,
            &json!({
                "page":1,"total_pages":1,
                "results":[{"id":1,"title":"Show","release_date":"2024-01-01"}]
            }),
        )
        .unwrap();
        let mixed = combine_search(&hints, vec![page(1), movie], true);
        assert_eq!(mixed.candidates.len(), 2);
        assert!(mixed.accepted.is_none());
    }

    #[test]
    fn conflicting_explicit_references_never_fall_back_to_a_name_search() {
        let client = Client::new("http://127.0.0.1:1/", "zh-CN").unwrap();
        let recognition = Recognition {
            tmdb: vec![
                ProviderRef::tmdb(Kind::Tv, 1).unwrap(),
                ProviderRef::tmdb(Kind::Tv, 2).unwrap(),
            ],
            ..Default::default()
        };
        let result = futures_lite::future::block_on(resolve(
            &client,
            crate::names::parse("Show (2024) S01E01.mkv"),
            None,
            Some(recognition.clone()),
            None,
        ))
        .unwrap();
        let Resolution::Pending {
            candidates,
            recognition: kept,
            reason,
            conflict,
        } = result
        else {
            panic!("must require confirmation")
        };
        assert!(candidates.is_empty());
        assert_eq!(kept, Some(recognition));
        assert!(reason.contains("冲突"));
        assert!(conflict);
    }

    #[test]
    fn external_links_need_exact_host_and_work_level() {
        assert_eq!(
            tmdb_url("https://www.themoviedb.org/tv/1399-game-of-thrones")
                .unwrap()
                .kind,
            Kind::Tv
        );
        assert!(tmdb_url("https://www.themoviedb.org.evil.invalid/tv/1399").is_none());
        assert!(tmdb_url("https://www.themoviedb.org/tv/1399/season/1").is_none());
        assert!(tmdb_url("https://evil@www.themoviedb.org/tv/1399").is_none());
        assert_eq!(
            earliest_premiere(["2024-02-30", "2026-10-07T00:00:00", "2026-10-04"]),
            Some((2026, "2026-10-04".into()))
        );
    }

    #[test]
    fn combined_single_season_later_cour_does_not_claim_episode_one() {
        let client = Client::new("http://127.0.0.1:1/", "zh-CN").unwrap();
        let continuous = tmdb::parse_work(
            Kind::Tv,
            220542,
            &json!({
                "id":220542,"name":"药屋少女的呢喃","first_air_date":"2023-10-22",
                "seasons":[{"id":1,"season_number":1,"name":"第 1 季","air_date":"2023-10-22"}]
            }),
        )
        .unwrap();
        let recognition = Recognition {
            episode_number: Some(1),
            year: Some(2026),
            premiere_date: Some("2026-10-02".into()),
            ..Default::default()
        };
        let result = futures_lite::future::block_on(locate(
            &client,
            continuous,
            &crate::names::parse("[Sub] Kusuriya - 01.mkv"),
            Some(recognition),
            "test",
        ))
        .unwrap();
        assert!(matches!(result, Resolution::Pending { .. }));
    }

    #[test]
    fn absolute_episode_aligns_with_season_relative_recognition_using_prior_season_counts() {
        let client = Client::new("http://127.0.0.1:1/", "zh-CN").unwrap();
        let mut work = tmdb::parse_work(
            Kind::Tv,
            220542,
            &json!({
                "id":220542,"name":"药屋少女的呢喃","first_air_date":"2023-10-22",
                "seasons":[{"id":1,"season_number":1,"name":"第 1 季","air_date":"2023-10-22","episode_count":72}]
            }),
        )
        .unwrap();
        let make_eps = |season_offset: u64, count: u64, first_date: &str| -> Vec<serde_json::Value> {
            (1..=count)
                .map(|i| {
                    json!({
                        "id": season_offset * 1000 + i,
                        "name": format!("第 {i} 话"),
                        "air_date": if i == 1 { first_date } else { "" },
                        "season_number": 1,
                        "episode_number": (season_offset - 1) * 24 + i
                    })
                })
                .collect()
        };
        let group = json!({
            "id": "660000000000000000000001",
            "type": 6,
            "groups": [
                {"id": "660000000000000000000011", "name": "第 1 季", "order": 1, "episodes": make_eps(1, 24, "2023-10-22")},
                {"id": "660000000000000000000012", "name": "第 2 季", "order": 2, "episodes": make_eps(2, 24, "2025-01-10")},
                {"id": "660000000000000000000013", "name": "第 3 季", "order": 3, "episodes": make_eps(3, 24, "2026-10-02")}
            ]
        });
        assert!(work.apply_episode_group(&group).unwrap());
        let recognition = Recognition {
            episode_number: Some(9),
            year: Some(2026),
            premiere_date: Some("2026-10-02".into()),
            ..Default::default()
        };
        let hints = crate::names::parse(
            "[Nekomoe kissaten&LoliHouse] Kusuriya no Hitorigoto - 57 [WebRip 1080p].mkv",
        );
        let result = futures_lite::future::block_on(locate(
            &client,
            work,
            &hints,
            Some(recognition),
            "test",
        ))
        .unwrap();
        let Resolution::Bound { result } = result else {
            panic!("expected absolute episode 57 to align to S03E09, got {result:?}");
        };
        let season = result.season.expect("season bound");
        assert_eq!(season.node.season_number, Some(3));
        let bound_ep = season
            .episodes
            .iter()
            .find(|e| e.id == result.items[0].media)
            .expect("bound episode present");
        assert_eq!(bound_ep.season_number, Some(3));
        assert_eq!(bound_ep.episode_number, Some(9));
    }

    #[test]
    fn fallback_from_recognition_builds_deterministic_tv_and_movie_nodes_without_inventing_specials()
    {
        let rec = Recognition {
            work: Some(ProviderRef {
                provider: Provider::Dandanplay,
                scope: String::new(),
                kind: Kind::Subject,
                id: "19444".into(),
            }),
            episode: Some(ProviderRef {
                provider: Provider::Dandanplay,
                scope: String::new(),
                kind: Kind::Episode,
                id: "194440009".into(),
            }),
            titles: vec!["药屋少女的呢喃 续篇".into()],
            episode_number: Some(9),
            episode_title: Some("第九话".into()),
            premiere_date: Some("2026-10-02".into()),
            kind: Some(Kind::Tv),
            ..Default::default()
        };
        let fb = fallback_from_recognition(&rec).expect("tv fallback built");
        assert_eq!(fb.nodes.len(), 3);
        assert!(fb.root.is_fallback());
        assert_eq!(fb.root.title, "药屋少女的呢喃 续篇");
        assert_eq!(fb.nodes[2].episode_number, Some(9));
        assert_eq!(fb.nodes[2].title, "第九话");
        assert_eq!(
            fb.root.id,
            fallback_from_recognition(&rec).unwrap().root.id,
            "deterministic across episodes"
        );

        let special = Recognition {
            special_label: Some("SP1".into()),
            episode_number: None,
            ..rec.clone()
        };
        assert!(fallback_from_recognition(&special).is_none());

        let movie_rec = Recognition {
            kind: Some(Kind::Movie),
            episode_number: None,
            ..rec
        };
        let mfb = fallback_from_recognition(&movie_rec).expect("movie fallback built");
        assert_eq!(mfb.nodes.len(), 1);
        assert_eq!(mfb.root.kind, Kind::Movie);
        assert_eq!(mfb.items[0].media, mfb.root.id);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn spawn_mock_metadata(
        handler: impl Fn(&str) -> (u16, serde_json::Value) + Send + Sync + 'static,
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
                    let (status, data) = handler(target);
                    let body = json!({"schema_version": 1, "data": data}).to_string();
                    let reason = if status == 200 { "OK" } else { "Not Found" };
                    let resp = format!(
                        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes());
                });
            }
        });
        format!("http://{addr}/metadata/v1/")
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn english_title_verifies_against_en_us_search_only_when_exact_and_unique() {
        let base = spawn_mock_metadata(|target| {
            let url = url::Url::parse(&format!("http://mock{target}")).unwrap();
            let path = url.path().strip_prefix("/metadata/v1/").unwrap_or("");
            let param = |k: &str| {
                url.query_pairs()
                    .find(|(key, _)| key == k)
                    .map(|(_, v)| v.into_owned())
                    .unwrap_or_default()
            };
            match path {
                "search" => {
                    let kind = param("kind");
                    let lang = param("language");
                    let query = param("query");
                    if kind == "movie" {
                        return (200, json!({"page": 1, "total_pages": 1, "results": []}));
                    }
                    if query.contains("Ambiguous") {
                        let name = if lang == "en-US" {
                            "Ambiguous Show"
                        } else {
                            "歧义作品"
                        };
                        return (
                            200,
                            json!({
                                "page": 1,
                                "total_pages": 1,
                                "results": [
                                    {"id": 1001, "name": name, "original_name": "曖昧1", "original_language": "ja", "first_air_date": "2003-04-01"},
                                    {"id": 1002, "name": name, "original_name": "曖昧2", "original_language": "ja", "first_air_date": "2003-10-01"}
                                ]
                            }),
                        );
                    }
                    let name = if lang == "en-US" {
                        "Fullmetal Alchemist"
                    } else {
                        "钢之炼金术师"
                    };
                    (
                        200,
                        json!({
                            "page": 1,
                            "total_pages": 1,
                            "results": [{
                                "id": 37863,
                                "name": name,
                                "original_name": "鋼の錬金術師",
                                "original_language": "ja",
                                "first_air_date": "2003-10-04"
                            }]
                        }),
                    )
                }
                _ => (404, json!({})),
            }
        });
        let client = Client::new(&base, "zh-CN").unwrap();

        // Exact English title + matching year + unique candidate accepts tmdb/tv/37863,
        // while keeping Chinese candidates for display.
        let exact = crate::names::with_directory(
            "[Anime Time] Fullmetal Alchemist - 001.mkv",
            "Fullmetal Alchemist (2003)",
        );
        let found = futures_lite::future::block_on(search_work(&client, &exact, None)).unwrap();
        assert_eq!(found.accepted.as_ref().map(|r| r.id.as_str()), Some("37863"));
        assert_eq!(found.candidates[0].title, "钢之炼金术师");

        // Partial/fuzzy English title must still be rejected even with 1 candidate.
        let fuzzy = crate::names::parse("Fullmetal (2003) - 001.mkv");
        let found_fuzzy =
            futures_lite::future::block_on(search_work(&client, &fuzzy, None)).unwrap();
        assert!(found_fuzzy.accepted.is_none());

        // Multiple exact English matches in the same year must be rejected.
        let ambiguous = crate::names::parse("Ambiguous Show (2003) - 01.mkv");
        let found_ambiguous =
            futures_lite::future::block_on(search_work(&client, &ambiguous, None)).unwrap();
        assert!(found_ambiguous.accepted.is_none());
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn directory_season_with_absolute_episode_maps_to_sole_regular_season_safely() {
        let base = spawn_mock_metadata(|target| {
            let url = url::Url::parse(&format!("http://mock{target}")).unwrap();
            let path = url.path().strip_prefix("/metadata/v1/").unwrap_or("");
            match path {
                "tmdb/tv/37863/episode_groups" => (200, json!({"id": 37863, "results": []})),
                "tmdb/tv/37863/images" => (
                    200,
                    json!({"id": 37863, "posters": [], "backdrops": [], "logos": []}),
                ),
                "tmdb/tv/37863/seasons/1" => {
                    let episodes: Vec<_> = (1..=51)
                        .map(|n| {
                            json!({
                                "id": 3786300 + n,
                                "name": format!("第 {n} 话"),
                                "season_number": 1,
                                "episode_number": n,
                                "show_id": 37863
                            })
                        })
                        .collect();
                    (
                        200,
                        json!({
                            "id": 378631,
                            "name": "第 1 季",
                            "season_number": 1,
                            "episodes": episodes
                        }),
                    )
                }
                _ => (404, json!({})),
            }
        });
        let client = Client::new(&base, "zh-CN").unwrap();
        let work = tmdb::parse_work(
            Kind::Tv,
            37863,
            &json!({
                "id": 37863,
                "name": "钢之炼金术师",
                "original_name": "鋼の錬金術師",
                "original_language": "ja",
                "first_air_date": "2003-10-04",
                "seasons": [
                    {"id": 378630, "season_number": 0, "name": "特别篇"},
                    {"id": 378631, "season_number": 1, "name": "第 1 季", "air_date": "2003-10-04", "episode_count": 51}
                ]
            }),
        )
        .unwrap();

        // Directory `Season 2` + absolute episode `015` maps to S01E15.
        let dir_abs = crate::names::with_directory(
            "[Anime Time] Fullmetal Alchemist - 015 - The Ishbal Massacre.mkv",
            "Fullmetal Alchemist (2003) Season 2",
        );
        assert!(dir_abs.season_from_directory);
        let res = futures_lite::future::block_on(locate(&client, work.clone(), &dir_abs, None, "test"))
            .unwrap();
        let Resolution::Bound { result } = res else {
            panic!("expected S01E15 bound, got {res:?}");
        };
        let bound_ep = result
            .season
            .as_ref()
            .unwrap()
            .episodes
            .iter()
            .find(|e| e.id == result.items[0].media)
            .unwrap();
        assert_eq!(bound_ep.season_number, Some(1));
        assert_eq!(bound_ep.episode_number, Some(15));

        // Explicit `S02E01` or `S02E15` in filename must still be rejected.
        for explicit in [
            "Fullmetal Alchemist S02E01.mkv",
            "Fullmetal Alchemist S02E15.mkv",
        ] {
            let h = crate::names::with_directory(explicit, "Fullmetal Alchemist (2003) Season 2");
            assert!(!h.season_from_directory);
            let res =
                futures_lite::future::block_on(locate(&client, work.clone(), &h, None, "test"))
                    .unwrap();
            assert!(
                matches!(res, Resolution::Pending { reason, .. } if reason.contains("没有指定的季")),
                "{explicit} must not map onto S01"
            );
        }

        // `Season 2` + low relative-looking episode `01` must NOT misbind onto S01E01.
        let low_rel = crate::names::with_directory(
            "[Sub] Fullmetal Alchemist - 01.mkv",
            "Fullmetal Alchemist (2003) Season 2",
        );
        let res_low =
            futures_lite::future::block_on(locate(&client, work, &low_rel, None, "test")).unwrap();
        assert!(
            matches!(res_low, Resolution::Pending { reason, .. } if reason.contains("没有指定的季")),
            "Season 2/01 must not misbind onto S01E01"
        );
    }

    #[test]
    fn title_conflict_catches_poisoned_matches_without_false_positives() {
        let s = |v: &str| v.to_string();
        // Poisoned hash: Kusuriya filename vs Seitokai recognition.
        assert!(titles_conflict(
            &[s("Kusuriya no Hitorigoto")],
            &[
                s("学生会也有洞！"),
                s("生徒会にも穴はある！"),
                s("Seitokai ni mo Ana wa Aru!"),
                s("Even the Student Council Has Its Holes"),
            ],
            true,
        ));
        // CJK filename vs unrelated CJK recognition.
        assert!(titles_conflict(
            &[s("药屋少女的呢喃")],
            &[s("学生会也有洞！"), s("生徒会にも穴はある！")],
            true,
        ));
        // Same show with Romaji alias matches cleanly.
        assert!(!titles_conflict(
            &[s("Kusuriya no Hitorigoto")],
            &[
                s("药屋少女的呢喃 续篇"),
                s("薬屋のひとりごと"),
                s("Kusuriya no Hitorigoto"),
            ],
            false,
        ));
        // Simplified Chinese vs Japanese Kanji shares substantive Han char `金`.
        assert!(!titles_conflict(
            &[s("钢之炼金术师")],
            &[s("鋼の錬金術師")],
            false,
        ));
        // Cross-script without shared script family never falsely rejects.
        assert!(!titles_conflict(
            &[s("Fullmetal Alchemist")],
            &[s("钢之炼金术师"), s("鋼の錬金術師")],
            false,
        ));
        // Short abbreviation & acronym never falsely reject.
        assert!(!titles_conflict(
            &[s("FMA")],
            &[s("Fullmetal Alchemist")],
            false,
        ));
        assert!(!titles_conflict(
            &[s("SBR")],
            &[s("STEEL BALL RUN JoJo's Bizarre Adventure")],
            false,
        ));
        // English filename vs single Romaji-only recognition is deferred until
        // TMDB en-US can be checked (`require_multi_latin = true`).
        assert!(!titles_conflict(
            &[s("Demon Slayer")],
            &[s("鬼灭之刃"), s("鬼滅の刃"), s("Kimetsu no Yaiba")],
            true,
        ));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn resolve_rejects_poisoned_recognition_even_when_episode_numbers_match() {
        let base = spawn_mock_metadata(|target| {
            let url = url::Url::parse(&format!("http://mock{target}")).unwrap();
            let path = url.path().strip_prefix("/metadata/v1/").unwrap_or("");
            let lang = url
                .query_pairs()
                .find(|(k, _)| k == "language")
                .map(|(_, v)| v.into_owned())
                .unwrap_or_default();
            match path {
                "search" => (
                    200,
                    json!({
                        "page": 1,
                        "total_pages": 1,
                        "results": [{
                            "id": 283938,
                            "name": "学生会也有洞！",
                            "original_name": "生徒会にも穴はある！",
                            "first_air_date": "2026-10-04"
                        }]
                    }),
                ),
                "tmdb/tv/283938" if lang == "en-US" => (
                    200,
                    json!({
                        "id": 283938,
                        "name": "There's a Hole in the Student Council!",
                        "original_name": "生徒会にも穴はある！",
                        "original_language": "ja",
                        "first_air_date": "2026-10-04",
                        "seasons": [{"id": 1, "season_number": 1, "name": "Season 1", "air_date": "2026-10-04", "episode_count": 12}]
                    }),
                ),
                "tmdb/tv/283938" => (
                    200,
                    json!({
                        "id": 283938,
                        "name": "学生会也有洞！",
                        "original_name": "生徒会にも穴はある！",
                        "original_language": "ja",
                        "first_air_date": "2026-10-04",
                        "seasons": [{"id": 1, "season_number": 1, "name": "第 1 季", "air_date": "2026-10-04", "episode_count": 12}]
                    }),
                ),
                _ => (404, json!({})),
            }
        });
        let client = Client::new(&base, "zh-CN").unwrap();
        let rec = Recognition {
            work: Some(ProviderRef::dandanplay(Kind::Subject, "19308").unwrap()),
            episode: Some(ProviderRef::dandanplay(Kind::Episode, "193080008").unwrap()),
            titles: vec![
                "学生会也有洞！".into(),
                "生徒会にも穴はある！".into(),
                "Seitokai ni mo Ana wa Aru!".into(),
            ],
            kind: Some(Kind::Tv),
            year: Some(2026),
            season_number: Some(1),
            episode_number: Some(8),
            ..Default::default()
        };
        // Even if the episode number happened to be S01E08 == Ep 8, the title
        // conflict must prevent binding `Kusuriya no Hitorigoto` to `学生会也有洞！`.
        let hints = crate::names::with_directory(
            "[Nix-Raws] Kusuriya no Hitorigoto S01E08 [1080p].mkv",
            "[Nix-Raws] Kusuriya no Hitorigoto S01",
        );
        let res = futures_lite::future::block_on(resolve(&client, hints, None, Some(rec), None))
            .unwrap();
        assert!(res.is_conflict(), "expected title conflict, got {res:?}");
        assert!(matches!(
            res,
            Resolution::Pending {
                conflict: true,
                reason,
                ..
            } if reason.contains("作品冲突")
        ));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn resolve_accepts_english_filename_against_romaji_only_recognition_via_tmdb_en_us() {
        let base = spawn_mock_metadata(|target| {
            let url = url::Url::parse(&format!("http://mock{target}")).unwrap();
            let path = url.path().strip_prefix("/metadata/v1/").unwrap_or("");
            let lang = url
                .query_pairs()
                .find(|(k, _)| k == "language")
                .map(|(_, v)| v.into_owned())
                .unwrap_or_default();
            match path {
                "search" => (
                    200,
                    json!({
                        "page": 1,
                        "total_pages": 1,
                        "results": [{
                            "id": 85937,
                            "name": "鬼灭之刃",
                            "original_name": "鬼滅の刃",
                            "first_air_date": "2019-04-06"
                        }]
                    }),
                ),
                "tmdb/tv/85937" if lang == "en-US" => (
                    200,
                    json!({
                        "id": 85937,
                        "name": "Demon Slayer: Kimetsu no Yaiba",
                        "original_name": "鬼滅の刃",
                        "original_language": "ja",
                        "first_air_date": "2019-04-06",
                        "seasons": [{"id": 1, "season_number": 1, "name": "Season 1", "air_date": "2019-04-06", "episode_count": 26}]
                    }),
                ),
                "tmdb/tv/85937" => (
                    200,
                    json!({
                        "id": 85937,
                        "name": "鬼灭之刃",
                        "original_name": "鬼滅の刃",
                        "original_language": "ja",
                        "first_air_date": "2019-04-06",
                        "seasons": [{"id": 1, "season_number": 1, "name": "第 1 季", "air_date": "2019-04-06", "episode_count": 26}]
                    }),
                ),
                "tmdb/tv/85937/seasons/1" => (
                    200,
                    json!({
                        "id": 1,
                        "season_number": 1,
                        "name": "第 1 季",
                        "air_date": "2019-04-06",
                        "episodes": [{"id": 101, "episode_number": 1, "season_number": 1, "name": "残酷", "show_id": 85937}]
                    }),
                ),
                "tmdb/tv/85937/images" => (
                    200,
                    json!({"id": 85937, "posters": [], "backdrops": [], "logos": []}),
                ),
                _ => (404, json!({})),
            }
        });
        let client = Client::new(&base, "zh-CN").unwrap();
        let rec = Recognition {
            work: Some(ProviderRef::dandanplay(Kind::Subject, "15000").unwrap()),
            episode: Some(ProviderRef::dandanplay(Kind::Episode, "150000001").unwrap()),
            titles: vec![
                "鬼灭之刃".into(),
                "鬼滅の刃".into(),
                "Kimetsu no Yaiba".into(),
            ],
            kind: Some(Kind::Tv),
            year: Some(2019),
            season_number: Some(1),
            episode_number: Some(1),
            ..Default::default()
        };
        let hints = crate::names::with_directory("Demon Slayer S01E01.mkv", "Demon Slayer");
        let res = futures_lite::future::block_on(resolve(&client, hints, None, Some(rec), None))
            .unwrap();
        assert!(
            matches!(res, Resolution::Bound { .. }),
            "English filename should bind cleanly via TMDB en-US title, got {res:?}"
        );
    }
}
