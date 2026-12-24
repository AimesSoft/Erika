//! Sidecar external subtitle discovery for local videos.
//!
//! Scans the video's own directory as well as sibling `Subs/` / `Subtitles/`
//! directories (including `<Subs|Subtitles>/<video_stem>/` episode folders) for
//! exact-stem and separator-bounded language-suffix subtitles, inferring BCP-47
//! language tags solely from the subtitle's own suffix or episode-subfolder
//! filename so release-group tags in the video stem (e.g. `[Eng Sub]`) never
//! pollute language selection.

use crate::kernel::InitialExternalSubtitle;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

const SUBTITLE_EXTENSIONS: &[&str] = &["ass", "ssa", "srt", "vtt", "sup"];
const SUBTITLE_SUBDIRS: &[&str] = &["subs", "subtitles"];
const MAX_DISCOVERED_SUBTITLES: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Candidate {
    tier: u8,
    url: String,
    title: String,
    language: Option<String>,
}

/// Discover sidecar subtitles for `video_url`.
///
/// Order of preference tiers:
/// 0. Exact same stem in the same directory (`ep01.ass`)
/// 1. Same stem + separator + language/tag suffix in the same directory (`ep01.sc.ass`)
/// 2. Exact stem or suffixed stem in sibling `Subs/` or `Subtitles/`
/// 3. Any subtitle file inside `<Subs|Subtitles>/<video_stem>/`
pub(crate) fn discover_sidecars(video_url: &str) -> Vec<InitialExternalSubtitle> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = video_url;
        Vec::new()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let Some(video_path) = bern::files::file_path(video_url) else {
            return Vec::new();
        };
        discover_sidecars_for_path(&video_path)
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn discover_sidecars_for_path(video_path: &Path) -> Vec<InitialExternalSubtitle> {
    let Some(parent) = video_path.parent() else {
        return Vec::new();
    };
    let Some(video_stem) = video_path.file_stem().and_then(|s| s.to_str()) else {
        return Vec::new();
    };
    let video_stem_lower = video_stem.to_lowercase();
    if video_stem_lower.is_empty() {
        return Vec::new();
    }

    let mut candidates = Vec::new();
    let mut seen_urls = HashSet::new();

    // 1. Same directory as the video.
    collect_matching_in_dir(
        parent,
        &video_stem_lower,
        0,
        1,
        &mut seen_urls,
        &mut candidates,
    );

    // 2. Sibling `Subs/` and `Subtitles/` directories (case-insensitive) and
    //    their `<video_stem>/` episode subfolders.
    if let Ok(entries) = std::fs::read_dir(parent) {
        let mut subdirs: Vec<PathBuf> = entries
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().to_str()?.to_ascii_lowercase();
                if SUBTITLE_SUBDIRS.contains(&name.as_str()) && entry.file_type().ok()?.is_dir() {
                    Some(entry.path())
                } else {
                    None
                }
            })
            .collect();
        subdirs.sort();
        for subdir in subdirs {
            collect_matching_in_dir(
                &subdir,
                &video_stem_lower,
                2,
                2,
                &mut seen_urls,
                &mut candidates,
            );
            if let Ok(nested_entries) = std::fs::read_dir(&subdir) {
                let mut episode_dirs: Vec<PathBuf> = nested_entries
                    .flatten()
                    .filter_map(|entry| {
                        let name = entry.file_name().to_str()?.to_lowercase();
                        if name == video_stem_lower && entry.file_type().ok()?.is_dir() {
                            Some(entry.path())
                        } else {
                            None
                        }
                    })
                    .collect();
                episode_dirs.sort();
                for ep_dir in episode_dirs {
                    collect_all_in_episode_dir(&ep_dir, 3, &mut seen_urls, &mut candidates);
                }
            }
        }
    }

    candidates.sort_by(|a, b| {
        a.tier
            .cmp(&b.tier)
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
            .then_with(|| a.url.cmp(&b.url))
    });
    candidates.truncate(MAX_DISCOVERED_SUBTITLES);
    candidates
        .into_iter()
        .map(|c| InitialExternalSubtitle {
            url: c.url,
            title: Some(c.title),
            language: c.language,
            preferred: false,
        })
        .collect()
}

