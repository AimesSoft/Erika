//! The librqbit session, as NipaPlay keeps it: one per process on its own
//! Tokio runtime, created once (making it again can race the old DHT
//! socket for its saved port), the default folder only a fallback since
//! every task names its own.

use crate::{
    AddOutcome, Preview, Result, Task, TaskFile, TaskState, folder_name, is_magnet, is_torrent_url,
};
use librqbit::ByteBufT;
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, Api, ListOnlyResponse, Magnet, Session,
    SessionOptions, SessionPersistenceConfig,
};
use std::collections::HashSet;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::runtime::{Builder, Runtime};

/// Fallback open public trackers merged into non-private torrents by librqbit,
/// covering both UDP and HTTP so bare magnet links, sparse older anime swarms,
/// and UDP-restricted networks can still discover peers without relying solely
/// on DHT.
const DEFAULT_TRACKERS: &[&str] = &[
    "udp://tracker.opentrackr.org:1337/announce",
    "udp://open.stealth.si:80/announce",
    "udp://tracker.torrent.eu.org:451/announce",
    "udp://exodus.desync.com:6969/announce",
    "udp://open.demonii.com:1337/announce",
    "udp://tracker.dler.org:6969/announce",
    "udp://tracker.filemail.com:6969/announce",
    "http://tracker.opentrackr.org:1337/announce",
    "http://nyaa.tracker.wf:7777/announce",
    "http://t.nyaatracker.com/announce",
    "http://tracker.mywaifu.best:6969/announce",
    "http://tracker.dler.org:6969/announce",
    "http://tracker.qu.ax:6969/announce",
    "http://tracker.renfei.net:8080/announce",
];

/// Dynamic TCP port range for incoming peer connections (avoids 6881..6889
/// which some ISPs and older trackers throttle or reject).
const DEFAULT_LISTEN_PORT_RANGE: std::ops::Range<u16> = 4240..4340;

/// Maximum time to wait for interactive torrent preview metadata lookup.
const PREVIEW_TIMEOUT: Duration = Duration::from_secs(30);

/// Maximum time to wait for metadata lookup when adding a magnet/URL directly.
const ADD_METADATA_TIMEOUT: Duration = Duration::from_secs(120);

fn default_trackers() -> HashSet<url::Url> {
    DEFAULT_TRACKERS
        .iter()
        .filter_map(|raw| url::Url::parse(raw).ok())
        .collect()
}

pub(crate) struct Engine {
    pub(crate) runtime: Runtime,
    api: Mutex<Option<Api>>,
    session: Mutex<Option<Arc<Session>>>,
}

static ENGINE: OnceLock<Engine> = OnceLock::new();
static DOWNLOAD_LIMIT_BPS: AtomicU32 = AtomicU32::new(0);

fn current_download_limit() -> Option<NonZeroU32> {
    NonZeroU32::new(DOWNLOAD_LIMIT_BPS.load(Ordering::Relaxed))
}

/// Set the session-wide maximum download speed in bytes per second (`None` or
/// `Some(0)` removes the limit). Applies immediately when the torrent session
/// is already running, and is picked up on startup otherwise.
pub fn set_download_limit(bps: Option<u32>) {
    let raw = bps.unwrap_or(0);
    DOWNLOAD_LIMIT_BPS.store(raw, Ordering::Relaxed);
    if let Ok(session) = session() {
        session.ratelimits.set_download_bps(NonZeroU32::new(raw));
    }
}

/// The currently configured maximum download speed in bytes per second, if any.
pub fn download_limit() -> Option<u32> {
    current_download_limit().map(NonZeroU32::get)
}

/// The hex info hash of task `id`, if it exists in the running session.
pub fn task_info_hash(id: usize) -> Option<String> {
    let session = session().ok()?;
    session.get(id.into()).map(|handle| handle.info_hash().as_string())
}

pub(crate) fn engine() -> &'static Engine {
    ENGINE.get_or_init(|| Engine {
        runtime: Builder::new_multi_thread()
            .worker_threads(2)
            .max_blocking_threads(4)
            .thread_keep_alive(std::time::Duration::from_secs(5))
            .thread_stack_size(512 * 1024)
            .enable_all()
            .thread_name("erika-torrent")
            .build()
            .expect("the torrent runtime starts"),
        api: Mutex::new(None),
        session: Mutex::new(None),
    })
}

