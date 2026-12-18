//! The market: the plugins its indexes list, and fetching one into the
//! plugins folder. Erika's market lists folders of `pack.json`, the script
//! and `icon.png`; a debug build lists the local `erika_plugins` folder's
//! plugins first (`build.rs`).
//!
//! A plugin handed around on its own is a package, `.epk`: a zip archive of
//! its folder, `pack.json` at its root. Installed, it is that folder again.

use super::pack::{Pack, PackMedia, PackRequire};
use serde_json::Value;
#[cfg(not(target_arch = "wasm32"))]
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

fn short_digest_hex(bytes: &[u8]) -> String {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let digest = format!("{:x}", Sha256::digest(bytes));
        digest[..16].to_string()
    }
    #[cfg(target_arch = "wasm32")]
    {
        let mut hash: u64 = 0xcbf29ce484222325;
        for &b in bytes {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x100000001b3);
        }
        format!("{hash:016x}")
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod download;
#[cfg(not(target_arch = "wasm32"))]
mod external;

#[cfg(not(target_arch = "wasm32"))]
use aimes_plugin_mirror_client::{DecodedIcon, TrustedFileHashes, verify_sha256};
#[cfg(not(target_arch = "wasm32"))]
use std::collections::BTreeMap;

#[allow(dead_code)]
pub(super) enum PackageFetchError {
    /// The `.epk` file does not exist (HTTP 404 or local NotFound).
    NotFound(String),
    /// Security, integrity, corrupt archive, or transport failure.
    Hard(String),
}

#[derive(Clone, Copy)]
pub(super) enum Resource {
    Index,
    Pack,
    Script,
    Readme,
    Image,
}

impl Resource {
    #[cfg(not(target_arch = "wasm32"))]
    fn label(self) -> &'static str {
        match self {
            Self::Index => "插件索引",
            Self::Pack => "插件声明",
            Self::Script => "插件脚本",
            Self::Readme => "插件说明",
            Self::Image => "插件图片",
        }
    }
}

fn resource(address: &str, kind: Resource) -> Result<Vec<u8>, String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        download::read(address, kind)
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = kind;
        get(address)
    }
}

fn read_package(
    address: &str,
    explicit_sha256: Option<&str>,
) -> Result<Vec<u8>, PackageFetchError> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        download::read_package(address, explicit_sha256)
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (address, explicit_sha256);
        Err(PackageFetchError::Hard(
            "网页版暂时连不上插件市场".into(),
        ))
    }
}

pub(super) fn readme(address: &str) -> Result<Vec<u8>, String> {
    resource(address, Resource::Readme)
}

pub(super) fn cached_image(address: &str) -> Option<String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        download::cached_image(address)
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = address;
        None
    }
}

/// Erika's own plugin market.
pub const ERIKA_INDEX: &str =
    "https://raw.githubusercontent.com/AimesSoft/erika_plugins/refs/heads/main/plugins.json";
/// More indexes, separated by `;`: addresses or local `plugins.json` files,
/// for trying a market before it is published; `-` reads none at all.
pub const INDEX_VARIABLE: &str = "ERIKA_PLUGIN_INDEX";
/// A folder to install plugins in, in place of the application's own.
pub const FOLDER_VARIABLE: &str = "ERIKA_PLUGIN_DIR";
/// The extension of a plugin package.
pub const PACKAGE_EXTENSION: &str = "epk";
/// The most a package may hold unpacked, against archives that inflate
/// without end.
const PACKAGE_LIMIT: u64 = 32 << 20;

mod local {
    // The packages of the local `erika_plugins` folder, by id; none in a
    // release build.
    include!(concat!(env!("OUT_DIR"), "/local_plugins.rs"));
}