#[cfg(not(target_arch = "wasm32"))]
fn collect_matching_in_dir(
    dir: &Path,
    video_stem_lower: &str,
    exact_tier: u8,
    suffix_tier: u8,
    seen_urls: &mut HashSet<String>,
    out: &mut Vec<Candidate>,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if !ft.is_file() {
            continue;
        }
        let path = entry.path();
        if !is_subtitle_path(&path) {
            continue;
        }
        let Some(file_name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if file_name.starts_with('.') {
            continue;
        }
        let Some(sub_stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let sub_stem_lower = sub_stem.to_lowercase();
        let (tier, language) = if sub_stem_lower == video_stem_lower {
            // Exact match: keep language neutral so release tags inside the
            // video filename never override it.
            (exact_tier, None)
        } else if let Some(rest) = sub_stem_lower.strip_prefix(video_stem_lower) {
            let Some(first) = rest.chars().next() else {
                continue;
            };
            if !matches!(first, '.' | '_' | '-' | ' ' | '[' | '(' | '【') {
                continue;
            }
            let suffix = rest.trim_start_matches(['.', '_', '-', ' ']);
            (suffix_tier, infer_language_from_label(suffix))
        } else {
            continue;
        };
        let url = canonical_file_url(&path);
        if seen_urls.insert(url.clone()) {
            out.push(Candidate {
                tier,
                url,
                title: file_name.to_string(),
                language,
            });
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn collect_all_in_episode_dir(
    dir: &Path,
    tier: u8,
    seen_urls: &mut HashSet<String>,
    out: &mut Vec<Candidate>,
) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if !ft.is_file() {
            continue;
        }
        let path = entry.path();
        if !is_subtitle_path(&path) {
            continue;
        }
        let Some(file_name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if file_name.starts_with('.') {
            continue;
        }
        let sub_stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or(file_name);
        let url = canonical_file_url(&path);
        if seen_urls.insert(url.clone()) {
            out.push(Candidate {
                tier,
                url,
                title: file_name.to_string(),
                language: infer_language_from_label(sub_stem),
            });
        }
    }
}

fn is_subtitle_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| SUBTITLE_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
}

/// Infer a normalized BCP-47 language tag (e.g. `"zh-Hans"`, `"zh-Hant"`,
/// `"ja"`, `"en"`) from a short subtitle suffix or track display name.
pub(crate) fn infer_language_from_label(label: &str) -> Option<String> {
    let trimmed = label.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_lowercase();
    let tokens: Vec<&str> = lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect();
    let hyphen_tokens: Vec<&str> = lower
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_'))
        .filter(|s| s.contains('-') || s.contains('_'))
        .collect();
    let has_tok = |needles: &[&str]| tokens.iter().any(|t| needles.contains(t));
    let has_htok = |needles: &[&str]| hyphen_tokens.iter().any(|t| needles.contains(t));
    let has_sub = |needles: &[&str]| needles.iter().any(|n| lower.contains(n));

    let simp = has_sub(&["简体", "简中", "简日", "简英", "中简", "国语", "國語", "国配", "普通话", "大陆"])
        || has_tok(&[
            "simplified", "simp", "chs", "sc", "gb", "gbk", "hans", "scjp", "jpsc", "chsjp",
            "chsjpn", "jpchs", "jpnchs", "mandarin", "cmn",
        ])
        || has_htok(&["zh-hans", "zh-cn", "zh-sg", "zh-chs", "chi-hans", "zho-hans", "zh_hans", "zh_cn"]);
    let trad = has_sub(&["繁體", "繁体", "繁中", "繁日", "繁英", "中繁", "正體", "正体", "粤语", "粵語", "港配", "台配", "台灣", "台湾", "香港"])
        || has_tok(&[
            "traditional", "trad", "cht", "tc", "big5", "hant", "tcjp", "jptc", "chtjp", "chtjpn",
            "jpcht", "jpncht", "cantonese", "yue",
        ])
        || has_htok(&["zh-hant", "zh-tw", "zh-hk", "zh-mo", "zh-cht", "chi-hant", "zho-hant", "zh_hant", "zh_tw", "zh_hk"]);
    if simp && !trad {
        return Some("zh-Hans".into());
    }
    if trad && !simp {
        return Some("zh-Hant".into());
    }
    if simp || trad || has_sub(&["中文", "汉语", "漢語", "华语", "華語", "中字", "中英", "中日", "双语", "雙語"])
        || has_tok(&["chinese", "chi", "zho", "zh", "cn"])
    {
        return Some("zh".into());
    }
    if has_sub(&["日本語", "日文", "日语", "日語", "日配", "日音"])
        || has_tok(&["japanese", "jpn", "jap", "ja", "jp"])
    {
        return Some("ja".into());
    }
    if has_sub(&["英文", "英语", "英語", "英配", "英音"]) || has_tok(&["english", "eng", "en"]) {
        return Some("en".into());
    }
    if has_sub(&["한국어", "韩语", "韓語", "韩文", "韓文"]) || has_tok(&["korean", "kor", "ko"]) {
        return Some("ko".into());
    }
    if has_sub(&["français", "法语", "法語", "法文"]) || has_tok(&["french", "fre", "fra", "fr"]) {
        return Some("fr".into());
    }
    if has_sub(&["德语", "德語", "德文"]) || has_tok(&["german", "ger", "deu", "deutsch", "de"]) {
        return Some("de".into());
    }
    if has_sub(&["español", "西班牙语", "西班牙語"]) || has_tok(&["spanish", "spa", "es"]) {
        return Some("es".into());
    }
    if has_sub(&["português", "葡萄牙语", "葡萄牙語"]) || has_tok(&["portuguese", "por", "pt"]) {
        return Some("pt".into());
    }
    if has_sub(&["русский", "俄语", "俄語", "俄文"]) || has_tok(&["russian", "rus", "ru"]) {
        return Some("ru".into());
    }
    None
}

/// Normalize a raw track language metadata tag (like `"jpn"`, `"eng"`, `"chi"`,
/// `"zh-CN"`) into a canonical BCP-47 tag suitable for preference persistence.
pub(crate) fn normalize_track_language(
    metadata_language: Option<&str>,
    track_name: &str,
) -> Option<String> {
    if let Some(raw) = metadata_language.map(str::trim).filter(|s| !s.is_empty()) {
        let lower = raw.to_ascii_lowercase();
        let primary = lower.split(['-', '_', '.', '@']).next().unwrap_or("");
        match primary {
            "und" | "unk" | "mul" | "zxx" => {}
            "zh" | "chi" | "zho" | "cmn" => {
                // Refine script (zh-Hans / zh-Hant) from raw tag first, then track display name.
                let refined_raw = infer_language_from_label(raw)
                    .filter(|tag| matches!(tag.as_str(), "zh-Hans" | "zh-Hant"));
                let refined_name = infer_language_from_label(track_name)
                    .filter(|tag| matches!(tag.as_str(), "zh-Hans" | "zh-Hant"));
                return Some(refined_raw.or(refined_name).unwrap_or_else(|| "zh".into()));
            }
            "ja" | "jpn" | "jap" => return Some("ja".into()),
            "en" | "eng" => return Some("en".into()),
            "ko" | "kor" => return Some("ko".into()),
            "fr" | "fre" | "fra" => return Some("fr".into()),
            "de" | "ger" | "deu" => return Some("de".into()),
            "es" | "spa" => return Some("es".into()),
            "pt" | "por" => return Some("pt".into()),
            "ru" | "rus" => return Some("ru".into()),
            "it" | "ita" => return Some("it".into()),
            "ar" | "ara" => return Some("ar".into()),
            "nl" | "dut" | "nld" => return Some("nl".into()),
            "pl" | "pol" => return Some("pl".into()),
            "tr" | "tur" => return Some("tr".into()),
            "vi" | "vie" => return Some("vi".into()),
            "th" | "tha" => return Some("th".into()),
            "id" | "ind" => return Some("id".into()),
            other if other.len() == 2 && other.bytes().all(|b| b.is_ascii_alphabetic()) => {
                return Some(other.to_string());
            }
            _ => {}
        }
    }
    infer_language_from_label(track_name)
}

const MAX_MANUAL_SUBTITLES_PER_VIDEO: usize = 16;

/// Persisted manual external subtitles attached to one specific video.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ManualSubtitlesRecord {
    #[serde(default)]
    pub urls: Vec<String>,
    #[serde(default)]
    pub selected: Option<String>,
}

/// Whether `url` can survive closing and reopening playback.
/// Browser `blob:` URLs are tied to a single page lifecycle and are skipped.
pub(crate) fn is_persistable_subtitle_url(url: &str) -> bool {
    let trimmed = url.trim();
    !trimmed.is_empty() && !trimmed.starts_with("blob:")
}

/// Normalize a subtitle or media URL so symlinked `file:` paths match their
/// canonical `MediaSource::file` representation across save, restore, and removal.
pub(crate) fn canonical_subtitle_url(url: &str) -> String {
    let trimmed = url.trim();
    #[cfg(not(target_arch = "wasm32"))]
    if trimmed.starts_with("file:")
        && let Some(path) = bern::files::file_path(trimmed)
    {
        return canonical_file_url(&path);
    }
    trimmed.to_string()
}

#[cfg(not(target_arch = "wasm32"))]
fn canonical_file_url(path: &Path) -> String {
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    bern::resources::file_url(&canonical)
}

pub(crate) fn manual_subtitle_file_key(file: erika_store::FileId) -> String {
    format!("manual_subtitles.file:{file}")
}

pub(crate) fn manual_subtitle_url_key(url: &str) -> String {
    let normalized = canonical_subtitle_url(url);
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in normalized.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("manual_subtitles.url:{hash:016x}")
}

fn subtitle_display_title_from_url(url: &str) -> Option<String> {
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(path) = bern::files::file_path(url)
        && let Some(name) = path.file_name().and_then(|s| s.to_str())
        && !name.trim().is_empty()
    {
        return Some(name.to_string());
    }
    let without_query = url.split(['?', '#']).next().unwrap_or(url);
    let last = without_query.rsplit(['/', '\\']).next()?;
    let decoded = percent_decode_utf8(last);
    let trimmed = decoded.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn percent_decode_utf8(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_nibble(bytes[i + 1]), hex_nibble(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_string())
}

fn hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn subtitle_url_exists_locally(url: &str) -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = url;
        true
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if !url.starts_with("file:") {
            return true;
        }
        bern::files::file_path(url).is_some_and(|path| path.is_file())
    }
}