/// Whether the torrent session has been started in this process.
pub fn is_started() -> bool {
    ENGINE
        .get()
        .and_then(|engine| engine.api.lock().ok().map(|api| api.is_some()))
        .unwrap_or(false)
}

/// Whether `session` holds persisted tasks from an earlier run.
pub fn has_persisted_tasks(session: &Path) -> bool {
    match persisted_torrents(session) {
        Some(torrents) => !torrents.is_empty(),
        None => true,
    }
}

/// Summary of persisted torrents in `session.json`: `(info_hash, is_paused)`.
/// Returns `Some(vec)` when `session.json` is absent (empty) or valid JSON, or
/// `None` if an existing file could not be read/parsed.
pub fn persisted_torrents(session: &Path) -> Option<Vec<(String, bool)>> {
    let path = session.join("session.json");
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Some(Vec::new()),
        Err(_) => return None,
    };
    let value = serde_json::from_slice::<serde_json::Value>(&bytes).ok()?;
    let torrents = value.get("torrents")?.as_object()?;
    let mut out = Vec::with_capacity(torrents.len());
    for entry in torrents.values() {
        let info_hash = entry.get("info_hash")?.as_str()?.to_string();
        let is_paused = entry
            .get("is_paused")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        out.push((info_hash, is_paused));
    }
    Some(out)
}

pub(crate) fn api() -> Result<Api> {
    ENGINE
        .get()
        .ok_or_else(|| "downloads have not started".to_string())?
        .api
        .lock()
        .map_err(|_| "torrent API lock poisoned".to_string())?
        .clone()
        .ok_or_else(|| "downloads have not started".to_string())
}

fn session() -> Result<Arc<Session>> {
    ENGINE
        .get()
        .ok_or_else(|| "downloads have not started".to_string())?
        .session
        .lock()
        .map_err(|_| "torrent session lock poisoned".to_string())?
        .clone()
        .ok_or_else(|| "downloads have not started".to_string())
}

fn session_options(
    session: &Path,
    listen_port_range: Option<std::ops::Range<u16>>,
    enable_upnp_port_forwarding: bool,
) -> SessionOptions {
    SessionOptions {
        fastresume: true,
        persistence: Some(SessionPersistenceConfig::Json {
            folder: Some(session.to_path_buf()),
        }),
        disable_dht_persistence: cfg!(target_os = "android"),
        // librqbit keeps the DHT, with its port, in one file for
        // every program using it; another one running (NipaPlay)
        // holds that port and this session could not start. This
        // session's DHT lives with its tasks.
        dht_config: Some(librqbit::dht::PersistentDhtConfig {
            config_filename: Some(session.join("dht.json")),
            ..Default::default()
        }),
        listen_port_range,
        enable_upnp_port_forwarding,
        trackers: default_trackers(),
        ratelimits: librqbit::limits::LimitsConfig {
            download_bps: current_download_limit(),
            upload_bps: None,
        },
        ..Default::default()
    }
}

/// Start the session, its tasks kept in `session` and resumed; `folder`
/// is where a task without a folder of its own would go. Starting again is
/// nothing.
pub fn start(session: &Path, folder: &Path) -> Result<()> {
    let engine = engine();
    let mut api = engine
        .api
        .lock()
        .map_err(|_| "torrent API lock poisoned".to_string())?;
    if api.is_some() {
        return Ok(());
    }
    std::fs::create_dir_all(folder)
        .map_err(|error| format!("create {}: {error}", folder.display()))?;
    std::fs::create_dir_all(session)
        .map_err(|error| format!("create {}: {error}", session.display()))?;
    let started = engine.runtime.block_on(async {
        let with_listener = session_options(session, Some(DEFAULT_LISTEN_PORT_RANGE), true);
        match Session::new_with_opts(folder.to_path_buf(), with_listener).await {
            Ok(started) => Ok(started),
            Err(error) if format!("{error:#}").contains("error listening on TCP") => {
                // Incoming TCP listener binding happens before DHT and persistence
                // init in librqbit, so falling back here is clean and keeps
                // downloads operational in sandboxed or port-exhausted environments.
                eprintln!(
                    "erika-torrent: incoming TCP listener unavailable ({error:#}); falling back to outbound-only mode"
                );
                let outbound_only = session_options(session, None, false);
                Session::new_with_opts(folder.to_path_buf(), outbound_only)
                    .await
                    .map_err(|fallback_error| {
                        format!("start the torrent session: {fallback_error:#}")
                    })
            }
            Err(error) => Err(format!("start the torrent session: {error:#}")),
        }
    })?;
    *api = Some(Api::new(Arc::clone(&started), None));
    *engine
        .session
        .lock()
        .map_err(|_| "torrent session lock poisoned".to_string())? = Some(started);
    Ok(())
}

