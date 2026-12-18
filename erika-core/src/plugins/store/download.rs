//! Public market resources only. A mirror is a transport candidate, never
//! the resource's identity or the base of its relative links.
use super::{Pack, PackageFetchError, Resource};
use aimes_plugin_mirror_client::{
    AppMirrorSpec, DecodedIcon, IndexFetchResult, StoreOrigin, TrustedFileHashes, UreqMirrorClient,
    decode_inline_icons, is_allowed_http_url, is_html_content_type, looks_like_html, sha256_hex,
    validate_zip_package_bytes, verify_sha256,
};
use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{OnceLock, RwLock};
use std::time::Duration;
use url::Url;

const LIMIT: u64 = 8 << 20;
const IMAGE_LIMIT: u64 = 16 << 20;
const PUBLIC_PROXY_HOSTS: [&str; 3] = ["gh-proxy.com", "ghfast.top", "ghproxy.net"];

pub(super) struct FetchedIndex {
    pub bytes: Vec<u8>,
    pub inline_icons: BTreeMap<String, DecodedIcon>,
    pub trusted_files: TrustedFileHashes,
    pub is_official: bool,
}

pub(super) fn mirror_spec() -> AppMirrorSpec {
    AppMirrorSpec::erika()
}

fn desktop_origins() -> Vec<StoreOrigin> {
    mirror_spec().default_desktop_origins()
}

fn mirror_client() -> &'static UreqMirrorClient {
    static CLIENT: OnceLock<UreqMirrorClient> = OnceLock::new();
    CLIENT.get_or_init(|| UreqMirrorClient::new(mirror_spec()))
}

fn trusted_files_store() -> &'static RwLock<TrustedFileHashes> {
    static STORE: OnceLock<RwLock<TrustedFileHashes>> = OnceLock::new();
    STORE.get_or_init(|| RwLock::new(TrustedFileHashes::new()))
}

pub(super) fn trusted_files_snapshot() -> TrustedFileHashes {
    trusted_files_store()
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

pub(super) fn set_trusted_files(files: TrustedFileHashes) {
    *trusted_files_store()
        .write()
        .unwrap_or_else(|e| e.into_inner()) = files;
}

/// If `address` is a clean, public URL belonging to Erika's official plugin
/// repository (`AimesSoft/erika_plugins` or its configured mirrors), return
/// its normalized repository-relative path (e.g. `plugins.json`,
/// `dist/foo.epk`, `plugins/foo/icon.png`).
///
/// Rejects query strings, fragments, credentials, explicit ports, percent-
/// encoded segments, backslashes, empty/dot path segments, public proxy
/// wrappers, and non-allowlisted plaintext HTTP URLs.
pub(super) fn official_rel_path(address: &str) -> Option<String> {
    if address.contains(['%', '\\', '?', '#']) {
        return None;
    }
    let url = Url::parse(address).ok()?;
    if !matches!(url.scheme(), "https" | "http")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return None;
    }
    let after_scheme = address.split_once("://")?.1;
    let authority = after_scheme.split_once('/').map_or(after_scheme, |(a, _)| a);
    // Reject explicit default ports like `:443` or `:80` that `Url::parse` normalizes away.
    if authority.contains(':') {
        return None;
    }
    let host = url.host_str()?;
    if PUBLIC_PROXY_HOSTS
        .iter()
        .any(|proxy| host.eq_ignore_ascii_case(proxy))
    {
        return None;
    }
    let raw_path = after_scheme.split_once('/').map_or("", |(_, p)| p);
    if raw_path.is_empty()
        || raw_path
            .split('/')
            .any(|seg| matches!(seg, "." | ".." | ""))
    {
        return None;
    }

    let spec = mirror_spec();
    if url.scheme() == "http" && !is_allowed_http_url(address, &spec.allowed_http_prefixes()) {
        return None;
    }
    spec.resolve_relative_path(address)
}

pub(super) fn eligible(address: &str) -> bool {
    official_rel_path(address).is_some()
}

pub(super) fn is_official_index(address: &str) -> bool {
    matches!(
        official_rel_path(address).as_deref(),
        Some("plugins.json" | "v1/bootstrap.json")
    )
}