impl ManualSubtitlesRecord {
    pub(crate) fn parse(raw: &str) -> Option<Self> {
        let mut parsed: Self = serde_json::from_str(raw).ok()?;
        let mut seen = HashSet::new();
        let mut deduped = Vec::with_capacity(parsed.urls.len());
        for url in parsed.urls {
            let normalized = canonical_subtitle_url(&url);
            if is_persistable_subtitle_url(&normalized) && seen.insert(normalized.clone()) {
                deduped.push(normalized);
            }
        }
        parsed.urls = deduped;
        parsed.selected = parsed
            .selected
            .map(|url| canonical_subtitle_url(&url))
            .filter(|url| is_persistable_subtitle_url(url));
        Some(parsed)
    }

    pub(crate) fn to_json(&self) -> Option<String> {
        if self.is_empty() {
            return None;
        }
        serde_json::to_string(self).ok()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.urls.is_empty() && self.selected.is_none()
    }

    pub(crate) fn add_and_select(&mut self, url: &str) -> bool {
        let normalized = canonical_subtitle_url(url);
        if !is_persistable_subtitle_url(&normalized) {
            return false;
        }
        if !self.urls.iter().any(|existing| existing == &normalized) {
            if self.urls.len() >= MAX_MANUAL_SUBTITLES_PER_VIDEO {
                self.urls.remove(0);
            }
            self.urls.push(normalized.clone());
        }
        self.selected = Some(normalized);
        true
    }