/// Read a torrent without adding it: librqbit's `list_only`, with an optional
/// timeout so unreachable magnet links never hang a thread indefinitely.
fn list_only(add: AddTorrent<'static>, timeout: Option<Duration>) -> Result<ListOnlyResponse> {
    let session = session()?;
    engine().runtime.block_on(async {
        let fut = session.add_torrent(
            add,
            Some(AddTorrentOptions {
                list_only: true,
                overwrite: true,
                ..Default::default()
            }),
        );
        let outcome = match timeout {
            Some(limit) => tokio::time::timeout(limit, fut).await.map_err(|_| {
                format!(
                    "timed out reading torrent metadata after {}s",
                    limit.as_secs()
                )
            })?,
            None => fut.await,
        };
        match outcome {
            Ok(AddTorrentResponse::ListOnly(response)) => Ok(response),
            Ok(_) => Err("the torrent was added instead of read".to_string()),
            Err(error) => Err(format!("read the torrent: {error:#}")),
        }
    })
}

fn preview(
    metadata: ListOnlyResponse,
    trackers: Vec<String>,
    fallback: Option<String>,
) -> Result<Preview> {
    let mut files = Vec::new();
    let mut total = 0u64;
    let details = metadata
        .info
        .iter_file_details()
        .map_err(|error| format!("list the torrent's files: {error:#}"))?;
    let mut largest: Option<(u64, String)> = None;
    for (index, file) in details.enumerate() {
        total = total.saturating_add(file.len);
        let path = file
            .filename
            .to_string()
            .unwrap_or_else(|_| format!("file-{}", index + 1));
        let stem = Path::new(&path)
            .file_stem()
            .and_then(|stem| stem.to_str())
            .map(str::to_string);
        if let Some(stem) = stem.as_deref().and_then(folder_name)
            && largest
                .as_ref()
                .is_none_or(|(length, _)| file.len > *length)
        {
            largest = Some((file.len, stem));
        }
        files.push(TaskFile {
            index,
            path,
            length: file.len,
        });
    }
    let name = metadata
        .info
        .name
        .as_ref()
        .map(|name| String::from_utf8_lossy(name.as_slice()).trim().to_string())
        .filter(|name| !name.is_empty());
    // NipaPlay's choice: the torrent's name, else its largest file's.
    let folder = name
        .as_deref()
        .and_then(folder_name)
        .or(largest.map(|(_, name)| name))
        .or(fallback)
        .unwrap_or_else(|| "torrent".into());
    Ok(Preview {
        name: name.unwrap_or_else(|| folder.clone()),
        folder_name: folder,
        total,
        files,
        torrent: metadata.torrent_bytes.to_vec(),
        peers: metadata.seen_peers.clone(),
        trackers,
    })
}

/// Read the torrent of a magnet link or HTTP(S) `.torrent` URL with a bounded timeout.
fn read_link_with_timeout(link: &str, timeout: Duration) -> Result<Preview> {
    let link = link.trim();
    if is_magnet(link) {
        let magnet =
            Magnet::parse(link).map_err(|error| format!("not a magnet link: {error:#}"))?;
        let fallback = magnet
            .name
            .as_deref()
            .and_then(folder_name)
            .or_else(|| magnet.as_id20().map(|id| id.as_string()));
        let metadata = list_only(AddTorrent::from_url(link.to_string()), Some(timeout))?;
        return preview(metadata, magnet.trackers.clone(), fallback);
    }
    if is_torrent_url(link) {
        let fallback = url::Url::parse(link).ok().and_then(|parsed| {
            parsed
                .path_segments()
                .and_then(|mut segments| segments.next_back())
                .and_then(folder_name)
        });
        let metadata = list_only(AddTorrent::from_url(link.to_string()), Some(timeout))?;
        return preview(metadata, Vec::new(), fallback);
    }
    Err("unsupported link: expected a magnet:? or http(s):// torrent URL".to_string())
}

/// Read the torrent of a magnet link or HTTP(S) `.torrent` URL for preview.
pub fn preview_link(link: &str) -> Result<Preview> {
    read_link_with_timeout(link, PREVIEW_TIMEOUT)
}