fn limit_for(resource: Resource) -> u64 {
    match resource {
        Resource::Image => IMAGE_LIMIT,
        _ => LIMIT,
    }
}

pub(super) fn http_agent(https_only: bool) -> &'static ureq::Agent {
    static HTTPS_AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    static HTTP_AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    let slot = if https_only {
        &HTTPS_AGENT
    } else {
        &HTTP_AGENT
    };
    slot.get_or_init(|| {
        // No business cookies or authentication headers. Defaults retain system
        // proxy discovery; redirects carry no application credentials.
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(20)))
            .https_only(https_only)
            .build()
            .into()
    })
}

fn fetch_once(address: &str, limit: u64) -> Result<Vec<u8>, String> {
    let agent = http_agent(address.starts_with("https://"));
    let mut response = agent.get(address).call().map_err(|e| e.to_string())?;
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok());
    if is_html_content_type(content_type) {
        return Err("服务器返回了 HTML 页面而不是资源".into());
    }
    response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|e| e.to_string())
}

/// Fetch a store index. Official `AimesSoft/erika_plugins` indexes go through
/// `UreqMirrorClient::fetch_index` (CN HTTP mirror -> JP HTTPS mirror ->
/// jsDelivr -> GitHub Raw -> public ghproxy) with Ed25519 verification,
/// `bootstrap.json` inline icon extraction, and `TrustedFileHashes` caching.
pub(super) fn read_index(address: &str) -> Result<FetchedIndex, String> {
    if is_official_index(address) {
        let origins = desktop_origins();
        let loaded = match mirror_client().fetch_index(&origins, None) {
            Ok(IndexFetchResult::Loaded(loaded)) => loaded,
            Ok(IndexFetchResult::NotModified { .. }) => {
                return Err(format!(
                    "{}读取失败（服务器未返回索引内容）",
                    Resource::Index.label()
                ));
            }
            Err(err) => {
                return Err(format!("{}读取失败（{err}）", Resource::Index.label()));
            }
        };

        let bytes = loaded.index_json.into_bytes();
        validate(Resource::Index, &bytes)
            .map_err(|err| format!("{}读取失败（{err}）", Resource::Index.label()))?;

        if loaded.from_bootstrap {
            set_trusted_files(loaded.files.clone());
            let inline_icons = decode_inline_icons(&loaded.icons, IMAGE_LIMIT as usize);
            return Ok(FetchedIndex {
                bytes,
                inline_icons,
                trusted_files: loaded.files,
                is_official: true,
            });
        }

        // Plain `plugins.json` fallback without signed bootstrap hashes: clear
        // any older trusted hash table so subsequent asset fetches safely use
        // HTTPS-only origins.
        set_trusted_files(TrustedFileHashes::new());
        return Ok(FetchedIndex {
            bytes,
            inline_icons: BTreeMap::new(),
            trusted_files: TrustedFileHashes::new(),
            is_official: true,
        });
    }

    let bytes = read(address, Resource::Index)?;
    Ok(FetchedIndex {
        bytes,
        inline_icons: BTreeMap::new(),
        trusted_files: TrustedFileHashes::new(),
        is_official: false,
    })
}

pub(super) fn read(address: &str, resource: Resource) -> Result<Vec<u8>, String> {
    let limit = limit_for(resource);
    if let Some(rel_path) = official_rel_path(address) {
        let trusted = trusted_files_snapshot();
        let origins = desktop_origins();
        let bytes = mirror_client()
            .fetch_asset(&origins, &rel_path, Some(&trusted), None, limit as usize)
            .map_err(|err| format!("{}读取失败（{err}）", resource.label()))?;
        validate(resource, &bytes)
            .map_err(|err| format!("{}读取失败（{err}）", resource.label()))?;
        return Ok(bytes);
    }

    let bytes = if address.starts_with("https://") || address.starts_with("http://") {
        fetch_once(address, limit)
    } else {
        super::get(address)
    }
    .map_err(|err| format!("{}读取失败（{err}）", resource.label()))?;

    if bytes.len() as u64 > limit {
        return Err(format!(
            "{}读取失败（文件超过 {} MiB）",
            resource.label(),
            limit >> 20
        ));
    }
    validate(resource, &bytes).map_err(|err| format!("{}读取失败（{err}）", resource.label()))?;
    Ok(bytes)
}