    pub(crate) fn remove_url(&mut self, url: &str) -> bool {
        let normalized = canonical_subtitle_url(url);
        let before_len = self.urls.len();
        self.urls.retain(|existing| existing != &normalized);
        let removed_selected = self.selected.as_deref() == Some(normalized.as_str());
        if removed_selected {
            self.selected = None;
        }
        self.urls.len() != before_len || removed_selected
    }

    /// Removes `file:` URLs whose backing files no longer exist on disk.
    /// Returns `true` if the record was modified.
    pub(crate) fn prune_missing_local_files(&mut self) -> bool {
        let before_len = self.urls.len();
        self.urls.retain(|url| subtitle_url_exists_locally(url));
        let mut changed = self.urls.len() != before_len;
        if let Some(selected) = self.selected.as_deref()
            && !subtitle_url_exists_locally(selected)
        {
            self.selected = None;
            changed = true;
        }
        changed
    }

    /// Merge another record (e.g. legacy URL-keyed record) into `self`, keeping
    /// `self.selected` when present.
    pub(crate) fn merge_from(&mut self, other: Self) {
        for url in other.urls {
            if !self.urls.iter().any(|existing| existing == &url)
                && self.urls.len() < MAX_MANUAL_SUBTITLES_PER_VIDEO
            {
                self.urls.push(url);
            }
        }
        if self.selected.is_none() {
            self.selected = other.selected;
        }
    }
}

