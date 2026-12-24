//! Sidecar external subtitle discovery for local videos.
//!
//! Scans the video's own directory as well as sibling `Subs/` / `Subtitles/`
//! directories (including `<Subs|Subtitles>/<video_stem>/` episode folders) for
//! exact-stem and separator-bounded language-suffix subtitles, inferring BCP-47
//! language tags solely from the subtitle's own suffix or episode-subfolder
//! filename so release-group tags in the video stem (e.g. `[Eng Sub]`) never
//! pollute language selection.

use crate::kernel::InitialExternalSubtitle;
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
        let url = bern::resources::file_url(&path);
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
        let url = bern::resources::file_url(&path);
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
}