fn is_package_not_found_error(err: &str) -> bool {
    // Never mask integrity, HTML injection, or size-limit failures as 404.
    if err.contains("SHA-256")
        || err.contains("rejected HTML")
        || err.contains("exceeds")
        || err.contains("PK magic")
    {
        return false;
    }
    err.contains("unexpected HTTP status 404")
}

fn fetch_direct_package(
    address: &str,
    expected_sha256: Option<&str>,
    limit: u64,
) -> Result<Vec<u8>, PackageFetchError> {
    let agent = http_agent(address.starts_with("https://"));
    let response = agent
        .get(address)
        .config()
        .http_status_as_error(false)
        .build()
        .call()
        .map_err(|e| PackageFetchError::Hard(format!("插件包下载失败：{e}")))?;

    let status = response.status().as_u16();
    if status == 404 {
        return Err(PackageFetchError::NotFound(format!(
            "{address}：HTTP 404"
        )));
    }
    if !(200..300).contains(&status) {
        return Err(PackageFetchError::Hard(format!(
            "插件包下载失败：HTTP {status}"
        )));
    }

    if let Some(len_str) = response
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        && let Ok(declared_len) = len_str.trim().parse::<u64>()
        && declared_len > limit
    {
        return Err(PackageFetchError::Hard(format!(
            "插件包超过 {} MiB",
            limit >> 20
        )));
    }

    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok());
    if is_html_content_type(content_type) {
        return Err(PackageFetchError::Hard(
            "服务器返回了 HTML 页面而不是插件包".into(),
        ));
    }

    let reader = response.into_body().into_reader();
    let mut limited = reader.take(limit.saturating_add(1));
    let mut bytes = Vec::new();
    limited
        .read_to_end(&mut bytes)
        .map_err(|e| PackageFetchError::Hard(format!("读取插件包失败：{e}")))?;
    if bytes.len() as u64 > limit {
        return Err(PackageFetchError::Hard(format!(
            "插件包超过 {} MiB",
            limit >> 20
        )));
    }

    validate_zip_package_bytes(&bytes, expected_sha256)
        .map_err(|e| PackageFetchError::Hard(format!("插件包校验失败：{e}")))?;
    Ok(bytes)
}

fn read_local_package(
    address: &str,
    expected_sha256: Option<&str>,
    limit: u64,
) -> Result<Vec<u8>, PackageFetchError> {
    let path = bern::files::file_path(address).unwrap_or_else(|| PathBuf::from(address));
    let bytes = std::fs::read(&path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            PackageFetchError::NotFound(format!("{}：{error}", path.display()))
        } else {
            PackageFetchError::Hard(format!("{}：{error}", path.display()))
        }
    })?;
    if bytes.len() as u64 > limit {
        return Err(PackageFetchError::Hard(format!(
            "插件包超过 {} MiB",
            limit >> 20
        )));
    }
    validate_zip_package_bytes(&bytes, expected_sha256)
        .map_err(|e| PackageFetchError::Hard(format!("插件包校验失败：{e}")))?;
    Ok(bytes)
}

/// Download and validate a `.epk` plugin package.
///
/// Official repository URLs go through `UreqMirrorClient::fetch_asset` with
/// signed `TrustedFileHashes` SHA-256 verification and `validate_zip_package_bytes`.
/// Returns `PackageFetchError::NotFound` ONLY when the package file does not exist
/// (HTTP 404 / local NotFound) so callers can fall back to `Files::Folder`; any
/// SHA-256 mismatch, corrupt archive, or HTML response returns `PackageFetchError::Hard`.
pub(super) fn read_package(
    address: &str,
    explicit_sha256: Option<&str>,
) -> Result<Vec<u8>, PackageFetchError> {
    let explicit_sha = explicit_sha256.map(str::trim).filter(|s| !s.is_empty());
    let limit = super::PACKAGE_LIMIT;

    if let Some(rel_path) = official_rel_path(address) {
        let trusted = trusted_files_snapshot();
        let expected_sha = explicit_sha.or_else(|| trusted.lookup_sha256(&rel_path));
        let origins = desktop_origins();
        return match mirror_client().fetch_asset(
            &origins,
            &rel_path,
            Some(&trusted),
            explicit_sha,
            limit as usize,
        ) {
            Ok(bytes) => {
                validate_zip_package_bytes(&bytes, expected_sha)
                    .map_err(|e| PackageFetchError::Hard(format!("插件包校验失败：{e}")))?;
                Ok(bytes)
            }
            Err(err) => {
                if is_package_not_found_error(&err) {
                    Err(PackageFetchError::NotFound(err))
                } else {
                    Err(PackageFetchError::Hard(format!("插件包下载失败（{err}）")))
                }
            }
        };
    }

    if address.starts_with("https://") || address.starts_with("http://") {
        fetch_direct_package(address, explicit_sha, limit)
    } else {
        read_local_package(address, explicit_sha, limit)
    }
}