/// A plugin a market lists.
#[derive(Debug, Clone, PartialEq)]
pub struct Listing {
    pub pack: Pack,
    pub files: Files,
    /// Optional single-package (`.epk`) address/URL preferred on install,
    /// with `files` (`Files::Folder`) retained as fallback.
    pub package: Option<String>,
    /// Optional explicit SHA-256 hex digest declared for `package`.
    pub package_sha256: Option<String>,
    /// Its icon, where the market keeps it.
    pub image: Option<String>,
    /// Declared gallery screenshots / GIFs (`pack.json` `media`).
    pub media: Vec<PackMedia>,
    /// Prerequisite plugin IDs declared in `pluginDepends`.
    pub plugin_depends: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Files {
    /// An Erika folder: its address, holding `pack.json`.
    Folder(String),
    /// A package of the local `erika_plugins` folder this build carries.
    Local(&'static [u8]),
}

/// The indexes to read.
pub fn indexes() -> Vec<String> {
    let mut indexes = vec![ERIKA_INDEX.to_string()];
    if let Ok(more) = std::env::var(INDEX_VARIABLE) {
        if more.trim() == "-" {
            return Vec::new();
        }
        indexes.extend(
            more.split(';')
                .map(str::trim)
                .filter(|index| !index.is_empty())
                .map(String::from),
        );
    }
    indexes
}

/// Read an address: http(s), `file://`, or a local path.
#[cfg(not(target_arch = "wasm32"))]
pub fn get(address: &str) -> Result<Vec<u8>, String> {
    if address.starts_with("https://") || address.starts_with("http://") {
        let mut response = download::http_agent(address.starts_with("https://"))
            .get(address)
            .call()
            .map_err(|error| format!("{address}：{error}"))?;
        return response
            .body_mut()
            .with_config()
            .limit(8 << 20)
            .read_to_vec()
            .map_err(|error| error.to_string());
    }
    let path = bern::files::file_path(address).unwrap_or_else(|| PathBuf::from(address));
    std::fs::read(&path).map_err(|error| format!("{}：{error}", path.display()))
}

#[cfg(target_arch = "wasm32")]
pub fn get(_address: &str) -> Result<Vec<u8>, String> {
    Err("网页版暂时连不上插件市场".into())
}

/// Convert a `raw.githubusercontent.com` URL into the corresponding GitHub
/// web URL (`tree` for folders, `blob` for files) so the user can inspect the
/// plugin source directly in their browser.
pub(super) fn github_url_for_raw(raw_url: &str, is_file: bool) -> Option<String> {
    let rest = raw_url.strip_prefix("https://raw.githubusercontent.com/")?;
    let mut parts = rest.splitn(4, '/');
    let owner = parts.next()?.trim();
    let repo = parts.next()?.trim();
    let third = parts.next()?.trim();
    let tail = parts.next()?.trim();
    if owner.is_empty() || repo.is_empty() || third.is_empty() || tail.is_empty() {
        return None;
    }
    let (branch, path) = if third == "refs" {
        let after_heads = tail.strip_prefix("heads/")?;
        let (branch, path) = after_heads.split_once('/')?;
        (branch, path)
    } else {
        (third, tail)
    };
    let path = path.trim_matches('/');
    if branch.is_empty() || path.is_empty() {
        return None;
    }
    let kind = if is_file { "blob" } else { "tree" };
    Some(format!("https://github.com/{owner}/{repo}/{kind}/{branch}/{path}"))
}

/// Mirror a local plugin icon or media file into a content-addressed cache
/// file (`<sha256_prefix>-<basename>`). Updating a plugin in-place overwrites
/// `plugins/<id>/icon.png` at the exact same path; content-addressing changes
/// the `file://` URL immediately so native image caches (`BernPictures`, etc.)
/// never serve a stale icon or GIF after an update.
pub(super) fn cached_local_file(path: &Path) -> Option<String> {
    if !path.is_file() {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    if bytes.is_empty() {
        return None;
    }
    let base = bern::storage::cache_dir()
        .map(|dir| dir.join("plugin-local"))
        .or_else(|| folder().map(|dir| dir.join(".local-cache")))
        .unwrap_or_else(|| std::env::temp_dir().join("erika-plugin-local"));
    let short = short_digest_hex(&bytes);
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty() && !name.contains(['/', '\\']))
        .unwrap_or("asset.bin");
    let target = base.join(format!("{short}-{file_name}"));
    if !target.is_file()
        || std::fs::metadata(&target).ok().map(|m| m.len()) != Some(bytes.len() as u64)
    {
        if std::fs::create_dir_all(&base).is_ok() {
            let tmp = base.join(format!(".{}-{short}.tmp", std::process::id()));
            if std::fs::write(&tmp, &bytes).is_ok() {
                if std::fs::rename(&tmp, &target).is_err() {
                    let _ = std::fs::remove_file(&tmp);
                }
            }
        }
    }
    let chosen = if target.is_file() {
        target
    } else {
        path.to_path_buf()
    };
    Some(bern::media::MediaSource::file(chosen).url)
}

/// The address `relative` names beside `base`, the index or folder it is
/// listed in.
pub fn beside(base: &str, relative: &str) -> String {
    if relative.contains("://") || relative.starts_with('/') || Path::new(relative).is_absolute() {
        return relative.to_string();
    }
    // A local index on Windows has its folder written with backslashes.
    let folder = base.rfind(['/', '\\']).map_or("", |at| &base[..at]);
    format!("{folder}/{}", relative.trim_start_matches("./"))
}

fn is_remote_http_url(address: &str) -> bool {
    address.starts_with("https://") || address.starts_with("http://")
}

fn is_safe_relative_package_path(path: &str) -> bool {
    let trimmed = path.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('/')
        || trimmed.starts_with('\\')
        || trimmed.contains('\\')
        || trimmed.contains('\0')
        || trimmed.contains(':')
    {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("%2e") || lower.contains("%2f") || lower.contains("%5c") {
        return false;
    }
    trimmed
        .split('/')
        .all(|seg| !seg.is_empty() && seg != "." && seg != "..")
}

fn derive_package_address(
    index_address: &str,
    entry: &Value,
    pack_id: &str,
    is_official: bool,
    has_official_epk: Option<bool>,
) -> Option<String> {
    if let Some(raw) = entry
        .get("package")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if is_remote_http_url(raw) {
            return Some(raw.to_string());
        }
        let rel = raw.trim_start_matches("./");
        if is_safe_relative_package_path(rel) {
            return Some(beside(index_address, rel));
        }
        return None;
    }

    if !is_official {
        return None;
    }

    let epk_rel = format!("dist/{pack_id}.{PACKAGE_EXTENSION}");
    match has_official_epk {
        Some(false) => None,
        Some(true) | None => Some(beside(index_address, &epk_rel)),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn find_inline_icon<'a>(
    pack_id: &str,
    icon_address: &str,
    inline_icons: &'a BTreeMap<String, DecodedIcon>,
    trusted_files: &TrustedFileHashes,
) -> Option<&'a DecodedIcon> {
    let expected_rel = download::official_rel_path(icon_address);
    let candidate = inline_icons
        .get(pack_id)
        .filter(|icon| {
            expected_rel
                .as_deref()
                .is_none_or(|rel| rel == icon.path.as_str())
        })
        .or_else(|| {
            expected_rel
                .as_deref()
                .and_then(|rel| inline_icons.values().find(|icon| icon.path == rel))
        })?;
    if let Some(expected_sha) = trusted_files.lookup_sha256(&candidate.path)
        && verify_sha256(&candidate.bytes, expected_sha).is_err()
    {
        return None;
    }
    Some(candidate)
}

#[cfg(not(target_arch = "wasm32"))]
fn parse_index_listings(
    address: &str,
    bytes: &[u8],
    is_official: bool,
    inline_icons: &BTreeMap<String, DecodedIcon>,
    trusted_files: &TrustedFileHashes,
    mut cache_inline: impl FnMut(&str, &[u8]) -> Option<String>,
    mut cache_remote: impl FnMut(&str) -> Option<String>,
) -> Result<Vec<Listing>, String> {
    let index: Value =
        serde_json::from_slice(bytes).map_err(|error| format!("{address}：{error}"))?;
    let entries = index
        .get("plugins")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{address} 里没有 plugins"))?;
    let mut listings = Vec::new();
    for entry in entries {
        let Some(path) = entry.get("path").and_then(Value::as_str) else {
            continue;
        };
        let Ok(mut pack) = Pack::from_pack(entry) else {
            continue;
        };
        let folder = beside(address, path.trim_end_matches('/'));
        if pack.github.trim().is_empty() {
            if let Some(url) = github_url_for_raw(&folder, false) {
                pack.github = url;
            }
        }
        let epk_rel = format!("dist/{}.{PACKAGE_EXTENSION}", pack.id);
        let has_official_epk = if is_official && !trusted_files.is_empty() {
            Some(trusted_files.has_file(&epk_rel))
        } else {
            None
        };
        let package = derive_package_address(address, entry, &pack.id, is_official, has_official_epk);
        let package_sha256 = entry
            .get("sha256")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        let image = pack.image.as_ref().map(|image| {
            let icon_address = format!("{folder}/{image}");
            if let Some(decoded) =
                find_inline_icon(&pack.id, &icon_address, inline_icons, trusted_files)
                && let Some(cached) = cache_inline(&icon_address, &decoded.bytes)
            {
                return cached;
            }
            cache_remote(&icon_address).unwrap_or(icon_address)
        });
        let media = pack.media.clone();
        let plugin_depends = pack.plugin_depends.clone();
        listings.push(Listing {
            pack,
            files: Files::Folder(folder),
            package,
            package_sha256,
            image,
            media,
            plugin_depends,
        });
    }
    Ok(listings)
}

/// The plugins one index lists.
pub fn read_index(address: &str) -> Result<Vec<Listing>, String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let fetched = download::read_index(address)?;
        parse_index_listings(
            address,
            &fetched.bytes,
            fetched.is_official,
            &fetched.inline_icons,
            &fetched.trusted_files,
            download::cache_inline_icon,
            cached_image,
        )
    }
    #[cfg(target_arch = "wasm32")]
    {
        let bytes = resource(address, Resource::Index)?;
        let index: Value =
            serde_json::from_slice(&bytes).map_err(|error| format!("{address}：{error}"))?;
        let entries = index
            .get("plugins")
            .and_then(Value::as_array)
            .ok_or_else(|| format!("{address} 里没有 plugins"))?;
        let mut listings = Vec::new();
        for entry in entries {
            let Some(path) = entry.get("path").and_then(Value::as_str) else {
                continue;
            };
            let Ok(mut pack) = Pack::from_pack(entry) else {
                continue;
            };
            let folder = beside(address, path.trim_end_matches('/'));
            if pack.github.trim().is_empty() {
                if let Some(url) = github_url_for_raw(&folder, false) {
                    pack.github = url;
                }
            }
            let package = derive_package_address(address, entry, &pack.id, false, None);
            let package_sha256 = entry
                .get("sha256")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from);
            let image = pack.image.as_ref().map(|image| {
                let address = format!("{folder}/{image}");
                cached_image(&address).unwrap_or(address)
            });
            let media = pack.media.clone();
            let plugin_depends = pack.plugin_depends.clone();
            listings.push(Listing {
                pack,
                files: Files::Folder(folder),
                package,
                package_sha256,
                image,
                media,
                plugin_depends,
            });
        }
        Ok(listings)
    }
}

