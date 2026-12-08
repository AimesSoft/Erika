//! Shared image selection: all frontends receive the same asset, not a
//! different site's poster. Image votes never become a show's rating.
use crate::{Error, Provider, ProviderRef, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const TMDB_IMAGE_PROXY_BASE: &str = "http://43.142.85.190/erika/img/tmdb/";
pub const BGM_IMAGE_PROXY_PREFIX: &str = "http://43.142.85.190/erika/img/bgm";
pub const TMDB_IMAGE_ORIGIN_BASE: &str = "https://image.tmdb.org/t/p/";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ArtworkKind {
    Poster,
    Backdrop,
    Logo,
    Still,
}
impl ArtworkKind {
    pub fn key(self) -> &'static str {
        match self {
            Self::Poster => "poster_sizes",
            Self::Backdrop => "backdrop_sizes",
            Self::Logo => "logo_sizes",
            Self::Still => "still_sizes",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Asset {
    pub owner: ProviderRef,
    pub kind: ArtworkKind,
    pub file_path: String,
    pub language: Option<String>,
    pub width: u32,
    pub height: u32,
    pub aspect_ratio: f64,
    #[serde(default)]
    pub image_vote: f64,
    #[serde(default)]
    pub image_votes: u64,
}
impl Asset {
    /// The gateway configuration chooses a rendition; an uncached configuration
    /// uses the built-in TMDB size ladder, never another provider's picture.
    pub fn url(&self, configuration: Option<&ImageConfiguration>, width: u32) -> Result<String> {
        self.validate()?;
        let url = match configuration {
            Some(configuration) => configuration.url(self, width)?,
            None => ImageConfiguration::builtin_default().url(self, width)?,
        };
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(rest) = url.strip_prefix(TMDB_IMAGE_ORIGIN_BASE) {
            return Ok(format!("{TMDB_IMAGE_PROXY_BASE}{rest}"));
        }
        #[cfg(target_arch = "wasm32")]
        if let Some(rest) = url.strip_prefix(TMDB_IMAGE_PROXY_BASE) {
            return Ok(format!("{TMDB_IMAGE_ORIGIN_BASE}{rest}"));
        }
        Ok(url)
    }
    pub fn validate(&self) -> Result<()> {
        self.owner.validate()?;
        if self.owner.provider != Provider::Tmdb
            || !valid_path(&self.file_path)
            || !self.aspect_ratio.is_finite()
            || self.aspect_ratio < 0.0
            || !self.image_vote.is_finite()
        {
            return Err(Error::invalid("图片资源不正确"));
        }
        Ok(())
    }
}
pub fn valid_path(path: &str) -> bool {
    path.starts_with('/')
        && path.len() <= 256
        && path.len() > 2
        && path[1..]
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
        && !path.contains("..")
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Artwork {
    pub poster: Option<Asset>,
    pub backdrop: Option<Asset>,
    pub logo: Option<Asset>,
    pub still: Option<Asset>,
}
impl Artwork {
    /// Missing fields are not erasures. Call only for the same media node.
    pub fn refresh(&mut self, fresh: Self) {
        if fresh.poster.is_some() {
            self.poster = fresh.poster;
        }
        if fresh.backdrop.is_some() {
            self.backdrop = fresh.backdrop;
        }
        if fresh.logo.is_some() {
            self.logo = fresh.logo;
        }
        if fresh.still.is_some() {
            self.still = fresh.still;
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImageConfiguration {
    pub secure_base_url: String,
    pub sizes: BTreeMap<String, Vec<String>>,
}
impl ImageConfiguration {
    pub fn builtin_default() -> Self {
        let mut sizes = BTreeMap::new();
        sizes.insert(
            "poster_sizes".into(),
            ["w92", "w154", "w185", "w342", "w500", "w780", "original"]
                .into_iter()
                .map(String::from)
                .collect(),
        );
        sizes.insert(
            "backdrop_sizes".into(),
            ["w300", "w780", "w1280", "original"]
                .into_iter()
                .map(String::from)
                .collect(),
        );
        sizes.insert(
            "still_sizes".into(),
            ["w92", "w185", "w300", "original"]
                .into_iter()
                .map(String::from)
                .collect(),
        );
        sizes.insert(
            "logo_sizes".into(),
            ["w45", "w92", "w154", "w185", "w300", "w500", "original"]
                .into_iter()
                .map(String::from)
                .collect(),
        );
        #[cfg(not(target_arch = "wasm32"))]
        let secure_base_url = TMDB_IMAGE_PROXY_BASE.to_string();
        #[cfg(target_arch = "wasm32")]
        let secure_base_url = TMDB_IMAGE_ORIGIN_BASE.to_string();
        Self {
            secure_base_url,
            sizes,
        }
    }

    pub fn parse(body: &serde_json::Value) -> Result<Self> {
        let body = body.get("images").unwrap_or(body);
        let base = body["secure_base_url"]
            .as_str()
            .ok_or_else(|| Error::invalid("缺少图片服务配置"))?;
        let parsed = url::Url::parse(base).map_err(|_| Error::invalid("图片服务地址不正确"))?;
        // Configuration is data, not permission to fetch arbitrary hosts.
        let allowed_origin = (
            parsed.scheme(),
            parsed.host_str(),
            parsed.port(),
            parsed.path(),
        );
        if !parsed.username().is_empty()
            || parsed.password().is_some()
            || parsed.query().is_some()
            || parsed.fragment().is_some()
            || !matches!(
                allowed_origin,
                ("https", Some("image.tmdb.org"), None, "/t/p/")
                    | ("http", Some("43.142.85.190"), None, "/erika/img/tmdb/")
            )
        {
            return Err(Error::invalid("图片服务地址不受支持"));
        }
        let mut sizes = BTreeMap::new();
        for key in [
            "poster_sizes",
            "backdrop_sizes",
            "logo_sizes",
            "still_sizes",
        ] {
            let values = body[key]
                .as_array()
                .ok_or_else(|| Error::invalid("图片尺寸配置不完整"))?;
            let values: Vec<String> = values
                .iter()
                .filter_map(|v| v.as_str())
                .filter(|v| {
                    *v == "original"
                        || v.strip_prefix('w')
                            .and_then(|n| n.parse::<u32>().ok())
                            .is_some_and(|n| n > 0 && n <= 16384)
                        || v.strip_prefix('h')
                            .and_then(|n| n.parse::<u32>().ok())
                            .is_some_and(|n| n > 0 && n <= 16384)
                })
                .map(String::from)
                .collect();
            if values.is_empty() {
                return Err(Error::invalid("图片没有有效尺寸"));
            }
            sizes.insert(key.into(), values);
        }
        Ok(Self {
            secure_base_url: parsed.as_str().to_string(),
            sizes,
        })
    }
    pub fn url(&self, asset: &Asset, target_width: u32) -> Result<String> {
        asset.validate()?;
        let sizes = self
            .sizes
            .get(asset.kind.key())
            .ok_or_else(|| Error::invalid("未知图片尺寸"))?;
        let mut widths: Vec<(u32, &str)> = sizes
            .iter()
            .filter_map(|v| {
                v.strip_prefix('w')
                    .and_then(|n| n.parse().ok())
                    .map(|n| (n, v.as_str()))
            })
            .collect();
        widths.sort_unstable();
        let size = if asset.file_path.ends_with(".svg") {
            sizes
                .iter()
                .find(|v| v.as_str() == "original")
                .map(|v| v.as_str())
        } else {
            widths
                .iter()
                .find(|(w, _)| *w >= target_width)
                .or_else(|| widths.last())
                .map(|(_, s)| *s)
                .or_else(|| {
                    sizes
                        .iter()
                        .find(|v| v.as_str() == "original")
                        .map(|v| v.as_str())
                })
        }
        .ok_or_else(|| Error::invalid("图片没有可用尺寸"))?;
        Ok(format!("{}{size}{}", self.secure_base_url, asset.file_path))
    }
}

pub fn languages(target: &str, original: &str) -> Vec<String> {
    language_list([target, original, "en", "null"])
}

/// Posters and title logos prefer the work's original language (e.g. Japanese
/// `ja`) ahead of `"zh"`, because TMDB pools Simplified and Traditional Chinese
/// under `"zh"` where localized anime covers and logos often replace the
/// original Japanese visual with Traditional Chinese lettering.
pub fn logo_languages(target: &str, original: &str) -> Vec<String> {
    language_list([original, target, "en", "null"])
}

fn language_list<const N: usize>(items: [&str; N]) -> Vec<String> {
    let mut result = Vec::new();
    for value in items {
        let value = value
            .split(['-', '_'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        if (value == "null" || value.len() == 2 && value.bytes().all(|c| c.is_ascii_alphabetic()))
            && !result.contains(&value)
        {
            result.push(value);
        }
    }
    result
}

pub fn choose(
    assets: &[Asset],
    kind: ArtworkKind,
    preferred: &[String],
    target_width: u32,
) -> Option<Asset> {
    fn rank(asset: &Asset, preferred: &[String]) -> usize {
        if asset.kind == ArtworkKind::Backdrop && asset.language.is_none() {
            return 0;
        }
        let tag = asset.language.as_deref().unwrap_or("null");
        preferred
            .iter()
            .position(|s| s == tag)
            .unwrap_or(preferred.len())
            + 1
    }
    let mut valid: Vec<&Asset> = assets
        .iter()
        .filter(|a| a.kind == kind && a.validate().is_ok())
        .collect();
    valid.sort_by(|a, b| {
        let a_enough = a.width >= target_width;
        let b_enough = b.width >= target_width;
        rank(a, preferred)
            .cmp(&rank(b, preferred))
            .then_with(|| b_enough.cmp(&a_enough))
            .then_with(|| b.image_vote.total_cmp(&a.image_vote))
            .then_with(|| b.image_votes.cmp(&a.image_votes))
            .then_with(|| {
                if !a_enough && !b_enough {
                    b.width.cmp(&a.width)
                } else {
                    std::cmp::Ordering::Equal
                }
            })
    });
    valid.first().map(|v| (*v).clone())
}

pub fn parse_images(owner: &ProviderRef, body: &serde_json::Value) -> Result<Vec<Asset>> {
    owner.validate()?;
    if body["id"].as_u64().map(|id| id.to_string()).as_deref() != Some(owner.id.as_str()) {
        return Err(Error::invalid("图片所属作品与请求不一致"));
    }
    let mut result = Vec::new();
    for (field, kind) in [
        ("posters", ArtworkKind::Poster),
        ("backdrops", ArtworkKind::Backdrop),
        ("logos", ArtworkKind::Logo),
        ("stills", ArtworkKind::Still),
    ] {
        if let Some(rows) = body.get(field) {
            let rows = rows
                .as_array()
                .ok_or_else(|| Error::invalid("图片列表不正确"))?;
            if rows.len() > 10000 {
                return Err(Error::invalid("图片列表太长"));
            }
            for row in rows {
                let asset = Asset {
                    owner: owner.clone(),
                    kind,
                    file_path: row["file_path"].as_str().unwrap_or_default().into(),
                    language: row["iso_639_1"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .map(String::from),
                    width: row["width"]
                        .as_u64()
                        .and_then(|v| v.try_into().ok())
                        .unwrap_or(0),
                    height: row["height"]
                        .as_u64()
                        .and_then(|v| v.try_into().ok())
                        .unwrap_or(0),
                    aspect_ratio: row["aspect_ratio"].as_f64().unwrap_or(0.0),
                    image_vote: row["vote_average"].as_f64().unwrap_or(0.0),
                    image_votes: row["vote_count"].as_u64().unwrap_or(0),
                };
                if asset.validate().is_ok() {
                    result.push(asset);
                }
            }
        }
    }
    Ok(result)
}

pub fn path_asset(owner: &ProviderRef, kind: ArtworkKind, path: &str) -> Option<Asset> {
    valid_path(path).then(|| Asset {
        owner: owner.clone(),
        kind,
        file_path: path.into(),
        language: None,
        width: 0,
        height: 0,
        aspect_ratio: 0.0,
        image_vote: 0.0,
        image_votes: 0,
    })
}

/// Validates `https://lain.bgm.tv/pic/...` and extracts its `/pic/...` path.
pub fn bangumi_pic_path(url: &str) -> Option<String> {
    let trimmed = url.trim();
    let parsed = url::Url::parse(trimmed).ok()?;
    if parsed.scheme() == "https"
        && parsed.host_str() == Some("lain.bgm.tv")
        && parsed.username().is_empty()
        && parsed.password().is_none()
        && parsed.port().is_none()
        && parsed.query().is_none()
        && parsed.fragment().is_none()
        && parsed.path().starts_with("/pic/")
        && !parsed.path().contains("..")
    {
        Some(parsed.path().to_string())
    } else {
        None
    }
}

pub fn accelerate_bangumi_image(url: &str) -> String {
    let trimmed = url.trim();
    #[cfg(target_arch = "wasm32")]
    {
        trimmed.to_string()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        bangumi_pic_path(trimmed).map_or_else(
            || trimmed.to_string(),
            |path| format!("{BGM_IMAGE_PROXY_PREFIX}{path}"),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Kind;
    use serde_json::json;
    #[test]
    fn posters_and_logos_are_separate_and_null_backgrounds_survive() {
        let owner = ProviderRef::tmdb(Kind::Tv, 12).unwrap();
        let images = parse_images(
            &owner,
            &json!({"id":12,
            "posters":[
                {"file_path":"/p_zh.jpg","iso_639_1":"zh","width":800},
                {"file_path":"/p_ja.jpg","iso_639_1":"ja","width":800}
            ],
            "backdrops":[{"file_path":"/b.jpg","iso_639_1":null,"width":1920}],
            "logos":[{"file_path":"/l.png","iso_639_1":"ja","width":1000}]}),
        )
        .unwrap();
        let prefs = languages("zh-CN", "ja");
        let orig_prefs = logo_languages("zh-CN", "ja");
        assert_eq!(prefs, ["zh", "ja", "en", "null"]);
        assert_eq!(orig_prefs, ["ja", "zh", "en", "null"]);
        assert_eq!(
            choose(&images, ArtworkKind::Poster, &orig_prefs, 780)
                .unwrap()
                .file_path,
            "/p_ja.jpg"
        );
        assert_eq!(
            choose(&images, ArtworkKind::Logo, &orig_prefs, 800)
                .unwrap()
                .file_path,
            "/l.png"
        );
        assert_eq!(
            choose(&images, ArtworkKind::Backdrop, &prefs, 1920)
                .unwrap()
                .file_path,
            "/b.jpg"
        );
        assert!(choose(&images, ArtworkKind::Still, &prefs, 800).is_none());
        assert!(!valid_path("//example.com/a.png"));
        assert!(!valid_path("/../private"));
    }
    #[test]
    fn movie_and_tv_artwork_owners_do_not_collide() {
        let owner = ProviderRef::tmdb(Kind::Movie, 9).unwrap();
        assert!(parse_images(&owner, &json!({"id":10})).is_err());
        let mut art = Artwork {
            poster: path_asset(&owner, ArtworkKind::Poster, "/a.jpg"),
            ..Default::default()
        };
        art.refresh(Artwork::default());
        assert!(art.poster.is_some());
    }

    #[test]
    fn asset_url_none_uses_builtin_ladder_and_svg_uses_original() {
        let owner = ProviderRef::tmdb(Kind::Tv, 55).unwrap();
        let poster = path_asset(&owner, ArtworkKind::Poster, "/poster.jpg").unwrap();
        let svg_logo = path_asset(&owner, ArtworkKind::Logo, "/title.svg").unwrap();

        assert_eq!(
            poster.url(None, 342).unwrap(),
            format!("{TMDB_IMAGE_PROXY_BASE}w342/poster.jpg")
        );
        assert_eq!(
            svg_logo.url(None, 300).unwrap(),
            format!("{TMDB_IMAGE_PROXY_BASE}original/title.svg")
        );

        let origin_cfg = ImageConfiguration::parse(&json!({
            "secure_base_url": TMDB_IMAGE_ORIGIN_BASE,
            "poster_sizes": ["w185", "w500", "original"],
            "backdrop_sizes": ["w780", "original"],
            "logo_sizes": ["w300", "original"],
            "still_sizes": ["w300", "original"]
        }))
        .unwrap();
        assert_eq!(
            poster.url(Some(&origin_cfg), 342).unwrap(),
            format!("{TMDB_IMAGE_PROXY_BASE}w500/poster.jpg")
        );
    }

    #[test]
    fn image_configuration_parse_enforces_whitelist_and_rejects_ssrf() {
        let sizes = json!({
            "poster_sizes": ["w342", "original"],
            "backdrop_sizes": ["w780", "original"],
            "logo_sizes": ["w300", "original"],
            "still_sizes": ["w300", "original"]
        });
        let mut ok_proxy = sizes.clone();
        ok_proxy["secure_base_url"] = json!(TMDB_IMAGE_PROXY_BASE);
        assert!(ImageConfiguration::parse(&ok_proxy).is_ok());

        let mut ok_origin = sizes.clone();
        ok_origin["secure_base_url"] = json!(TMDB_IMAGE_ORIGIN_BASE);
        assert!(ImageConfiguration::parse(&ok_origin).is_ok());

        for bad in [
            "https://evil.example/t/p/",
            "http://image.tmdb.org/t/p/",
            "https://43.142.85.190/erika/img/tmdb/",
            "http://43.142.85.190:8080/erika/img/tmdb/",
            "http://43.142.85.190/other/path/",
            "http://user:pass@43.142.85.190/erika/img/tmdb/",
            "http://43.142.85.190/erika/img/tmdb/?x=1",
            "http://43.142.85.190/erika/img/tmdb/#frag",
            "http://127.0.0.1/erika/img/tmdb/",
        ] {
            let mut body = sizes.clone();
            body["secure_base_url"] = json!(bad);
            assert!(ImageConfiguration::parse(&body).is_err(), "{bad}");
        }
    }

    #[test]
    fn accelerate_bangumi_image_rewrites_only_valid_lain_pic_urls() {
        assert_eq!(
            accelerate_bangumi_image(" https://lain.bgm.tv/pic/cover/l/ab/cd/12345.jpg "),
            format!("{BGM_IMAGE_PROXY_PREFIX}/pic/cover/l/ab/cd/12345.jpg")
        );
        for unchanged in [
            "http://lain.bgm.tv/pic/cover/l/123.jpg",
            "https://other.bgm.tv/pic/cover/l/123.jpg",
            "https://lain.bgm.tv/pic/../secret.jpg",
            "https://lain.bgm.tv/pic/cover/a..b.jpg",
            "https://lain.bgm.tv/pic/cover/l/123.jpg?foo=1",
            "https://lain.bgm.tv/pic/cover/l/123.jpg#bar",
            "https://lain.bgm.tv/other/123.jpg",
            "https://user@lain.bgm.tv/pic/cover/l/123.jpg",
            "https://lain.bgm.tv:8443/pic/cover/l/123.jpg",
        ] {
            assert_eq!(accelerate_bangumi_image(unchanged), unchanged);
        }
    }

    #[test]
    fn choose_preserves_tmdb_order_when_equal_votes_meet_target_width() {
        let owner = ProviderRef::tmdb(Kind::Tv, 45790).unwrap();
        let preferred = logo_languages("zh-CN", "ja");

        // Equal language + 0 votes + both meet target_width (640): earlier TMDB entry wins.
        let images = parse_images(
            &owner,
            &json!({
                "id": 45790,
                "logos": [
                    {"file_path": "/main_series.png", "iso_639_1": "ja", "width": 1123, "vote_average": 0.0, "vote_count": 0},
                    {"file_path": "/later_arc.png", "iso_639_1": "ja", "width": 1530, "vote_average": 0.0, "vote_count": 0}
                ]
            }),
        )
        .unwrap();
        assert_eq!(
            choose(&images, ArtworkKind::Logo, &preferred, 640)
                .unwrap()
                .file_path,
            "/main_series.png"
        );

        // Higher votes still win over earlier 0-vote entries when both meet target_width.
        let voted = parse_images(
            &owner,
            &json!({
                "id": 45790,
                "logos": [
                    {"file_path": "/main_series.png", "iso_639_1": "ja", "width": 1123, "vote_average": 0.0, "vote_count": 0},
                    {"file_path": "/voted.png", "iso_639_1": "ja", "width": 800, "vote_average": 5.0, "vote_count": 1}
                ]
            }),
        )
        .unwrap();
        assert_eq!(
            choose(&voted, ArtworkKind::Logo, &preferred, 640)
                .unwrap()
                .file_path,
            "/voted.png"
        );

        // When both are below target_width, the wider image still wins.
        let small = parse_images(
            &owner,
            &json!({
                "id": 45790,
                "logos": [
                    {"file_path": "/small.png", "iso_639_1": "ja", "width": 300, "vote_average": 0.0, "vote_count": 0},
                    {"file_path": "/wider_small.png", "iso_639_1": "ja", "width": 500, "vote_average": 0.0, "vote_count": 0}
                ]
            }),
        )
        .unwrap();
        assert_eq!(
            choose(&small, ArtworkKind::Logo, &preferred, 640)
                .unwrap()
                .file_path,
            "/wider_small.png"
        );
    }
}