fn text(bytes: &[u8]) -> Result<&str, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "不是 UTF-8 文本".to_string())?;
    let start = text
        .trim_start_matches('\u{feff}')
        .trim_start()
        .to_ascii_lowercase();
    if start.starts_with("<!doctype html") || start.starts_with("<html") || looks_like_html(bytes) {
        return Err("服务器返回了 HTML 页面而不是资源".into());
    }
    Ok(text)
}

fn validate(resource: Resource, bytes: &[u8]) -> Result<(), String> {
    match resource {
        Resource::Index => {
            let value: serde_json::Value =
                serde_json::from_slice(bytes).map_err(|_| "插件索引不是有效 JSON".to_string())?;
            if !value
                .get("plugins")
                .is_some_and(serde_json::Value::is_array)
            {
                return Err("插件索引里没有 plugins 数组".into());
            }
        }
        Resource::Pack => {
            let value =
                serde_json::from_slice(bytes).map_err(|_| "pack.json 不是有效 JSON".to_string())?;
            Pack::from_pack(&value)?;
        }
        Resource::Script => {
            if text(bytes)?.trim().is_empty() {
                return Err("插件脚本为空".into());
            }
        }
        Resource::Readme => {
            // Markdown READMEs may contain inline HTML tags such as `<div>`,
            // so only reject full HTML error documents at the start.
            let body = std::str::from_utf8(bytes).map_err(|_| "不是 UTF-8 文本".to_string())?;
            let start = body
                .trim_start_matches('\u{feff}')
                .trim_start()
                .to_ascii_lowercase();
            if start.starts_with("<!doctype html") || start.starts_with("<html") {
                return Err("服务器返回了 HTML 页面而不是资源".into());
            }
        }
        Resource::Image => {
            image_format(bytes)?;
        }
    }
    Ok(())
}

fn image_format(bytes: &[u8]) -> Result<&'static str, String> {
    if let Ok(text) = std::str::from_utf8(bytes) {
        if let Ok(doc) = roxmltree::Document::parse(text) {
            let root = doc.root_element();
            if root.tag_name().name() == "svg"
                && root.tag_name().namespace() == Some("http://www.w3.org/2000/svg")
            {
                return Ok("svg");
            }
        }
    }
    let mut reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|_| "图片格式无效".to_string())?;
    let format = reader.format().ok_or_else(|| "图片格式无效".to_string())?;
    let extension = match format {
        image::ImageFormat::Png => "png",
        image::ImageFormat::Jpeg => "jpg",
        image::ImageFormat::WebP => "webp",
        image::ImageFormat::Gif => "gif",
        image::ImageFormat::Bmp => "bmp",
        image::ImageFormat::Ico => "ico",
        _ => return Err("图片格式无效".into()),
    };
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    reader.limits(limits);
    let (width, height) = reader
        .into_dimensions()
        .map_err(|_| "图片内容无效".to_string())?;
    if width == 0 || height == 0 || width > 8192 || height > 8192 {
        return Err("图片内容无效".into());
    }
    Ok(extension)
}