/// Every index's plugins, the first index's where two list the same one,
/// and why the indexes that failed did. Erika's market is not published
/// yet: its failure is not reported.
pub fn read_all() -> (Vec<Listing>, Vec<String>) {
    let mut listings: Vec<Listing> = local_listings();
    let mut errors = Vec::new();
    for index in indexes() {
        match read_index(&index) {
            Ok(found) => {
                for listing in found {
                    if !listings
                        .iter()
                        .any(|known| known.pack.id == listing.pack.id)
                    {
                        listings.push(listing);
                    }
                }
            }
            Err(_) if index == ERIKA_INDEX => {}
            Err(error) => errors.push(error),
        }
    }
    (listings, errors)
}

/// The plugins of the local `erika_plugins` folder this build carries, each
/// with its icon written out where the market can show it.
fn local_listings() -> Vec<Listing> {
    local::LOCAL_PLUGINS
        .iter()
        .filter_map(|(id, package)| {
            let mut archive = zip::ZipArchive::new(std::io::Cursor::new(*package)).ok()?;
            let declared: Value =
                serde_json::from_slice(&read_entry(&mut archive, "pack.json").ok()?).ok()?;
            let mut pack = Pack::from_pack(&declared).ok()?;
            if pack.github.trim().is_empty() {
                pack.github = format!(
                    "https://github.com/AimesSoft/erika_plugins/tree/main/plugins/{id}"
                );
            }
            let image = pack.image.as_ref().and_then(|name| {
                let bytes = read_entry(&mut archive, name).ok()?;
                let short = short_digest_hex(&bytes);
                let path = folder()?.join(".icons").join(format!("{id}-{short}.png"));
                std::fs::create_dir_all(path.parent()?).ok()?;
                if std::fs::metadata(&path).ok().map(|m| m.len()) != Some(bytes.len() as u64) {
                    std::fs::write(&path, &bytes).ok()?;
                }
                Some(bern::prelude::MediaSource::file(path).url)
            });
            let media = pack.media.clone();
            let plugin_depends = pack.plugin_depends.clone();
            Some(Listing {
                pack,
                files: Files::Local(package),
                package: None,
                package_sha256: None,
                image,
                media,
                plugin_depends,
            })
        })
        .collect()
}

/// One file of a package, whole.
pub fn package_file(package: &[u8], name: &str) -> Result<Vec<u8>, String> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(package))
        .map_err(|_| "这不是 Erika 插件包".to_string())?;
    read_entry(&mut archive, name)
}

/// Extract one relative media/image asset from a bundled `.epk` package into a
/// local cache directory so `Image(source: ...)` can display PNG/JPG/WebP/GIF files.
pub(super) fn cache_package_asset(id: &str, package: &[u8], relative: &str) -> Option<String> {
    let relative = relative.trim_start_matches("./");
    if relative.is_empty()
        || relative.starts_with('/')
        || relative.starts_with('\\')
        || relative.contains(':')
        || relative
            .split(['/', '\\'])
            .any(|seg| seg.is_empty() || seg == "." || seg == "..")
    {
        return None;
    }
    let bytes = package_file(package, relative).ok()?;
    let short = short_digest_hex(&bytes);
    let base = bern::storage::cache_dir()
        .map(|dir| dir.join("plugin-media"))
        .or_else(|| folder().map(|dir| dir.join(".media")))
        .unwrap_or_else(|| std::env::temp_dir().join("erika-plugin-media"));
    let rel_path = Path::new(relative);
    let file_name = rel_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("asset.bin");
    let parent_rel = rel_path.parent().unwrap_or_else(|| Path::new(""));
    let target = base
        .join(id)
        .join(parent_rel)
        .join(format!("{short}-{file_name}"));
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).ok()?;
    }
    if std::fs::metadata(&target).ok().map(|m| m.len()) != Some(bytes.len() as u64) {
        std::fs::write(&target, &bytes).ok()?;
    }
    Some(bern::prelude::MediaSource::file(target).url)
}

/// One file of an opened package, whole.
fn read_entry<R: std::io::Read + std::io::Seek>(
    archive: &mut zip::ZipArchive<R>,
    name: &str,
) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let file = archive
        .by_name(name)
        .map_err(|_| format!("插件包里没有 {name}"))?;
    let mut bytes = Vec::new();
    file.take(PACKAGE_LIMIT)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    Ok(bytes)
}

/// Where plugins are installed, each in a folder named by its id.
pub fn folder() -> Option<PathBuf> {
    if let Some(folder) = std::env::var_os(FOLDER_VARIABLE) {
        return Some(PathBuf::from(folder));
    }
    bern::storage::data_dir().map(|dir| dir.join("plugins"))
}

fn verify_package_matches_listing(package: &[u8], expected: &Pack) -> Result<(), String> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(package))
        .map_err(|_| "这不是 Erika 插件包".to_string())?;
    let declared: Value = serde_json::from_slice(&read_entry(&mut archive, "pack.json")?)
        .map_err(|error| format!("插件包内 pack.json 无效：{error}"))?;
    let pack = Pack::from_pack(&declared)?;
    if pack.id != expected.id {
        return Err(format!(
            "插件包 id 不匹配：期望「{}」，实际「{}」",
            expected.id, pack.id
        ));
    }
    if !expected.version.is_empty() && pack.version != expected.version {
        return Err(format!(
            "插件包版本不匹配：期望「{}」，实际「{}」",
            expected.version, pack.version
        ));
    }
    Ok(())
}

pub(super) struct InstallDependCheck<'a> {
    pub installed_ids: &'a HashSet<String>,
    pub known_names: &'a HashMap<String, String>,
}