/// Read a .torrent file.
pub fn preview_file(path: &Path) -> Result<Preview> {
    let add = engine()
        .runtime
        .block_on(async { AddTorrent::from_local_filename(&path.to_string_lossy()) })
        .map_err(|error| format!("read {}: {error:#}", path.display()))?;
    let fallback = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .and_then(folder_name);
    preview(list_only(add, None)?, Vec::new(), fallback)
}

fn existing_task_by_hash(session: &Session, info_hash: librqbit::dht::Id20) -> Option<AddOutcome> {
    let handle = session.get(librqbit::api::TorrentIdOrHash::Hash(info_hash))?;
    Some(AddOutcome::AlreadyExists {
        id: handle.id(),
        finished: handle.stats().finished,
    })
}

/// Resolve and add a magnet link or HTTP(S) `.torrent` URL into `folder`.
pub fn add_link(link: &str, folder: &Path, own_folder: bool) -> Result<AddOutcome> {
    add_link_paused(link, folder, own_folder, false)
}

/// Resolve and add a magnet link or HTTP(S) `.torrent` URL into `folder`,
/// optionally starting in the paused state (e.g. for scheduled downloads).
pub fn add_link_paused(
    link: &str,
    folder: &Path,
    own_folder: bool,
    paused: bool,
) -> Result<AddOutcome> {
    let trimmed = link.trim();
    if is_magnet(trimmed) {
        let magnet =
            Magnet::parse(trimmed).map_err(|error| format!("not a magnet link: {error:#}"))?;
        if let Some(info_hash) = magnet.as_id20() {
            let session = session()?;
            if let Some(existing) = existing_task_by_hash(&session, info_hash) {
                return Ok(existing);
            }
        }
    }
    let preview = read_link_with_timeout(trimmed, ADD_METADATA_TIMEOUT)?;
    add_paused(&preview, folder, own_folder, paused)
}

/// Download what `preview` read into `folder`, or into a folder of its own
/// there. Returns whether a new task was created or an existing one matched.
pub fn add(preview: &Preview, folder: &Path, own_folder: bool) -> Result<AddOutcome> {
    add_paused(preview, folder, own_folder, false)
}

/// Download what `preview` read into `folder`, optionally starting in the
/// paused state (e.g. for scheduled downloads).
pub fn add_paused(
    preview: &Preview,
    folder: &Path,
    own_folder: bool,
    paused: bool,
) -> Result<AddOutcome> {
    let session = session()?;
    let output = if own_folder {
        folder.join(&preview.folder_name)
    } else {
        folder.to_path_buf()
    };
    let options = AddTorrentOptions {
        paused,
        overwrite: true,
        output_folder: Some(output.to_string_lossy().into_owned()),
        initial_peers: (!preview.peers.is_empty()).then(|| preview.peers.clone()),
        trackers: (!preview.trackers.is_empty()).then(|| preview.trackers.clone()),
        ..Default::default()
    };
    let torrent = preview.torrent.clone();
    let response = engine()
        .runtime
        .block_on(async {
            session
                .add_torrent(AddTorrent::from_bytes(torrent), Some(options))
                .await
        })
        .map_err(|error| format!("add the torrent: {error:#}"))?;
    match response {
        AddTorrentResponse::Added(id, _) => Ok(AddOutcome::Added(id)),
        AddTorrentResponse::AlreadyManaged(id, handle) => Ok(AddOutcome::AlreadyExists {
            id,
            finished: handle.stats().finished,
        }),
        AddTorrentResponse::ListOnly(_) => Err("librqbit answered no task".to_string()),
    }
}

