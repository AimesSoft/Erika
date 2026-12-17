//! The market: the plugins its indexes list, and fetching one into the
//! plugins folder. NipaPlay's market lists single scripts; Erika's lists
//! folders of `pack.json`, the script and `icon.png`. Until Erika's market
//! is published its index answers nothing, and only NipaPlay's shows; a
//! debug build lists the local `erika_plugins` folder's plugins first
//! (`build.rs`).
//!
//! A plugin handed around on its own is a package, `.epk`: a zip archive of
//! its folder, `pack.json` at its root. Installed, it is that folder again.

use super::pack::{Pack, PackMedia};
use serde_json::Value;
#[cfg(not(target_arch = "wasm32"))]
use sha2::{Digest, Sha256};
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

/// NipaPlay's market.
pub const NIPAPLAY_INDEX: &str =
    "https://raw.githubusercontent.com/AimesSoft/Nipaplay-plugins/refs/heads/main/plugins.json";
/// Erika's own market, once it is published.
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
    /// Its icon, where the market keeps it.
    pub image: Option<String>,
    /// Declared gallery screenshots / GIFs (`pack.json` `media`).
    pub media: Vec<PackMedia>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Files {
    /// A NipaPlay script.
    Script(String),
    /// An Erika folder: its address, holding `pack.json`.
    Folder(String),
    /// A package of the local `erika_plugins` folder this build carries.
    Local(&'static [u8]),
}

/// The indexes to read.
pub fn indexes() -> Vec<String> {
    let mut indexes = vec![ERIKA_INDEX.to_string(), NIPAPLAY_INDEX.to_string()];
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

/// The permissions a NipaPlay script declares, read from its text: its
/// index does not list them, and the market tags plugins by them.
pub fn declared_permissions(script: &str) -> Vec<String> {
    let Some(start) = script.find("permissions") else {
        return Vec::new();
    };
    let rest = &script[start..];
    let (Some(open), Some(close)) = (rest.find('['), rest.find(']')) else {
        return Vec::new();
    };
    if close < open {
        return Vec::new();
    }
    rest[open + 1..close]
        .split(',')
        .map(|item| {
            item.trim()
                .trim_matches(|c| c == '\'' || c == '"' || c == '`')
        })
        .filter(|item| !item.is_empty())
        .map(String::from)
        .collect()
}

/// The plugins one index lists.
pub fn read_index(address: &str) -> Result<Vec<Listing>, String> {
    let bytes = resource(address, Resource::Index)?;
    let index: Value =
        serde_json::from_slice(&bytes).map_err(|error| format!("{address}：{error}"))?;
    let entries = index
        .get("plugins")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{address} 里没有 plugins"))?;
    let mut listings = Vec::new();
    for entry in entries {
        // NipaPlay lists a script by `file`; Erika a folder by `path`.
        if let Some(file) = entry.get("file").and_then(Value::as_str) {
            let Ok(mut pack) = Pack::from_manifest(entry) else {
                continue;
            };
            let script = beside(address, file);
            if let Ok(text) = resource(&script, Resource::Script)
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
            {
                pack = Pack::from_manifest(&serde_json::json!({
                    "id": pack.id, "name": pack.name, "version": pack.version,
                    "description": pack.description, "author": pack.author,
                    "github": pack.github, "permissions": declared_permissions(&text),
                }))
                .unwrap_or(pack);
            }
            if pack.github.trim().is_empty() {
                if let Some(url) = github_url_for_raw(&script, true) {
                    pack.github = url;
                }
            }
            listings.push(Listing {
                pack,
                files: Files::Script(script),
                image: None,
                media: Vec::new(),
            });
        } else if let Some(path) = entry.get("path").and_then(Value::as_str) {
            let Ok(mut pack) = Pack::from_pack(entry) else {
                continue;
            };
            let folder = beside(address, path.trim_end_matches('/'));
            if pack.github.trim().is_empty() {
                if let Some(url) = github_url_for_raw(&folder, false) {
                    pack.github = url;
                }
            }
            let image = pack.image.as_ref().map(|image| {
                let address = format!("{folder}/{image}");
                cached_image(&address).unwrap_or(address)
            });
            let media = pack.media.clone();
            listings.push(Listing {
                pack,
                files: Files::Folder(folder),
                image,
                media,
            });
        }
    }
    Ok(listings)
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
            Some(Listing {
                pack,
                files: Files::Local(package),
                image,
                media,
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

/// Fetch `listing` and install it, in place of an installed version.
pub fn install(listing: &Listing) -> Result<Pack, String> {
    match &listing.files {
        Files::Script(address) => {
            let script = resource(address, Resource::Script)?;
            let readme = readme(&beside(address, "README.md")).ok();
            install_script(&listing.pack, &script, readme.as_deref())
        }
        Files::Local(package) => unpack(package),
        Files::Folder(address) => {
            let pack_json = resource(&format!("{address}/pack.json"), Resource::Pack)?;
            let declared: Value = serde_json::from_slice(&pack_json)
                .map_err(|error| format!("pack.json：{error}"))?;
            let pack = Pack::from_pack(&declared)?;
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
            place(
                &pack,
                script.as_deref(),
                image.as_deref(),
                readme.as_deref(),
                &assets,
            )
        }
    }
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

/// Install a NipaPlay script under the declaration it was listed with,
/// which its own `pluginManifest` replaces when it loads, with the README
/// beside it.
pub fn install_script(pack: &Pack, script: &[u8], readme: Option<&[u8]>) -> Result<Pack, String> {
    let mut pack = pack.clone();
    pack.main = "main.js".into();
    place(&pack, Some(script), None, readme, &[])
}

/// Install a plugin the user picked: a folder with `pack.json`, or a
/// NipaPlay script whose declaration `declared` read from it.
pub fn import_folder(path: &Path) -> Result<Pack, String> {
    let declared: Value = serde_json::from_slice(
        &std::fs::read(path.join("pack.json")).map_err(|_| "文件夹里没有 pack.json".to_string())?,
    )
    .map_err(|error| format!("pack.json：{error}"))?;
    let pack = Pack::from_pack(&declared)?;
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
pub fn import_package(path: &Path) -> Result<Pack, String> {
    unpack(&std::fs::read(path).map_err(|error| format!("{}：{error}", path.display()))?)
}

/// Unpack a package into its plugin's folder, replacing what was there:
/// every file it holds, under the id its `pack.json` declares, once its
/// script (or picture shaders) are valid and no name leads out of the folder.
pub fn unpack(package: &[u8]) -> Result<Pack, String> {
    unpack_into(&folder().ok_or("没有可以安装插件的地方")?, package)
}

fn unpack_into(root: &Path, package: &[u8]) -> Result<Pack, String> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(package))
        .map_err(|_| "这不是 Erika 插件包".to_string())?;
    let declared: Value = serde_json::from_slice(&read_entry(&mut archive, "pack.json")?)
        .map_err(|error| format!("pack.json：{error}"))?;
    let pack = Pack::from_pack(&declared)?;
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
    fn scripts_declare_their_permissions() {
        let script = "const pluginManifest = {\n  id: 'x',\n  permissions: ['danmaku.modify', \"ui.dialog\"],\n};";
        assert_eq!(
            declared_permissions(script),
            vec!["danmaku.modify", "ui.dialog"]
        );
        assert!(declared_permissions("const a = 1;").is_empty());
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
                "https://raw.githubusercontent.com/AimesSoft/Nipaplay-plugins/main/plugins/foo/bar.js",
                true
            ),
            Some("https://github.com/AimesSoft/Nipaplay-plugins/blob/main/plugins/foo/bar.js".into())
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
}