fn write_validated_image_cache(root: &Path, address: &str, bytes: &[u8]) -> Option<PathBuf> {
    if bytes.len() as u64 > IMAGE_LIMIT {
        return None;
    }
    let extension = image_format(bytes).ok()?;
    let key = sha256_hex(address.as_bytes());
    let digest = sha256_hex(bytes);
    std::fs::create_dir_all(root).ok()?;
    let path = root.join(format!("{key}-{digest}.{extension}"));
    if path.is_file() {
        if std::fs::metadata(&path).ok()?.len() <= IMAGE_LIMIT
            && std::fs::read(&path).ok().as_deref() == Some(bytes)
        {
            return Some(path);
        }
        // A damaged cache entry must not shadow freshly validated bytes.
        std::fs::remove_file(&path).ok()?;
    }
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let tmp = root.join(format!(
        ".{}-{}.tmp",
        std::process::id(),
        SERIAL.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::write(&tmp, bytes).ok()?;
    if std::fs::rename(&tmp, &path).is_err() {
        let _ = std::fs::remove_file(&tmp);
        if !path.is_file() {
            return None;
        }
    }
    Some(path)
}

fn find_cached_image_by_hash(root: &Path, address: &str, expected_sha256: &str) -> Option<PathBuf> {
    let expected = expected_sha256.trim().to_ascii_lowercase();
    if expected.len() != 64 {
        return None;
    }
    let key = sha256_hex(address.as_bytes());
    let prefix = format!("{key}-{expected}.");
    std::fs::read_dir(root)
        .ok()?
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(&prefix))
        .filter_map(|entry| {
            let path = entry.path();
            let metadata = entry.metadata().ok()?;
            if !metadata.is_file() || metadata.len() > IMAGE_LIMIT {
                return None;
            }
            let bytes = std::fs::read(&path).ok()?;
            if bytes.len() as u64 > IMAGE_LIMIT {
                return None;
            }
            verify_sha256(&bytes, &expected).ok()?;
            image_format(&bytes).ok()?;
            Some(path)
        })
        .next()
}

/// Write an inline icon decoded from `bootstrap.json` directly into the
/// `plugin-market/` local cache so opening the store avoids dozens of icon HTTP
/// requests.
pub(super) fn cache_inline_icon(address: &str, bytes: &[u8]) -> Option<String> {
    let root = bern::storage::cache_dir()?.join("plugin-market");
    write_validated_image_cache(&root, address, bytes)
        .map(|path| bern::media::MediaSource::file(path).url)
}

/// Run from the market/README worker, never the UI thread. Only approved
/// remote pictures are localized; other images keep their normal loader.
pub(super) fn cached_image(address: &str) -> Option<String> {
    if !eligible(address) {
        return None;
    }
    let root = bern::storage::cache_dir()?.join("plugin-market");
    if let Some(rel_path) = official_rel_path(address) {
        let trusted = trusted_files_snapshot();
        if let Some(expected_sha) = trusted.lookup_sha256(&rel_path)
            && let Some(hit) = find_cached_image_by_hash(&root, address, expected_sha)
        {
            return Some(bern::media::MediaSource::file(hit).url);
        }
    }
    cache_image_with(&root, address, |url| read(url, Resource::Image))
        .map(|path| bern::media::MediaSource::file(path).url)
}

fn cache_image_with(
    root: &Path,
    address: &str,
    fetch: impl FnOnce(&str) -> Result<Vec<u8>, String>,
) -> Option<PathBuf> {
    let key = sha256_hex(address.as_bytes());
    let bytes = match fetch(address) {
        Ok(bytes) => bytes,
        Err(_) => {
            // A validated older copy remains useful during an outage.
            return std::fs::read_dir(root)
                .ok()?
                .filter_map(Result::ok)
                .filter(|entry| {
                    entry
                        .file_name()
                        .to_string_lossy()
                        .starts_with(&format!("{key}-"))
                })
                .filter_map(|entry| {
                    let path = entry.path();
                    let metadata = entry.metadata().ok()?;
                    if !metadata.is_file() || metadata.len() > IMAGE_LIMIT {
                        return None;
                    }
                    let bytes = std::fs::read(&path).ok()?;
                    if bytes.len() as u64 > IMAGE_LIMIT {
                        return None;
                    }
                    image_format(&bytes).ok()?;
                    Some(path)
                })
                .next();
        }
    };
    write_validated_image_cache(root, address, &bytes)
}

#[cfg(test)]
mod tests;