/// The tasks, in the order they were added.
pub fn tasks() -> Vec<Task> {
    let Ok(api) = api() else {
        return Vec::new();
    };
    let list = api.api_torrent_list_ext(librqbit::api::ApiTorrentListOpts { with_stats: true });
    let mut tasks: Vec<Task> = list
        .torrents
        .into_iter()
        .map(|torrent| {
            let stats = torrent.stats;
            let error = stats
                .as_ref()
                .and_then(|stats| stats.error.as_deref())
                .filter(|error| !error.is_empty())
                .map(str::to_string);
            let state = match stats.as_ref().map(|stats| stats.state) {
                Some(librqbit::TorrentStatsState::Live) => TaskState::Live,
                Some(librqbit::TorrentStatsState::Paused) => TaskState::Paused,
                Some(librqbit::TorrentStatsState::Error) => TaskState::Error,
                _ if error.is_some() => TaskState::Error,
                _ => TaskState::Initializing,
            };
            let (progress, total, uploaded, fetched, finished, down, up) = match stats {
                Some(stats) => {
                    let (fetched, down, up) = stats.live.map_or((0, 0.0, 0.0), |live| {
                        (
                            live.snapshot.fetched_bytes,
                            live.download_speed.mbps,
                            live.upload_speed.mbps,
                        )
                    });
                    (
                        stats.progress_bytes,
                        stats.total_bytes,
                        stats.uploaded_bytes,
                        fetched,
                        stats.finished,
                        down,
                        up,
                    )
                }
                None => (0, 0, 0, 0, false, 0.0, 0.0),
            };
            Task {
                id: torrent.id.unwrap_or(0),
                info_hash: torrent.info_hash,
                name: torrent.name.unwrap_or_default(),
                folder: PathBuf::from(torrent.output_folder),
                state,
                progress,
                total,
                uploaded,
                fetched,
                finished,
                down,
                up,
                error,
            }
        })
        .collect();
    tasks.sort_by_key(|task| task.id);
    tasks
}

/// The files of task `id`.
pub fn files(id: usize) -> Vec<TaskFile> {
    let Ok(details) = api().and_then(|api| {
        api.api_torrent_details(id.into())
            .map_err(|error| format!("{error:#}"))
    }) else {
        return Vec::new();
    };
    details
        .files
        .unwrap_or_default()
        .into_iter()
        .enumerate()
        .filter(|(_, file)| file.included)
        .map(|(index, file)| TaskFile {
            index,
            path: if file.components.is_empty() {
                file.name
            } else {
                file.components.join("/")
            },
            length: file.length,
        })
        .collect()
}

pub fn pause(id: usize) -> Result<()> {
    let api = api()?;
    engine()
        .runtime
        .block_on(async { api.api_torrent_action_pause(id.into()).await })
        .map(|_| ())
        .map_err(|error| format!("pause: {error:#}"))
}

pub fn resume(id: usize) -> Result<()> {
    let api = api()?;
    engine()
        .runtime
        .block_on(async { api.api_torrent_action_start(id.into()).await })
        .map(|_| ())
        .map_err(|error| format!("resume: {error:#}"))
}

/// Remove task `id`, keeping what it downloaded.
pub fn forget(id: usize) -> Result<()> {
    let api = api()?;
    engine()
        .runtime
        .block_on(async { api.api_torrent_action_forget(id.into()).await })
        .map(|_| ())
        .map_err(|error| format!("remove: {error:#}"))
}

/// Remove task `id` and the files it downloaded.
pub fn delete(id: usize) -> Result<()> {
    let api = api()?;
    engine()
        .runtime
        .block_on(async { api.api_torrent_action_delete(id.into()).await })
        .map(|_| ())
        .map_err(|error| format!("delete: {error:#}"))
}

/// An address the player can read file `file` of task `id` from while it
/// downloads; `name` ends the address so players see the extension.
pub fn stream_url(id: usize, file: usize, name: &str) -> Result<String> {
    api()?;
    let port = crate::stream::serve()?;
    let name: String = name
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (byte as char).to_string()
            }
            byte => format!("%{byte:02X}"),
        })
        .collect();
    Ok(format!(
        "http://127.0.0.1:{port}/torrent/{id}/stream/{file}/{name}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_trackers_parse_cleanly() {
        let trackers = default_trackers();
        assert_eq!(trackers.len(), DEFAULT_TRACKERS.len());
        assert!(trackers.iter().any(|u| u.scheme() == "udp"));
        assert!(
            trackers
                .iter()
                .any(|u| u.scheme() == "http" || u.scheme() == "https")
        );
        assert!(
            !DEFAULT_TRACKERS
                .iter()
                .any(|raw| raw.contains("tamersunion.org") || raw.contains("open.acgnxtracker.com"))
        );
        assert!(DEFAULT_TRACKERS.contains(&"http://nyaa.tracker.wf:7777/announce"));
        assert!(DEFAULT_TRACKERS.contains(&"http://tracker.opentrackr.org:1337/announce"));
        assert!(DEFAULT_TRACKERS.contains(&"http://tracker.mywaifu.best:6969/announce"));
        assert!(DEFAULT_TRACKERS.contains(&"udp://exodus.desync.com:6969/announce"));
    }
}