pub(super) fn format_missing_depends_error(
    missing_ids: &[String],
    known_names: &HashMap<String, String>,
) -> String {
    let labels: Vec<String> = missing_ids
        .iter()
        .map(|dep_id| match known_names.get(dep_id) {
            Some(name) if !name.is_empty() && name != dep_id => format!("「{name}」（{dep_id}）"),
            _ => format!("「{dep_id}」"),
        })
        .collect();
    format!("需要先安装前置插件 {}", labels.join("、"))
}

fn check_pack_depends(pack: &Pack, check: Option<&InstallDependCheck<'_>>) -> Result<(), String> {
    let Some(check) = check else {
        return Ok(());
    };
    let missing: Vec<String> = pack
        .plugin_depends
        .iter()
        .filter(|dep| !check.installed_ids.contains(dep.as_str()))
        .cloned()
        .collect();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format_missing_depends_error(&missing, check.known_names))
    }
}

/// Inspect the `pack.json` inside a local folder or `.epk` archive without
/// unpacking or modifying the plugins directory.
pub(super) fn inspect_local_pack(path: &Path) -> Result<Pack, String> {
    if path.is_dir() {
        let declared: Value = serde_json::from_slice(
            &std::fs::read(path.join("pack.json"))
                .map_err(|_| "文件夹里没有 pack.json".to_string())?,
        )
        .map_err(|error| format!("pack.json：{error}"))?;
        return Pack::from_pack(&declared);
    }
    let is_epk = path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case(PACKAGE_EXTENSION));
    if !is_epk {
        return Err("请选择本地的 Erika 插件包（.epk）或插件文件夹".into());
    }
    let bytes = std::fs::read(path).map_err(|error| format!("{}：{error}", path.display()))?;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&bytes))
        .map_err(|_| "这不是 Erika 插件包".to_string())?;
    let declared: Value = serde_json::from_slice(&read_entry(&mut archive, "pack.json")?)
        .map_err(|error| format!("pack.json：{error}"))?;
    Pack::from_pack(&declared)
}

/// Fetch `listing` and install it, in place of an installed version.
#[allow(dead_code)]
pub fn install(listing: &Listing) -> Result<Pack, String> {
    let root = folder().ok_or("没有可以安装插件的地方")?;
    install_into_with_check(&root, listing, None)
}

pub(super) fn install_checked(
    listing: &Listing,
    installed_ids: &HashSet<String>,
    known_names: &HashMap<String, String>,
) -> Result<Pack, String> {
    let root = folder().ok_or("没有可以安装插件的地方")?;
    let check = InstallDependCheck {
        installed_ids,
        known_names,
    };
    check_pack_depends(&listing.pack, Some(&check))?;
    install_into_with_check(&root, listing, Some(&check))
}

#[cfg(test)]
fn install_into(root: &Path, listing: &Listing) -> Result<Pack, String> {
    install_into_with_check(root, listing, None)
}

fn install_into_with_check(
    root: &Path,
    listing: &Listing,
    depend_check: Option<&InstallDependCheck<'_>>,
) -> Result<Pack, String> {
    match &listing.files {
        Files::Local(package) => unpack_into_with_check(root, package, depend_check),
        Files::Folder(address) => {
            if let Some(package_address) = listing.package.as_deref() {
                match read_package(package_address, listing.package_sha256.as_deref()) {
                    Ok(bytes) => {
                        verify_package_matches_listing(&bytes, &listing.pack)?;
                        return unpack_into_with_check(root, &bytes, depend_check);
                    }
                    Err(PackageFetchError::NotFound(_)) => {
                        // Single package does not exist on this source: fall back to folder files.
                    }
                    Err(PackageFetchError::Hard(err)) => {
                        return Err(err);
                    }
                }
            }
            install_from_folder_into(root, address, depend_check)
        }
    }
}

fn install_from_folder_into(
    root: &Path,
    address: &str,
    depend_check: Option<&InstallDependCheck<'_>>,
) -> Result<Pack, String> {
    let pack_json = resource(&format!("{address}/pack.json"), Resource::Pack)?;
    let declared: Value =
        serde_json::from_slice(&pack_json).map_err(|error| format!("pack.json：{error}"))?;
    let pack = Pack::from_pack(&declared)?;
    check_pack_depends(&pack, depend_check)?;
    let script = if pack.main.is_empty() {
        None
    } else {
        Some(resource(
            &format!("{address}/{}", pack.main),
            Resource::Script,
        )?)
    };
    let image = match &pack.image {
        Some(image) => Some(resource(&format!("{address}/{image}"), Resource::Image)?),
        None => None,
    };
    let readme = readme(&format!("{address}/README.md")).ok();
    let mut assets = Vec::new();
    for file in pack.shader_files() {
        let bytes = resource(&format!("{address}/{file}"), Resource::Script)?;
        assets.push((file, bytes));
    }
    for file in pack.media_files() {
        if let Ok(bytes) = resource(&format!("{address}/{file}"), Resource::Image) {
            assets.push((file, bytes));
        }
    }
    validate_pack_shaders(&pack, |name| {
        assets
            .iter()
            .find(|(file, _)| file == name)
            .map(|(_, bytes)| bytes.clone())
            .ok_or_else(|| format!("插件里没有 {name}"))
    })?;
    place_into(
        root,
        &pack,
        script.as_deref(),
        image.as_deref(),
        readme.as_deref(),
        &assets,
    )
}

/// Validates every upscaler network and post-process shader declared in `pack`
/// before committing the plugin to disk.
fn validate_pack_shaders(
    pack: &Pack,
    mut read_file: impl FnMut(&str) -> Result<Vec<u8>, String>,
) -> Result<(), String> {
    for entry in &pack.upscalers {
        let bytes = read_file(&entry.file)?;
        if bytes.is_empty() {
            return Err(format!("超分模型文件 {} 为空", entry.file));
        }
        #[cfg(liberika_kernel)]
        ::liberika::renderer::validate_custom_upscaler_model(&entry.name, &bytes)
            .map_err(|error| format!("超分模型「{}」无效：{error}", entry.name))?;
    }
    for entry in &pack.filters {
        let bytes = read_file(&entry.file)?;
        if bytes.is_empty() {
            return Err(format!("滤镜着色器文件 {} 为空", entry.file));
        }
        #[cfg(liberika_kernel)]
        ::liberika::renderer::validate_post_process_shader(&entry.name, &bytes)
            .map_err(|error| format!("画面滤镜「{}」无效：{error}", entry.name))?;
    }
    Ok(())
}

/// Install a plugin folder containing `pack.json`.
#[allow(dead_code)]
pub fn import_folder(path: &Path) -> Result<Pack, String> {
    import_folder_with_check(path, None)
}

pub(super) fn import_folder_checked(
    path: &Path,
    installed_ids: &HashSet<String>,
    known_names: &HashMap<String, String>,
) -> Result<Pack, String> {
    let check = InstallDependCheck {
        installed_ids,
        known_names,
    };
    import_folder_with_check(path, Some(&check))
}