/// Combine persisted manual subtitles with auto-discovered sidecar subtitles,
/// deduplicating by URL and marking the user's last selected external subtitle
/// as `preferred = true` ahead of all other candidates.
pub(crate) fn merge_initial_subtitles(
    manual: &ManualSubtitlesRecord,
    sidecars: Vec<InitialExternalSubtitle>,
) -> Vec<InitialExternalSubtitle> {
    let selected = manual.selected.as_deref().map(canonical_subtitle_url);
    let mut merged = Vec::with_capacity(manual.urls.len() + sidecars.len());
    let mut seen = HashSet::new();

    for url in &manual.urls {
        let normalized = canonical_subtitle_url(url);
        if !is_persistable_subtitle_url(&normalized) || !seen.insert(normalized.clone()) {
            continue;
        }
        // If this manual URL also appears among discovered sidecars, keep the
        // sidecar's richer title/language metadata while honoring `preferred`.
        let sidecar_meta = sidecars
            .iter()
            .find(|s| canonical_subtitle_url(&s.url) == normalized);
        merged.push(InitialExternalSubtitle {
            url: normalized.clone(),
            title: sidecar_meta
                .and_then(|s| s.title.clone())
                .or_else(|| subtitle_display_title_from_url(&normalized)),
            language: sidecar_meta.and_then(|s| s.language.clone()),
            preferred: selected.as_deref() == Some(normalized.as_str()),
        });
    }

    for mut sidecar in sidecars {
        sidecar.url = canonical_subtitle_url(&sidecar.url);
        if !seen.insert(sidecar.url.clone()) {
            continue;
        }
        if selected.as_deref() == Some(sidecar.url.as_str()) {
            sidecar.preferred = true;
        }
        merged.push(sidecar);
    }

    // Keep any explicitly preferred subtitle first while preserving relative
    // order among non-preferred items.
    merged.sort_by_key(|sub| !sub.preferred);
    merged
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn discovers_same_dir_language_suffix_and_subs_subdirectories_without_false_prefix_matches() {
        let root = std::env::temp_dir().join(format!(
            "erika-sidecars-{}-{}",
            std::process::id(),
            erika_store::now()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let subs_dir = root.join("Subs");
        let ep_subdir = subs_dir.join("[Anime Time] FMA [Eng Sub] - 01");
        std::fs::create_dir_all(&ep_subdir).unwrap();

        let video = root.join("[Anime Time] FMA [Eng Sub] - 01.mkv");
        std::fs::write(&video, b"video").unwrap();
        // Exact match in same dir (must stay language=None despite `[Eng Sub]` in video stem!).
        std::fs::write(root.join("[Anime Time] FMA [Eng Sub] - 01.ass"), b"ass").unwrap();
        // Language suffix in same dir.
        std::fs::write(root.join("[Anime Time] FMA [Eng Sub] - 01.sc.ass"), b"ass").unwrap();
        std::fs::write(root.join("[Anime Time] FMA [Eng Sub] - 01.tc.srt"), b"srt").unwrap();
        // Unrelated episode with shared prefix (`- 010` must NOT match `- 01`).
        std::fs::write(root.join("[Anime Time] FMA [Eng Sub] - 010.ass"), b"ass").unwrap();
        // Hidden AppleDouble file must be ignored.
        std::fs::write(root.join("._[Anime Time] FMA [Eng Sub] - 01.ass"), b"ass").unwrap();
        // Sibling `Subs/` suffixed subtitle.
        std::fs::write(subs_dir.join("[Anime Time] FMA [Eng Sub] - 01.ja.vtt"), b"vtt").unwrap();
        // Episode subfolder inside `Subs/<stem>/`.
        std::fs::write(ep_subdir.join("2_Chinese.srt"), b"srt").unwrap();
        std::fs::write(ep_subdir.join("3_English.sup"), b"sup").unwrap();

        let found = discover_sidecars_for_path(&video);
        let names: Vec<(&str, Option<&str>)> = found
            .iter()
            .map(|s| (s.title.as_deref().unwrap_or(""), s.language.as_deref()))
            .collect();
        assert_eq!(
            names,
            vec![
                ("[Anime Time] FMA [Eng Sub] - 01.ass", None),
                ("[Anime Time] FMA [Eng Sub] - 01.sc.ass", Some("zh-Hans")),
                ("[Anime Time] FMA [Eng Sub] - 01.tc.srt", Some("zh-Hant")),
                ("[Anime Time] FMA [Eng Sub] - 01.ja.vtt", Some("ja")),
                ("2_Chinese.srt", Some("zh")),
                ("3_English.sup", Some("en")),
            ]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn normalizes_track_languages_from_metadata_and_display_names() {
        assert_eq!(normalize_track_language(Some("jpn"), "Japanese · AAC").as_deref(), Some("ja"));
        assert_eq!(normalize_track_language(Some("eng"), "English · AAC").as_deref(), Some("en"));
        assert_eq!(normalize_track_language(Some("chi"), "简体中文 · ASS").as_deref(), Some("zh-Hans"));
        assert_eq!(normalize_track_language(Some("chi"), "繁體中文 · ASS").as_deref(), Some("zh-Hant"));
        assert_eq!(normalize_track_language(None, "Japanese · AAC").as_deref(), Some("ja"));
    }

    #[test]
    fn manual_subtitles_merge_dedup_prefer_selected_and_prune_missing_files() {
        let root = std::env::temp_dir().join(format!(
            "erika-manual-subs-{}-{}",
            std::process::id(),
            erika_store::now()
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let kept = root.join("custom_zh.ass");
        let deleted = root.join("gone.srt");
        let sidecar = root.join("ep01.sc.ass");
        std::fs::write(&kept, b"[Script Info]\n").unwrap();
        std::fs::write(&deleted, b"1\n00:00:01,000 --> 00:00:02,000\nhi\n").unwrap();
        std::fs::write(&sidecar, b"[Script Info]\n").unwrap();

        let kept_url = canonical_file_url(&kept);
        let deleted_url = canonical_file_url(&deleted);
        let sidecar_url = canonical_file_url(&sidecar);

        let mut record = ManualSubtitlesRecord::default();
        assert!(!record.add_and_select("blob:https://example.invalid/tmp-sub"));
        assert!(record.add_and_select(&kept_url));
        assert!(record.add_and_select(&deleted_url));
        assert!(record.add_and_select(&sidecar_url));
        // Re-selecting `kept` deduplicates and updates `selected`.
        assert!(record.add_and_select(&kept_url));
        assert_eq!(record.urls.len(), 3);
        assert_eq!(record.selected.as_deref(), Some(kept_url.as_str()));

        // Remove `deleted` from disk and verify silent pruning.
        std::fs::remove_file(&deleted).unwrap();
        assert!(record.prune_missing_local_files());
        assert_eq!(record.urls, vec![kept_url.clone(), sidecar_url.clone()]);

        let merged = merge_initial_subtitles(
            &record,
            vec![InitialExternalSubtitle {
                url: sidecar_url.clone(),
                title: Some("ep01.sc.ass".into()),
                language: Some("zh-Hans".into()),
                preferred: false,
            }],
        );
        // Deduplicated: 2 entries total, `kept` promoted first with `preferred = true`,
        // `sidecar` retains its sidecar language metadata without duplication.
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].url, kept_url);
        assert_eq!(merged[0].title.as_deref(), Some("custom_zh.ass"));
        assert!(merged[0].preferred);
        assert_eq!(merged[1].url, sidecar_url);
        assert_eq!(merged[1].language.as_deref(), Some("zh-Hans"));
        assert!(!merged[1].preferred);

        let _ = std::fs::remove_dir_all(&root);
    }
}
