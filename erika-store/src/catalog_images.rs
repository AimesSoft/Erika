//! One persisted, validated TMDB rendition configuration for all consumers.
use crate::{Db, catalog::Result};
use erika_catalog::artwork::{Asset, ImageConfiguration};

pub(crate) const KEY: &str = "catalog.tmdb.images";
#[derive(Default)]
pub struct Images(Option<ImageConfiguration>);
impl Images {
    pub(crate) fn from_setting(setting: Option<&str>) -> Self {
        Self(
            setting
                .and_then(|v| serde_json::from_str(v).ok())
                .and_then(|v| ImageConfiguration::parse(&v).ok()),
        )
    }
    pub fn url(&self, asset: Option<&Asset>, width: u32) -> String {
        asset
            .and_then(|a| a.url(self.0.as_ref(), width).ok())
            .unwrap_or_default()
    }
}
impl Db {
    pub fn catalog_images(&self) -> Images {
        Images::from_setting(self.setting(KEY).as_deref())
    }
    pub fn catalog_images_fresh(&self, now: i64) -> bool {
        self.setting(KEY)
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .filter(|body| ImageConfiguration::parse(body).is_ok())
            .and_then(|body| body["fetched_at"].as_i64())
            .is_some_and(|fetched| fetched <= now && now.saturating_sub(fetched) < 24 * 60 * 60)
    }
    pub fn catalog_save_images(&self, config: &ImageConfiguration) -> Result<()> {
        let mut body = serde_json::to_value(&config.sizes)?;
        body["secure_base_url"] = config.secure_base_url.clone().into();
        ImageConfiguration::parse(&body)?;
        body["fetched_at"] = crate::now().into();
        self.set_setting(KEY, Some(&serde_json::to_string(&body)?));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erika_catalog::artwork::{ArtworkKind, TMDB_IMAGE_ORIGIN_BASE, TMDB_IMAGE_PROXY_BASE};
    use erika_catalog::{Kind, ProviderRef};
    use serde_json::json;

    #[test]
    fn default_images_use_builtin_ladder_instead_of_original() {
        let owner = ProviderRef::tmdb(Kind::Tv, 42).unwrap();
        let poster = Asset {
            owner: owner.clone(),
            kind: ArtworkKind::Poster,
            file_path: "/poster.jpg".into(),
            language: Some("ja".into()),
            width: 1000,
            height: 1500,
            aspect_ratio: 0.667,
            image_vote: 0.0,
            image_votes: 0,
        };
        let svg_logo = Asset {
            owner,
            kind: ArtworkKind::Logo,
            file_path: "/logo.svg".into(),
            language: Some("ja".into()),
            width: 500,
            height: 200,
            aspect_ratio: 2.5,
            image_vote: 0.0,
            image_votes: 0,
        };
        let images = Images::default();
        assert_eq!(
            images.url(Some(&poster), 342),
            format!("{TMDB_IMAGE_PROXY_BASE}w342/poster.jpg")
        );
        assert_eq!(
            images.url(Some(&svg_logo), 300),
            format!("{TMDB_IMAGE_PROXY_BASE}original/logo.svg")
        );
        assert_eq!(images.url(None, 342), "");

        let db = Db::in_memory();
        let cfg = ImageConfiguration::parse(&json!({
            "secure_base_url": TMDB_IMAGE_ORIGIN_BASE,
            "poster_sizes": ["w342", "original"],
            "backdrop_sizes": ["w780", "original"],
            "logo_sizes": ["w300", "original"],
            "still_sizes": ["w300", "original"]
        }))
        .unwrap();
        db.catalog_save_images(&cfg).unwrap();
        assert_eq!(
            db.catalog_images().url(Some(&poster), 342),
            format!("{TMDB_IMAGE_PROXY_BASE}w342/poster.jpg")
        );
    }
}