fn import_folder_with_check(
    path: &Path,
    depend_check: Option<&InstallDependCheck<'_>>,
) -> Result<Pack, String> {
    let declared: Value = serde_json::from_slice(
        &std::fs::read(path.join("pack.json")).map_err(|_| "文件夹里没有 pack.json".to_string())?,
    )
    .map_err(|error| format!("pack.json：{error}"))?;
    let pack = Pack::from_pack(&declared)?;
    check_pack_depends(&pack, depend_check)?;
    let script = if pack.main.is_empty() {
        None
    } else {
        Some(
            std::fs::read(path.join(&pack.main))
                .map_err(|_| format!("文件夹里没有 {}", pack.main))?,
        )
    };
    let image = match &pack.image {
        Some(image) => {
            Some(std::fs::read(path.join(image)).map_err(|_| format!("文件夹里没有 {image}"))?)
        }
        None => None,
    };
    let readme = std::fs::read(path.join("README.md")).ok();
    let mut assets = Vec::new();
    for file in pack.shader_files() {
        let bytes = std::fs::read(path.join(&file)).map_err(|_| format!("文件夹里没有 {file}"))?;
        assets.push((file, bytes));
    }
    for file in pack.media_files() {
        if let Ok(bytes) = std::fs::read(path.join(&file)) {
            assets.push((file, bytes));
        }
    }
    validate_pack_shaders(&pack, |name| {
        assets
            .iter()
            .find(|(file, _)| file == name)
            .map(|(_, bytes)| bytes.clone())
            .ok_or_else(|| format!("文件夹里没有 {name}"))
    })?;
    place(
        &pack,
        script.as_deref(),
        image.as_deref(),
        readme.as_deref(),
        &assets,
    )
}

/// Install a package the user picked.
#[allow(dead_code)]
pub fn import_package(path: &Path) -> Result<Pack, String> {
    unpack(&std::fs::read(path).map_err(|error| format!("{}：{error}", path.display()))?)
}

pub(super) fn import_package_checked(
    path: &Path,
    installed_ids: &HashSet<String>,
    known_names: &HashMap<String, String>,
) -> Result<Pack, String> {
    let bytes = std::fs::read(path).map_err(|error| format!("{}：{error}", path.display()))?;
    let check = InstallDependCheck {
        installed_ids,
        known_names,
    };
    unpack_into_with_check(
        &folder().ok_or("没有可以安装插件的地方")?,
        &bytes,
        Some(&check),
    )
}

/// Unpack a package into its plugin's folder, replacing what was there:
/// every file it holds, under the id its `pack.json` declares, once its
/// script (or picture shaders) are valid and no name leads out of the folder.
pub fn unpack(package: &[u8]) -> Result<Pack, String> {
    unpack_into_with_check(&folder().ok_or("没有可以安装插件的地方")?, package, None)
}

#[cfg(test)]
fn unpack_into(root: &Path, package: &[u8]) -> Result<Pack, String> {
    unpack_into_with_check(root, package, None)
}

fn unpack_into_with_check(
    root: &Path,
    package: &[u8],
    depend_check: Option<&InstallDependCheck<'_>>,
) -> Result<Pack, String> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(package))
        .map_err(|_| "这不是 Erika 插件包".to_string())?;
    let declared: Value = serde_json::from_slice(&read_entry(&mut archive, "pack.json")?)
        .map_err(|error| format!("pack.json：{error}"))?;
    let pack = Pack::from_pack(&declared)?;
    check_pack_depends(&pack, depend_check)?;
    if !pack.main.is_empty() && archive.index_for_name(&pack.main).is_none() {
        return Err(format!("插件包里没有 {}", pack.main));
    }
    if pack.main.is_empty() && !pack.has_picture_shaders() {
        return Err("插件包缺少入口脚本或着色器声明".into());
    }
    validate_pack_shaders(&pack, |name| read_entry(&mut archive, name))?;
    let staging = root.join(format!(".{}.new", pack.id));
    let _ = std::fs::remove_dir_all(&staging);
    let mut total = 0u64;
    for index in 0..archive.len() {
        let mut file = archive.by_index(index).map_err(|error| error.to_string())?;
        let Some(name) = file.enclosed_name() else {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(format!("插件包里的 {} 不在插件的文件夹里", file.name()));
        };
        let target = staging.join(name);
        if file.is_dir() {
            std::fs::create_dir_all(&target).map_err(|error| error.to_string())?;
            continue;
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let mut out = std::fs::File::create(&target).map_err(|error| error.to_string())?;
        // What is written counts, whatever the archive says a file holds.
        total += std::io::copy(
            &mut std::io::Read::take(&mut file, PACKAGE_LIMIT - total + 1),
            &mut out,
        )
        .map_err(|error| error.to_string())?;
        if total > PACKAGE_LIMIT {
            let _ = std::fs::remove_dir_all(&staging);
            return Err("插件包太大".into());
        }
    }
    let target = root.join(&pack.id);
    let _ = std::fs::remove_dir_all(&target);
    std::fs::rename(&staging, &target).map_err(|error| error.to_string())?;
    Ok(pack)
}

/// Write the plugin's files into its folder, replacing what was there.
fn place(
    pack: &Pack,
    script: Option<&[u8]>,
    image: Option<&[u8]>,
    readme: Option<&[u8]>,
    assets: &[(String, Vec<u8>)],
) -> Result<Pack, String> {
    let root = folder().ok_or("没有可以安装插件的地方")?;
    place_into(&root, pack, script, image, readme, assets)
}

fn place_into(
    root: &Path,
    pack: &Pack,
    script: Option<&[u8]>,
    image: Option<&[u8]>,
    readme: Option<&[u8]>,
    assets: &[(String, Vec<u8>)],
) -> Result<Pack, String> {
    let staging = root.join(format!(".{}.new", pack.id));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging).map_err(|error| error.to_string())?;
    let write = |name: &str, bytes: &[u8]| {
        let path = staging.join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        std::fs::write(path, bytes).map_err(|error| error.to_string())
    };
    if let Some(bytes) = script
        && !pack.main.is_empty()
    {
        write(&pack.main, bytes)?;
    }
    if let (Some(name), Some(bytes)) = (&pack.image, image) {
        write(name, bytes)?;
    }
    if let Some(bytes) = readme {
        write("README.md", bytes)?;
    }
    for (name, bytes) in assets {
        write(name, bytes)?;
    }
    write(
        "pack.json",
        serde_json::to_string_pretty(&pack.to_value())
            .unwrap()
            .as_bytes(),
    )?;
    let target = root.join(&pack.id);
    let _ = std::fs::remove_dir_all(&target);
    std::fs::rename(&staging, &target).map_err(|error| error.to_string())?;
    Ok(pack.clone())
}

/// The plugins installed, each with its folder.
pub fn installed() -> Vec<(Pack, PathBuf)> {
    let Some(root) = folder() else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(&root) else {
        return Vec::new();
    };
    let mut found: Vec<(Pack, PathBuf)> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .filter(|path| {
            !path
                .file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with('.'))
        })
        .filter_map(|path| {
            let text = std::fs::read(path.join("pack.json")).ok()?;
            let pack = Pack::from_installed(&serde_json::from_slice(&text).ok()?).ok()?;
            Some((pack, path))
        })
        .collect();
    found.sort_by(|a, b| a.0.priority.cmp(&b.0.priority).then(a.0.id.cmp(&b.0.id)));
    found
}

pub fn remove(id: &str) {
    if let Some(root) = folder() {
        let _ = std::fs::remove_dir_all(root.join(id));
    }
}

/// Load a SHA-256-verified external JavaScript bundle declared in `pack.json`.
///
/// Always checks the SHA-256 digest of any cached file on disk before returning
/// it; if the cache is missing or tampered, fetches the bundle over HTTPS,
/// verifies its digest, and atomically writes the cache.
#[cfg(not(target_arch = "wasm32"))]
pub fn load_verified_external(plugin_folder: &Path, req: &PackRequire) -> Result<String, String> {
    let expected = req.sha256.trim().to_ascii_lowercase();
    let cache_dir = plugin_folder.join("requires");
    let cache_path = cache_dir.join(format!("{}.js", req.id));
    if let Ok(bytes) = std::fs::read(&cache_path) {
        let actual = format!("{:x}", Sha256::digest(&bytes));
        if actual == expected {
            return String::from_utf8(bytes)
                .map_err(|_| format!("外部脚本缓存「{}」不是有效的 UTF-8 文本", req.id));
        }
        let _ = std::fs::remove_file(&cache_path);
    }
    let bytes = external::fetch_verified_external(&req.url, &expected)?;
    if std::fs::create_dir_all(&cache_dir).is_ok() {
        let tmp = cache_dir.join(format!(".{}.js.tmp", req.id));
        if std::fs::write(&tmp, &bytes).is_ok() {
            let _ = std::fs::rename(&tmp, &cache_path);
            let _ = std::fs::remove_file(&tmp);
        }
    }
    String::from_utf8(bytes).map_err(|_| format!("外部脚本「{}」不是有效的 UTF-8 文本", req.id))
}

#[cfg(target_arch = "wasm32")]
pub fn load_verified_external(_plugin_folder: &Path, req: &PackRequire) -> Result<String, String> {
    Err(format!("当前平台不支持外部脚本「{}」的离线校验加载", req.id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_resolve_beside_their_index() {
        assert_eq!(
            beside("https://host/repo/plugins.json", "plugins/a/a.js"),
            "https://host/repo/plugins/a/a.js"
        );
        assert_eq!(beside("/local/plugins.json", "./b"), "/local/b");
        assert_eq!(
            beside(r"C:\Users\me\erika_plugins\plugins.json", "plugins/a"),
            r"C:\Users\me\erika_plugins/plugins/a"
        );
    }

    /// A package of `files`, by name and text.
    fn package(files: &[(&str, &str)]) -> Vec<u8> {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, text) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    const PACK: &str = r#"{"id": "test.pack", "name": "测试", "version": "1.0.0", "category": "tools", "main": "main.js"}"#;

    #[test]
    fn packages_unpack_into_the_plugins_folder() {
        let root = std::env::temp_dir().join(format!("erika-unpack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let pack = unpack_into(
            &root,
            &package(&[
                ("pack.json", PACK),
                ("main.js", "1;"),
                ("lib/util.js", "2;"),
            ]),
        )
        .unwrap();
        assert_eq!(pack.id, "test.pack");
        assert_eq!(
            std::fs::read_to_string(root.join("test.pack/main.js")).unwrap(),
            "1;"
        );
        assert_eq!(
            std::fs::read_to_string(root.join("test.pack/lib/util.js")).unwrap(),
            "2;"
        );
        // Installed again, it replaces what was there.
        unpack_into(&root, &package(&[("pack.json", PACK), ("main.js", "3;")])).unwrap();
        assert!(!root.join("test.pack/lib").exists());
        // A name that leads out of the folder, and a package without its
        // script, install nothing.
        let outside = package(&[
            ("pack.json", PACK),
            ("main.js", "1;"),
            ("../escape.js", "x"),
        ]);
        assert!(unpack_into(&root, &outside).is_err());
        assert!(!root.join("escape.js").exists());
        assert!(unpack_into(&root, &package(&[("pack.json", PACK)])).is_err());
        assert!(unpack_into(&root, b"not a zip").is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_debug_build_lists_the_local_plugins() {
        let root = std::env::temp_dir().join(format!("erika-local-plugins-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        // Each package the build carries declares the id it is listed by, and
        // every bundled picture shader unpacks and passes liberika validation.
        for (id, package) in local::LOCAL_PLUGINS {
            let mut archive = zip::ZipArchive::new(std::io::Cursor::new(*package)).unwrap();
            let declared: Value =
                serde_json::from_slice(&read_entry(&mut archive, "pack.json").unwrap()).unwrap();
            let parsed = Pack::from_pack(&declared).unwrap();
            assert_eq!(parsed.id, *id);
            if parsed.has_picture_shaders() {
                let unpacked = unpack_into(&root, package).unwrap_or_else(|err| {
                    panic!("bundled picture plugin {id} failed validation: {err}")
                });
                assert_eq!(unpacked.id, *id);
            }
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn shader_only_packages_validate_and_reject_broken_shaders() {
        let root = std::env::temp_dir().join(format!("erika-shader-pack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let pack_json = r#"{
            "id": "test.crt",
            "name": "CRT 滤镜",
            "version": "1.0.0",
            "category": "picture",
            "permissions": ["picture.filter"],
            "filters": [
                {"id": "lite", "name": "轻度", "group": "CRT 滤镜", "file": "shaders/lite.glsl"}
            ]
        }"#;
        let valid_shader =
            "//!HOOK MAIN\n//!BIND HOOKED\nvec4 hook() { return HOOKED_tex(HOOKED_pos); }\n";
        let pack = unpack_into(
            &root,
            &package(&[
                ("pack.json", pack_json),
                ("shaders/lite.glsl", valid_shader),
            ]),
        )
        .unwrap();
        assert_eq!(pack.id, "test.crt");
        assert!(pack.main.is_empty());
        assert_eq!(pack.filters.len(), 1);
        assert!(root.join("test.crt/shaders/lite.glsl").is_file());

        // Broken shader fails validation and installs nothing.
        let broken = unpack_into(
            &root,
            &package(&[
                ("pack.json", pack_json),
                (
                    "shaders/lite.glsl",
                    "//!HOOK MAIN\nvec4 hook() { broken syntax",
                ),
            ]),
        );
        assert!(broken.is_err());

        // Missing declared shader file also fails cleanly.
        let missing = unpack_into(&root, &package(&[("pack.json", pack_json)]));
        assert!(missing.is_err());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn raw_github_urls_convert_to_web_urls() {
        assert_eq!(
            github_url_for_raw(
                "https://raw.githubusercontent.com/AimesSoft/erika_plugins/refs/heads/main/plugins/erika.crt_filter",
                false
            ),
            Some("https://github.com/AimesSoft/erika_plugins/tree/main/plugins/erika.crt_filter".into())
        );
        assert_eq!(
            github_url_for_raw(
                "https://raw.githubusercontent.com/AimesSoft/erika_plugins/main/plugins/foo/main.js",
                true
            ),
            Some("https://github.com/AimesSoft/erika_plugins/blob/main/plugins/foo/main.js".into())
        );
    }

    #[test]
    fn cached_local_file_changes_url_when_file_bytes_change() {
        let root = std::env::temp_dir().join(format!("erika-local-icon-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let icon = root.join("icon.png");
        std::fs::write(&icon, b"v1-icon-bytes").unwrap();
        let first = cached_local_file(&icon).unwrap();
        std::fs::write(&icon, b"v2-icon-bytes-updated").unwrap();
        let second = cached_local_file(&icon).unwrap();
        assert_ne!(first, second);
        assert!(first.ends_with("icon.png"));
        assert!(second.ends_with("icon.png"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn official_index_derives_epk_paths_and_uses_inline_icons() {
        use aimes_plugin_mirror_client::{BootstrapFileEntry, sha256_hex};

        let index_bytes = br#"{
            "version": 1,
            "plugins": [
                {
                    "id": "demo.a",
                    "name": "Demo A",
                    "version": "1.0.0",
                    "category": "tools",
                    "icon": "icon.svg",
                    "main": "main.js",
                    "path": "plugins/demo.a"
                },
                {
                    "id": "demo.b",
                    "name": "Demo B",
                    "version": "1.0.0",
                    "category": "tools",
                    "icon": "icon.svg",
                    "main": "main.js",
                    "path": "plugins/demo.b"
                }
            ]
        }"#;

        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"/>"#;
        let mut files_map = BTreeMap::new();
        files_map.insert(
            "dist/demo.a.epk".to_string(),
            BootstrapFileEntry {
                size: 128,
                sha256: "a".repeat(64),
            },
        );
        files_map.insert(
            "plugins/demo.a/icon.svg".to_string(),
            BootstrapFileEntry {
                size: svg.len() as u64,
                sha256: sha256_hex(svg),
            },
        );
        let trusted = TrustedFileHashes::from_map(files_map);

        let mut inline_icons = BTreeMap::new();
        inline_icons.insert(
            "demo.a".to_string(),
            DecodedIcon {
                path: "plugins/demo.a/icon.svg".to_string(),
                mime: "image/svg+xml".to_string(),
                bytes: svg.to_vec(),
            },
        );

        let mut inline_hits = Vec::new();
        let mut remote_hits = Vec::new();
        let listings = parse_index_listings(
            ERIKA_INDEX,
            index_bytes,
            true,
            &inline_icons,
            &trusted,
            |addr, _| {
                inline_hits.push(addr.to_string());
                Some(format!("file:///inline/{}", inline_hits.len()))
            },
            |addr| {
                remote_hits.push(addr.to_string());
                None
            },
        )
        .unwrap();

        assert_eq!(listings.len(), 2);
        // `demo.a` has `dist/demo.a.epk` in trusted files -> derived `.epk` URL;
        // `demo.b` is absent from trusted files -> skips `.epk` directly to folder.
        assert_eq!(
            listings[0].package.as_deref(),
            Some("https://raw.githubusercontent.com/AimesSoft/erika_plugins/refs/heads/main/dist/demo.a.epk")
        );
        assert_eq!(listings[1].package, None);

        // `demo.a` icon came from inline cache (no remote fetch); `demo.b` fell through to remote cache.
        assert_eq!(inline_hits.len(), 1);
        assert!(inline_hits[0].ends_with("/plugins/demo.a/icon.svg"));
        assert_eq!(listings[0].image.as_deref(), Some("file:///inline/1"));
        assert_eq!(remote_hits.len(), 1);
        assert!(remote_hits[0].ends_with("/plugins/demo.b/icon.svg"));

        // Without bootstrap hashes on official index, both default to trying `dist/<id>.epk`.
        let fallback_listings = parse_index_listings(
            ERIKA_INDEX,
            index_bytes,
            true,
            &BTreeMap::new(),
            &TrustedFileHashes::new(),
            |_, _| None,
            |_| None,
        )
        .unwrap();
        assert_eq!(
            fallback_listings[0].package.as_deref(),
            Some("https://raw.githubusercontent.com/AimesSoft/erika_plugins/refs/heads/main/dist/demo.a.epk")
        );
        assert_eq!(
            fallback_listings[1].package.as_deref(),
            Some("https://raw.githubusercontent.com/AimesSoft/erika_plugins/refs/heads/main/dist/demo.b.epk")
        );

        // Third-party index: explicit safe `package` is honored, traversal is rejected, absent stays None.
        let third_party = br#"{
            "plugins": [
                {
                    "id": "third.a",
                    "name": "Third A",
                    "version": "1.0.0",
                    "category": "tools",
                    "main": "main.js",
                    "path": "plugins/third.a",
                    "package": "dist/third.a.epk"
                },
                {
                    "id": "third.bad",
                    "name": "Third Bad",
                    "version": "1.0.0",
                    "category": "tools",
                    "main": "main.js",
                    "path": "plugins/third.bad",
                    "package": "../../evil.epk"
                },
                {
                    "id": "third.folder",
                    "name": "Third Folder",
                    "version": "1.0.0",
                    "category": "tools",
                    "main": "main.js",
                    "path": "plugins/third.folder"
                }
            ]
        }"#;
        let third_listings = parse_index_listings(
            "https://example.com/store/plugins.json",
            third_party,
            false,
            &BTreeMap::new(),
            &TrustedFileHashes::new(),
            |_, _| None,
            |_| None,
        )
        .unwrap();
        assert_eq!(
            third_listings[0].package.as_deref(),
            Some("https://example.com/store/dist/third.a.epk")
        );
        assert_eq!(third_listings[1].package, None);
        assert_eq!(third_listings[2].package, None);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn spawn_mock_http_server(
        routes: Vec<(String, u16, &'static str, Vec<u8>)>,
    ) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::sync::{Arc, Mutex};

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let seen = Arc::new(Mutex::new(Vec::<String>::new()));
        let seen_clone = Arc::clone(&seen);
        let max_requests = routes.len().max(1) + 8;

        std::thread::spawn(move || {
            for stream in listener.incoming().take(max_requests) {
                let Ok(mut stream) = stream else {
                    break;
                };
                let mut buf = [0u8; 4096];
                let Ok(n) = stream.read(&mut buf) else {
                    continue;
                };
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or("/")
                    .to_string();
                seen_clone.lock().unwrap().push(path.clone());

                let matched = routes.iter().find(|(p, _, _, _)| *p == path);
                let (status, content_type, body): (u16, &str, &[u8]) = match matched {
                    Some((_, s, ct, b)) => (*s, ct, b.as_slice()),
                    None => (404, "text/plain", b"not found"),
                };
                let reason = match status {
                    200 => "OK",
                    404 => "Not Found",
                    _ => "Error",
                };
                let header = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(body);
                let _ = stream.flush();
            }
        });

        (format!("http://{addr}"), seen)
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn install_prefers_epk_falls_back_on_404_and_rejects_tampered_packages() {
        use aimes_plugin_mirror_client::sha256_hex;

        let root = std::env::temp_dir().join(format!("erika-epk-install-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();

        let valid_epk = package(&[
            ("pack.json", PACK),
            ("main.js", "// from epk"),
            ("extra/data.txt", "ok"),
        ]);
        let valid_sha = sha256_hex(&valid_epk);

        let wrong_id_pack = r#"{"id": "other.pack", "name": "测试", "version": "1.0.0", "category": "tools", "main": "main.js"}"#;
        let wrong_id_epk = package(&[("pack.json", wrong_id_pack), ("main.js", "1;")]);

        let wrong_ver_pack = r#"{"id": "test.pack", "name": "测试", "version": "9.9.9", "category": "tools", "main": "main.js"}"#;
        let wrong_ver_epk = package(&[("pack.json", wrong_ver_pack), ("main.js", "1;")]);

        let (base, seen) = spawn_mock_http_server(vec![
            (
                "/dist/test.pack.epk".into(),
                200,
                "application/octet-stream",
                valid_epk,
            ),
            (
                "/dist/wrong_id.epk".into(),
                200,
                "application/octet-stream",
                wrong_id_epk,
            ),
            (
                "/dist/wrong_ver.epk".into(),
                200,
                "application/octet-stream",
                wrong_ver_epk,
            ),
            (
                "/dist/html.epk".into(),
                200,
                "text/html",
                b"<!doctype html><html>error</html>".to_vec(),
            ),
            (
                "/plugins/test.pack/pack.json".into(),
                200,
                "application/json",
                PACK.as_bytes().to_vec(),
            ),
            (
                "/plugins/test.pack/main.js".into(),
                200,
                "application/javascript",
                b"// from folder".to_vec(),
            ),
        ]);

        let pack = Pack::from_pack(&serde_json::from_str(PACK).unwrap()).unwrap();

        // 1. Prefers `.epk` with valid SHA-256 and never downloads folder files.
        let listing_epk = Listing {
            pack: pack.clone(),
            files: Files::Folder(format!("{base}/plugins/test.pack")),
            package: Some(format!("{base}/dist/test.pack.epk")),
            package_sha256: Some(valid_sha),
            image: None,
            media: Vec::new(),
            plugin_depends: Vec::new(),
        };
        let installed = install_into(&root, &listing_epk).unwrap();
        assert_eq!(installed.id, "test.pack");
        assert_eq!(
            std::fs::read_to_string(root.join("test.pack/main.js")).unwrap(),
            "// from epk"
        );
        assert_eq!(
            std::fs::read_to_string(root.join("test.pack/extra/data.txt")).unwrap(),
            "ok"
        );
        assert!(
            !seen
                .lock()
                .unwrap()
                .iter()
                .any(|p| p.starts_with("/plugins/test.pack/"))
        );

        // 2. HTTP 404 on `.epk` smoothly falls back to `Files::Folder`.
        let listing_404 = Listing {
            pack: pack.clone(),
            files: Files::Folder(format!("{base}/plugins/test.pack")),
            package: Some(format!("{base}/dist/missing.epk")),
            package_sha256: None,
            image: None,
            media: Vec::new(),
            plugin_depends: Vec::new(),
        };
        let installed = install_into(&root, &listing_404).unwrap();
        assert_eq!(installed.id, "test.pack");
        assert_eq!(
            std::fs::read_to_string(root.join("test.pack/main.js")).unwrap(),
            "// from folder"
        );

        // Reset installed dir before security rejection checks.
        let _ = std::fs::remove_dir_all(root.join("test.pack"));

        // 3. SHA-256 mismatch MUST fail hard and NOT fall back to folder.
        let listing_bad_sha = Listing {
            pack: pack.clone(),
            files: Files::Folder(format!("{base}/plugins/test.pack")),
            package: Some(format!("{base}/dist/test.pack.epk")),
            package_sha256: Some("0".repeat(64)),
            image: None,
            media: Vec::new(),
            plugin_depends: Vec::new(),
        };
        assert!(install_into(&root, &listing_bad_sha).is_err());
        assert!(!root.join("test.pack").exists());

        // 4. HTML error response on `.epk` MUST fail hard and NOT fall back.
        let listing_html = Listing {
            pack: pack.clone(),
            files: Files::Folder(format!("{base}/plugins/test.pack")),
            package: Some(format!("{base}/dist/html.epk")),
            package_sha256: None,
            image: None,
            media: Vec::new(),
            plugin_depends: Vec::new(),
        };
        assert!(install_into(&root, &listing_html).is_err());
        assert!(!root.join("test.pack").exists());

        // 5. Mismatched `pack.json` id MUST fail hard and NOT fall back.
        let listing_wrong_id = Listing {
            pack: pack.clone(),
            files: Files::Folder(format!("{base}/plugins/test.pack")),
            package: Some(format!("{base}/dist/wrong_id.epk")),
            package_sha256: None,
            image: None,
            media: Vec::new(),
            plugin_depends: Vec::new(),
        };
        let err = install_into(&root, &listing_wrong_id).unwrap_err();
        assert!(err.contains("id 不匹配"), "{err}");
        assert!(!root.join("test.pack").exists());
        assert!(!root.join("other.pack").exists());

        // 6. Mismatched `pack.json` version MUST fail hard and NOT fall back.
        let listing_wrong_ver = Listing {
            pack,
            files: Files::Folder(format!("{base}/plugins/test.pack")),
            package: Some(format!("{base}/dist/wrong_ver.epk")),
            package_sha256: None,
            image: None,
            media: Vec::new(),
            plugin_depends: Vec::new(),
        };
        let err = install_into(&root, &listing_wrong_ver).unwrap_err();
        assert!(err.contains("版本不匹配"), "{err}");
        assert!(!root.join("test.pack").exists());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn index_listings_carry_plugin_depends() {
        let index_bytes = br#"{
            "plugins": [
                {
                    "id": "demo.child",
                    "name": "Child Plugin",
                    "version": "1.0.0",
                    "category": "appearance",
                    "main": "main.js",
                    "path": "plugins/demo.child",
                    "pluginDepends": ["erika.progress_strip"]
                }
            ]
        }"#;
        let listings = parse_index_listings(
            "https://example.com/plugins.json",
            index_bytes,
            false,
            &BTreeMap::new(),
            &TrustedFileHashes::new(),
            |_, _| None,
            |_| None,
        )
        .unwrap();
        assert_eq!(listings.len(), 1);
        assert_eq!(listings[0].plugin_depends, vec!["erika.progress_strip"]);
        assert_eq!(
            listings[0].pack.plugin_depends,
            vec!["erika.progress_strip"]
        );
    }
}
