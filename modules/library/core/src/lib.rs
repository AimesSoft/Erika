//! The media library: the shows the user has files of, and the folders it
//! scans for them. A folder is scanned as it is added, at every start and
//! when asked; the videos dandanplay recognizes join the wall, the others
//! wait among the videos not matched until the user matches them, one at a
//! time or a folder at a time. Scanning and asking dandanplay run on other
//! threads; the engine alone writes the database.

mod catalog_api;
mod catalog_view;
mod dirty;
mod matching;
mod names;
mod remote;
mod scan;
mod shared;
#[cfg(test)]
mod tests;

use bern::{CommandError, media::MediaSource, query::Answer};
use erika_library_protocol::library::{
    self, FileNote, LibraryCrumb, LibraryDir, LibraryFile, LibraryFilter, LibraryFilterChip,
    LibraryFolder, LibraryLetter, LibraryListing, LibraryNotice, LibraryPoster, LibrarySort,
    LibrarySourceRow, SourceContent, SourceStatus, State, field_index,
};
use erika_store::{Entry, Source};
use matching::{Session, Video};
use scan::{Matched, Scanned};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// How many shows 「最近添加」 on the home page holds.
const RECENT: usize = 8;

/// What work on other threads came back with.
enum Done {
    SharedMount(
        Option<String>,
        u64,
        String,
        String,
        Result<Vec<shared::Video>, String>,
    ),
    SharedRefresh(i64, String, Result<Vec<shared::Video>, String>),
    /// A dandanplay client was read for mounting (or editing source
    /// `editing`) under a name at an address, or for refreshing a source.
    RemoteMount(
        Option<String>,
        u64,
        i64,
        String,
        String,
        Result<remote::Snapshot, String>,
    ),
    RemoteRefresh(i64, String, Result<remote::Snapshot, String>),
    #[cfg(not(target_arch = "wasm32"))]
    Scan(i64, ScanTicket, Scanned),
    #[cfg(not(target_arch = "wasm32"))]
    Match(i64, String, Matched),
    Picker(Option<String>, matching::Reply),
    Catalog(catalog_api::Reply),
    DanmakuBridge(
        erika_catalog::MediaId,
        Option<erika_dandanplay::catalog::DandanplayBridge>,
    ),
}

/// Per-session state and browsing/matching/dialog runtime isolated from the primary session.
struct SessionSlot {
    state: library::SessionState,
    at: Option<(i64, Vec<String>)>,
    session: Option<Session>,
    notice_at: Option<web_time::Instant>,
    shared_request: u64,
    remote_request: u64,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Debug, PartialEq, Eq)]
struct ScanTicket {
    owner: String,
    generation: i64,
}

#[cfg(not(target_arch = "wasm32"))]
struct MatchingRun {
    id: String,
    videos: std::collections::VecDeque<scan::Video>,
    kind: Option<erika_catalog::Kind>,
    done: usize,
    total: usize,
}

/// What a source is busy with, and how far it is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Busy {
    Scanning { done: usize, total: usize },
    Matching { done: usize, total: usize },
}

#[derive(Default)]
struct ListingCache {
    revision: i64,
    entries: HashMap<(i64, u8, u8), LibraryListing>,
}

const LISTING_CACHE_CAPACITY: usize = 2;
const SOURCES_ONLY_SETTING: &str = "library_sources_only";
const LAST_SOURCE_PATH_SETTING: &str = "library.sources.last_path";

fn filter_key(filter: &LibraryFilter) -> u8 {
    match filter {
        LibraryFilter::All => 0,
        LibraryFilter::Watching => 1,
        LibraryFilter::Unwatched => 2,
        LibraryFilter::Finished => 3,
    }
}

fn sort_key(sort: &LibrarySort) -> u8 {
    match sort {
        LibrarySort::Recent => 0,
        LibrarySort::Name => 1,
        LibrarySort::Rating => 2,
    }
}

pub struct LibraryEngine {
    state: State,
    dirty: dirty::DirtyTracker,
    quiet: bool,
    db: erika_store::Db,
    inbox: Arc<Mutex<Vec<Done>>>,
    busy: HashMap<i64, Busy>,
    #[cfg(not(target_arch = "wasm32"))]
    scans: HashMap<i64, ScanTicket>,
    #[cfg(not(target_arch = "wasm32"))]
    match_runs: HashMap<i64, MatchingRun>,
    metadata: erika_catalog::Client,
    /// Sources whose folder could not be read at the last scan.
    missing: HashSet<i64>,
    /// Sources whose scan the user started, mapped to the originating session (`None` = primary).
    announce: HashMap<i64, Option<String>>,
    /// Sources that received another scan request while already scanning or
    /// matching, so they run one follow-up scan as soon as the current pass ends.
    pending_rescan: HashSet<i64>,
    /// Sources whose previously `pending`/`failed` undecided files should be
    /// re-attempted on the next matching pass (explicit rescan, new download,
    /// sign-in, or content-type change).
    retry_sources: HashSet<i64>,
    /// Earliest Unix timestamp (`next_attempt`) when a source has a `retry`
    /// job due for automatic re-attempt (e.g. upgrading a fallback binding
    /// once TMDB recovers).
    next_retry_at: HashMap<i64, i64>,
    /// The folder being browsed: its source and the names leading to it.
    at: Option<(i64, Vec<String>)>,
    /// Whether a persisted source subpage has already been restored for this session.
    restored_source_path: bool,
    session: Option<Session>,
    /// Whether the full library wall, sources and file bindings have been loaded.
    full_loaded: bool,
    /// Whether the initial scan across sources has been kicked off (on first Library visit).
    initial_scan_started: bool,
    shared_request: u64,
    remote_request: u64,
    /// The file names of the videos shared devices serve, by address: their
    /// addresses name no file.
    contents: HashMap<i64, catalog_view::Content>,
    names: HashMap<String, String>,
    /// Relative paths inside host-backed folder sources (such as Android SAF
    /// `content:` trees) captured during scanning, keyed by entry URL.
    rel_paths: HashMap<String, String>,
    browse_sources: Option<catalog_view::SourceWalls>,
    poster_index: HashMap<String, usize>,
    listing_cache: Mutex<ListingCache>,
    notice_at: Option<web_time::Instant>,
    remote_sessions: BTreeMap<String, SessionSlot>,
    dirty_sessions: BTreeSet<String>,
    extra_dirty_fields: BTreeSet<usize>,
    active_session: Option<String>,
    remote_folders_stale: bool,
    /// Seasons/movies currently running a background TMDB → dandanplay bridge.
    danmaku_bridge_in_flight: HashSet<erika_catalog::MediaId>,
    /// Cached bridge results for the current session so subsequent episodes in
    /// the same season get `danmaku_binding` immediately with zero extra requests.
    danmaku_bridge_cache:
        HashMap<erika_catalog::MediaId, Option<erika_dandanplay::catalog::DandanplayBridge>>,
}

/// Run `work` on another thread, handing what it sends to the engine,
/// which is woken to take it in. The browser has no threads and tests want
/// the work done before they look: there it runs at once.
fn in_background(
    inbox: &Arc<Mutex<Vec<Done>>>,
    work: impl FnOnce(&(dyn Fn(Done) + Sync)) + Send + 'static,
) {
    let inbox = Arc::clone(inbox);
    let waker = bern::wake::waker();
    let run = move || {
        let send = |done: Done| {
            inbox
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(done);
            if let Some(waker) = &waker {
                waker.wake();
            }
        };
        work(&send);
    };
    if cfg!(any(target_arch = "wasm32", test)) {
        run();
    } else {
        std::thread::spawn(run);
    }
}

/// The letter a title files under: its first letter, or the first letter
/// of the pinyin of its first Chinese character; `#` for anything else.
fn initial(title: &str) -> String {
    use pinyin::ToPinyin;
    title
        .chars()
        .find_map(|c| {
            if c.is_ascii_alphabetic() {
                Some(c.to_ascii_uppercase().to_string())
            } else {
                c.to_pinyin()
                    .map(|pinyin| pinyin.first_letter().to_uppercase())
            }
        })
        .unwrap_or_else(|| "#".into())
}

use catalog_view::PosterMemo;

fn nothing() -> LibraryPoster {
    LibraryPoster {
        id: String::new(),
        title: String::new(),
        poster: MediaSource::new(""),
        initial: String::new(),
        episodes: 0,
        watched: 0,
        rating: 0.0,
        progress: 0.0,
        watching: false,
        movie: false,
    }
}

/// What a source holds, as the database writes it and back.
fn content_of(text: &str) -> SourceContent {
    match text {
        "series" => SourceContent::Series,
        "movie" => SourceContent::Movie,
        _ => SourceContent::Anime,
    }
}

fn content_text(content: &SourceContent) -> &'static str {
    match content {
        SourceContent::Anime => "anime",
        SourceContent::Series => "series",
        SourceContent::Movie => "movie",
    }
}

/// Whether a source is a device sharing its videos over the network, whose
/// videos are streamed rather than scanned.
fn network(kind: &str) -> bool {
    kind == shared::KIND || kind == remote::KIND
}

fn no_folder() -> LibraryFolder {
    LibraryFolder {
        source: 0,
        shared: false,
        dandanplay: false,
        content: SourceContent::Anime,
        title: String::new(),
        location: String::new(),
        crumbs: Vec::new(),
        dirs: Vec::new(),
        files: Vec::new(),
        can_batch: false,
        empty: true,
        missing: false,
    }
}

/// Whether a previously saved recognition job ran without a dandanplay
/// account token, so signing in later should automatically retry it.
#[cfg(not(target_arch = "wasm32"))]
fn job_missed_sign_in(payload: &str) -> bool {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(payload) else {
        return false;
    };
    value
        .pointer("/result/recognition_error")
        .and_then(|v| v.as_str())
        .is_some_and(|msg| msg.contains("登录"))
}

/// A local folder source on this device: either a filesystem path backed by a
/// `file:` URL or a host-backed folder URL (such as an Android SAF `content:`
/// tree URI).
#[derive(Clone, Debug, PartialEq, Eq)]
enum LocalRoot {
    Path(PathBuf),
    Url(String),
}

impl LocalRoot {
    fn url(&self) -> String {
        match self {
            Self::Path(path) => MediaSource::file(path).url,
            Self::Url(url) => url.clone(),
        }
    }

    fn display(&self) -> String {
        match self {
            Self::Path(path) => path.display().to_string(),
            Self::Url(url) => url.clone(),
        }
    }

    fn display_sub(&self, path: &[String]) -> String {
        match self {
            Self::Path(root) => path
                .iter()
                .fold(root.clone(), |at, name| at.join(name))
                .display()
                .to_string(),
            Self::Url(url) => {
                if path.is_empty() {
                    url.clone()
                } else {
                    format!("{}/{}", url.trim_end_matches('/'), path.join("/"))
                }
            }
        }
    }
}

/// Whether `url` is a folder source that can be listed/walked through
/// `bern::files` (desktop `file:` URLs and host-backed folder URLs such as
/// Android SAF `content:` tree URIs).
fn is_local_folder_url(url: &str) -> bool {
    if bern::files::file_path(url).is_some() {
        return true;
    }
    let Some((scheme, _)) = url.split_once(':') else {
        return false;
    };
    let scheme = scheme.to_ascii_lowercase();
    !scheme.is_empty() && !matches!(scheme.as_str(), "http" | "https")
}

fn decode_percent(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .and_then(|slice| std::str::from_utf8(slice).ok())
            .and_then(|slice| u8::from_str_radix(slice, 16).ok());
        match (bytes[i], hex) {
            (b'%', Some(byte)) => {
                out.push(byte);
                i += 3;
            }
            (byte, _) => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

/// Extracts a readable folder name from a host-backed folder URL when
/// `bern::files::name` returns `None`.
fn content_folder_name(url: &str) -> Option<String> {
    let base = url.split(['?', '#']).next().unwrap_or(url);
    if let Some((tree, _)) = tree_document_id(base) {
        let tail = tree.rsplit(['/', ':']).next().unwrap_or(&tree);
        if !tail.is_empty() {
            return Some(tail.to_string());
        }
    }
    let last = base.trim_end_matches('/').rsplit('/').next()?;
    let decoded = decode_percent(last)?;
    let tail = decoded.rsplit(['/', ':']).next().unwrap_or(&decoded);
    (!tail.is_empty()).then(|| tail.to_string())
}

/// Extracts `(tree_id, optional_document_id)` from an Android SAF URI.
fn tree_document_id(url: &str) -> Option<(String, Option<String>)> {
    let base = url.split(['?', '#']).next().unwrap_or(url);
    let (_, after_tree) = base.split_once("/tree/")?;
    if let Some((tree_id, doc_id)) = after_tree.split_once("/document/") {
        let tree = decode_percent(tree_id)?;
        let doc = decode_percent(doc_id.split('/').next().unwrap_or(doc_id))?;
        Some((tree, Some(doc)))
    } else {
        let tree = decode_percent(after_tree.trim_end_matches('/'))?;
        Some((tree, None))
    }
}

/// Extracts relative path segments from `root_url` to `url` for non-`file:`
/// folder sources (Android SAF tree/document URIs and hierarchical URLs).
fn url_parts(root_url: &str, url: &str) -> Option<Vec<String>> {
    if let (Some((root_tree, _)), Some((entry_tree, Some(entry_doc)))) =
        (tree_document_id(root_url), tree_document_id(url))
        && root_tree == entry_tree
    {
        let root_prefix = root_tree.trim_end_matches('/');
        let relative = entry_doc.strip_prefix(root_prefix).and_then(|rest| {
            rest.strip_prefix('/')
                .or_else(|| root_prefix.ends_with(':').then_some(rest))
        });
        if let Some(rel) = relative {
            let segments: Vec<String> = rel
                .split('/')
                .filter(|seg| !seg.is_empty())
                .map(str::to_owned)
                .collect();
            if !segments.is_empty() {
                return Some(segments);
            }
        }
    }
    let root_base = root_url
        .split(['?', '#'])
        .next()
        .unwrap_or(root_url)
        .trim_end_matches('/');
    let entry_base = url.split(['?', '#']).next().unwrap_or(url);
    if let Some(rest) = entry_base
        .strip_prefix(root_base)
        .and_then(|rest| rest.strip_prefix('/'))
    {
        let segments: Vec<String> = rest
            .split('/')
            .filter(|seg| !seg.is_empty())
            .filter_map(decode_percent)
            .collect();
        if !segments.is_empty() {
            return Some(segments);
        }
    }
    None
}

/// The folder a source is, on this device.
fn root_of(source: &Source) -> Option<LocalRoot> {
    if network(&source.kind) {
        return None;
    }
    if let Some(path) = bern::files::file_path(&source.location) {
        Some(LocalRoot::Path(path))
    } else if is_local_folder_url(&source.location) {
        Some(LocalRoot::Url(source.location.clone()))
    } else {
        None
    }
}

/// The names leading from `root` to the video at `url`, its own last.
fn parts(root: &Path, url: &str) -> Option<Vec<String>> {
    let path = bern::files::file_path(url)?;
    let rest = path.strip_prefix(root).ok()?;
    Some(
        rest.components()
            .map(|part| part.as_os_str().to_string_lossy().into_owned())
            .collect(),
    )
}

/// Names in the order people count: `2` before `10`.
fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let number = |chars: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut digits = String::new();
                    while let Some(c) = chars.peek().copied().filter(char::is_ascii_digit) {
                        digits.push(c);
                        chars.next();
                    }
                    digits.trim_start_matches('0').to_string()
                };
                let (x, y) = (number(&mut a), number(&mut b));
                let order = x.len().cmp(&y.len()).then_with(|| x.cmp(&y));
                if order.is_ne() {
                    return order;
                }
            }
            (Some(x), Some(y)) => {
                if x != y {
                    return x.cmp(&y);
                }
                a.next();
                b.next();
            }
        }
    }
}

impl Default for LibraryEngine {
    fn default() -> Self {
        Self::with_db(erika_store::Db::open())
    }
}

impl LibraryEngine {
    fn with_db(db: erika_store::Db) -> Self {
        let state = State {
            shared_prompt: false,
            shared_connecting: false,
            shared_error: String::new(),
            remote_prompt: false,
            remote_connecting: false,
            remote_error: String::new(),
            remote_editing: 0,
            remote_name: String::new(),
            remote_address: String::new(),
            remote_has_token: false,
            remote_saved: 0,
            show: nothing(),
            posters: Vec::new(),
            browse_revision: 0,
            recent: Vec::new(),
            has_recent: false,
            opened: String::new(),
            sources: Vec::new(),
            has_sources: false,
            several_sources: false,
            unmatched: Vec::new(),
            unmatched_count: 0,
            browsing: false,
            folder: no_folder(),
            matching: matching::closed(),
            notice: None,
            has_notice: false,
            notice_revision: 0,
            catalog_result: None,
        };
        let dirty = dirty::DirtyTracker::new(&state);
        let mut engine = Self {
            db,
            state,
            dirty,
            quiet: false,
            inbox: Arc::default(),
            busy: HashMap::new(),
            #[cfg(not(target_arch = "wasm32"))]
            scans: HashMap::new(),
            #[cfg(not(target_arch = "wasm32"))]
            match_runs: HashMap::new(),
            metadata: erika_catalog::Client::built_in("zh-CN").expect("built-in metadata endpoint"),
            missing: HashSet::new(),
            announce: HashMap::new(),
            pending_rescan: HashSet::new(),
            retry_sources: HashSet::new(),
            next_retry_at: HashMap::new(),
            at: None,
            restored_source_path: false,
            session: None,
            full_loaded: false,
            initial_scan_started: false,
            shared_request: 0,
            remote_request: 0,
            contents: HashMap::new(),
            names: HashMap::new(),
            rel_paths: HashMap::new(),
            browse_sources: None,
            poster_index: HashMap::new(),
            listing_cache: Mutex::new(ListingCache::default()),
            notice_at: None,
            remote_sessions: BTreeMap::new(),
            dirty_sessions: BTreeSet::new(),
            extra_dirty_fields: BTreeSet::new(),
            active_session: None,
            remote_folders_stale: false,
            danmaku_bridge_in_flight: HashSet::new(),
            danmaku_bridge_cache: HashMap::new(),
        };
        engine.load_recent_only();
        engine.dirty = dirty::DirtyTracker::new(&engine.state);
        engine
    }

    fn new_session_slot(&self) -> SessionSlot {
        SessionSlot {
            state: library::SessionState {
                shared_prompt: false,
                shared_connecting: false,
                shared_error: String::new(),
                remote_prompt: false,
                remote_connecting: false,
                remote_error: String::new(),
                remote_editing: 0,
                remote_name: String::new(),
                remote_address: String::new(),
                remote_has_token: false,
                remote_saved: 0,
                opened: String::new(),
                show: nothing(),
                browsing: false,
                folder: no_folder(),
                matching: matching::closed(),
                notice: None,
                has_notice: false,
                notice_revision: 0,
            },
            at: None,
            session: None,
            notice_at: None,
            shared_request: 0,
            remote_request: 0,
        }
    }

    fn swap_session_slot(&mut self, slot: &mut SessionSlot) {
        let library::SessionState {
            shared_prompt,
            shared_connecting,
            shared_error,
            remote_prompt,
            remote_connecting,
            remote_error,
            remote_editing,
            remote_name,
            remote_address,
            remote_has_token,
            remote_saved,
            opened,
            show,
            browsing,
            folder,
            matching,
            notice,
            has_notice,
            notice_revision,
        } = &mut slot.state;
        std::mem::swap(&mut self.state.shared_prompt, shared_prompt);
        std::mem::swap(&mut self.state.shared_connecting, shared_connecting);
        std::mem::swap(&mut self.state.shared_error, shared_error);
        std::mem::swap(&mut self.state.remote_prompt, remote_prompt);
        std::mem::swap(&mut self.state.remote_connecting, remote_connecting);
        std::mem::swap(&mut self.state.remote_error, remote_error);
        std::mem::swap(&mut self.state.remote_editing, remote_editing);
        std::mem::swap(&mut self.state.remote_name, remote_name);
        std::mem::swap(&mut self.state.remote_address, remote_address);
        std::mem::swap(&mut self.state.remote_has_token, remote_has_token);
        std::mem::swap(&mut self.state.remote_saved, remote_saved);
        std::mem::swap(&mut self.state.opened, opened);
        std::mem::swap(&mut self.state.show, show);
        std::mem::swap(&mut self.state.browsing, browsing);
        std::mem::swap(&mut self.state.folder, folder);
        std::mem::swap(&mut self.state.matching, matching);
        std::mem::swap(&mut self.state.notice, notice);
        std::mem::swap(&mut self.state.has_notice, has_notice);
        std::mem::swap(&mut self.state.notice_revision, notice_revision);
        std::mem::swap(&mut self.at, &mut slot.at);
        std::mem::swap(&mut self.session, &mut slot.session);
        std::mem::swap(&mut self.notice_at, &mut slot.notice_at);
        std::mem::swap(&mut self.shared_request, &mut slot.shared_request);
        std::mem::swap(&mut self.remote_request, &mut slot.remote_request);
    }

    fn record_session_diff(
        &mut self,
        session_id: &str,
        before: &library::SessionState,
        after: &library::SessionState,
    ) {
        let library::SessionState {
            shared_prompt,
            shared_connecting,
            shared_error,
            remote_prompt,
            remote_connecting,
            remote_error,
            remote_editing,
            remote_name,
            remote_address,
            remote_has_token,
            remote_saved,
            opened,
            show,
            browsing,
            folder,
            matching,
            notice,
            has_notice,
            notice_revision,
        } = after;
        let mut changed = false;
        macro_rules! diff {
            ($field:ident, $idx:expr) => {
                if before.$field != *$field {
                    self.extra_dirty_fields.insert($idx);
                    changed = true;
                }
            };
        }
        diff!(shared_prompt, field_index::SHARED_PROMPT);
        diff!(shared_connecting, field_index::SHARED_CONNECTING);
        diff!(shared_error, field_index::SHARED_ERROR);
        diff!(remote_prompt, field_index::REMOTE_PROMPT);
        diff!(remote_connecting, field_index::REMOTE_CONNECTING);
        diff!(remote_error, field_index::REMOTE_ERROR);
        diff!(remote_editing, field_index::REMOTE_EDITING);
        diff!(remote_name, field_index::REMOTE_NAME);
        diff!(remote_address, field_index::REMOTE_ADDRESS);
        diff!(remote_has_token, field_index::REMOTE_HAS_TOKEN);
        diff!(remote_saved, field_index::REMOTE_SAVED);
        diff!(opened, field_index::OPENED);
        diff!(show, field_index::SHOW);
        diff!(browsing, field_index::BROWSING);
        diff!(folder, field_index::FOLDER);
        diff!(matching, field_index::MATCHING);
        diff!(notice, field_index::NOTICE);
        diff!(has_notice, field_index::HAS_NOTICE);
        diff!(notice_revision, field_index::NOTICE_REVISION);
        if changed {
            self.dirty_sessions.insert(session_id.to_string());
        }
    }

    fn sync_dirty(&mut self) {
        if self.active_session.is_none() {
            self.dirty.sync(&self.state);
        }
    }

    pub(crate) fn current_task_session(&self) -> Option<String> {
        if let Some(sid) = &self.active_session {
            return Some(sid.clone());
        }
        if bern::current_is_primary_session() {
            None
        } else {
            bern::current_session()
        }
    }

    fn with_current_session<R>(&mut self, body: impl FnOnce(&mut Self) -> R) -> R {
        if self.active_session.is_some() || bern::current_is_primary_session() {
            return body(self);
        }
        let session_id = bern::current_session();
        self.with_session(session_id.as_deref(), body)
    }

    fn with_session<R>(
        &mut self,
        session_id: Option<&str>,
        body: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let Some(sid) = session_id else {
            return body(self);
        };
        if self.active_session.as_deref() == Some(sid) {
            return body(self);
        }
        debug_assert!(
            self.active_session.is_none(),
            "cannot switch directly between two remote sessions"
        );
        let mut slot = self
            .remote_sessions
            .remove(sid)
            .unwrap_or_else(|| self.new_session_slot());
        let before = slot.state.clone();
        self.swap_session_slot(&mut slot);
        let prev_session = self.active_session.replace(sid.to_string());
        let result = body(self);
        self.active_session = prev_session;
        self.swap_session_slot(&mut slot);
        self.record_session_diff(sid, &before, &slot.state);
        self.remote_sessions.insert(sid.to_string(), slot);
        if self.active_session.is_none() {
            if std::mem::take(&mut self.remote_folders_stale) {
                self.refresh_other_folders(Some(sid));
            }
            self.dirty.sync(&self.state);
        }
        result
    }

    fn notify_for(&mut self, target_session: Option<&str>, notice: LibraryNotice) {
        if self.active_session.as_deref() == target_session {
            self.notify(notice);
            return;
        }
        if self.active_session.is_some() {
            return;
        }
        match target_session {
            None => self.notify(notice),
            Some(sid) if self.remote_sessions.contains_key(sid) => {
                self.with_session(Some(sid), |this| this.notify(notice));
            }
            Some(_) => {}
        }
    }

    fn refresh_remote_folders(
        &mut self,
        sources: &[Source],
        entries: &[Entry],
        skip: Option<&str>,
    ) {
        if self.active_session.is_some() {
            self.remote_folders_stale = true;
            return;
        }
        let ids: Vec<String> = self
            .remote_sessions
            .iter()
            .filter(|(sid, slot)| slot.at.is_some() && skip != Some(sid.as_str()))
            .map(|(sid, _)| sid.clone())
            .collect();
        for sid in ids {
            self.with_session(Some(&sid), |this| this.update_folder(sources, entries));
        }
    }

    fn refresh_other_folders(&mut self, skip: Option<&str>) {
        if self.active_session.is_some() {
            self.remote_folders_stale = true;
            return;
        }
        let primary_browsing = self.at.is_some();
        let any_remote = self
            .remote_sessions
            .iter()
            .any(|(sid, slot)| slot.at.is_some() && skip != Some(sid.as_str()));
        if !primary_browsing && !any_remote {
            return;
        }
        let sources = self.db.sources();
        let entries = self.db.entries(None);
        if primary_browsing {
            self.update_folder(&sources, &entries);
        }
        if any_remote {
            self.refresh_remote_folders(&sources, &entries, skip);
        }
    }

    /// Lightweight cold-start projection: populates only the home page's
    /// 「最近添加」 strip (up to `RECENT` items) without loading all entries,
    /// full poster walls, per-file bindings or unmatched lists into memory.
    fn load_recent_only(&mut self) {
        let shelves = if catalog_view::merge_seasons(&self.db) {
            self.db.catalog_shelf(None)
        } else {
            self.db.catalog_season_shelf(None)
        };
        let mut whole = match shelves {
            Ok(whole) => whole,
            Err(error) => {
                self.notify(LibraryNotice::Failed {
                    reason: error.message,
                });
                return;
            }
        };
        whole.sort_by_key(|s| std::cmp::Reverse(s.added));
        whole.truncate(RECENT);
        let images = self.db.catalog_images();
        let mut memo = PosterMemo::default();
        self.state.recent = whole
            .iter()
            .map(|s| memo.poster(&self.db, s, &images))
            .collect();
        self.state.has_recent = !self.state.recent.is_empty();
    }

    fn ensure_full_loaded(&mut self) {
        if !self.full_loaded {
            self.restore_saved_source_path();
            self.load();
        }
    }

    fn sources_only(&self) -> bool {
        self.db
            .setting(SOURCES_ONLY_SETTING)
            .is_some_and(|v| v == "true")
    }

    fn saved_source_path(&self) -> Option<(i64, Vec<String>)> {
        let raw = self.db.setting(LAST_SOURCE_PATH_SETTING)?;
        let value: serde_json::Value = serde_json::from_str(&raw).ok()?;
        let source = value.get("source")?.as_i64()?;
        let path = value
            .get("path")?
            .as_array()?
            .iter()
            .map(|item| item.as_str().map(str::to_owned))
            .collect::<Option<Vec<_>>>()?;
        Some((source, path))
    }

    fn save_last_source_path(&self) {
        if self.active_session.is_some() {
            return;
        }
        match &self.at {
            Some((source, path)) => {
                let raw = serde_json::json!({
                    "source": source,
                    "path": path,
                })
                .to_string();
                self.db.set_setting(LAST_SOURCE_PATH_SETTING, Some(&raw));
            }
            None => {
                self.db.set_setting(LAST_SOURCE_PATH_SETTING, None);
            }
        }
    }

    fn restore_saved_source_path(&mut self) {
        if self.active_session.is_some() || self.restored_source_path || !self.sources_only() {
            return;
        }
        self.restored_source_path = true;
        if self.at.is_none() {
            self.at = self.saved_source_path();
        }
    }

    fn clear_listing_cache(&self) {
        if let Ok(mut cache) = self.listing_cache.lock() {
            cache.entries.clear();
            cache.revision = self.state.browse_revision;
        }
    }

    fn notify(&mut self, notice: LibraryNotice) {
        self.state.notice = Some(notice);
        self.state.has_notice = true;
        self.state.notice_revision += 1;
        self.notice_at = Some(web_time::Instant::now());
    }

    fn clear_expired_notice(&mut self) -> bool {
        if self
            .notice_at
            .is_some_and(|at| at.elapsed() >= std::time::Duration::from_secs(3))
        {
            self.state.notice = None;
            self.state.has_notice = false;
            self.notice_at = None;
            true
        } else {
            false
        }
    }

    /// Refresh source management independently of the poster query, including
    /// while a scan is reporting progress or a wall cannot be read.
    fn parts_of(&self, root: &LocalRoot, url: &str) -> Option<Vec<String>> {
        match root {
            LocalRoot::Path(root_path) => parts(root_path, url),
            LocalRoot::Url(root_url) => self
                .rel_paths
                .get(url)
                .map(|rel| {
                    rel.split('/')
                        .filter(|seg| !seg.is_empty())
                        .map(str::to_owned)
                        .collect::<Vec<_>>()
                })
                .filter(|segs| !segs.is_empty())
                .or_else(|| url_parts(root_url, url))
                .or_else(|| bern::files::name(url).map(|name| vec![name])),
        }
    }

    fn load_sources(&mut self) -> Vec<Source> {
        let sources = self.db.sources();
        self.state.sources = sources
            .iter()
            .map(|source| LibrarySourceRow {
                id: source.id,
                shared: network(&source.kind),
                dandanplay: source.kind == remote::KIND,
                name: source.name.clone(),
                content: content_of(&source.content),
                location: root_of(source)
                    .map_or_else(|| source.location.clone(), |root| root.display()),
                status: match self.busy.get(&source.id) {
                    Some(Busy::Scanning { done, total }) => SourceStatus::Scanning {
                        done: *done as i64,
                        total: *total as i64,
                    },
                    Some(Busy::Matching { done, total }) => SourceStatus::Matching {
                        done: *done as i64,
                        total: *total as i64,
                    },
                    None if self.missing.contains(&source.id) && network(&source.kind) => {
                        SourceStatus::Offline
                    }
                    None if self.missing.contains(&source.id) => SourceStatus::Missing,
                    None => SourceStatus::Ready {
                        files: source.files,
                    },
                },
                unmatched: source.unmatched,
            })
            .collect();
        self.state.has_sources = !sources.is_empty();
        self.state.several_sources = sources.len() > 1;
        sources
    }

    /// Reconcile a possible catalog write with the current wall projections.
    fn load(&mut self) {
        self.full_loaded = true;
        let sources = self.load_sources();
        let shelves = self
            .db
            .catalog_shelves(catalog_view::merge_seasons(&self.db));
        self.update_walls(&sources, shelves);
        let entries = self.db.entries(None);
        if let Err(error) = self.load_contents(&entries) {
            self.notify(LibraryNotice::Failed {
                reason: error.message,
            });
            return;
        }
        let mut unmatched: Vec<LibraryFile> = Vec::new();
        for source in &sources {
            let root = root_of(source);
            for entry in entries
                .iter()
                .filter(|entry| entry.source == source.id && self.content(entry).is_none())
            {
                let parts = root
                    .as_ref()
                    .and_then(|root| self.parts_of(root, &entry.url))
                    .unwrap_or_default();
                let name = self.name_of(&entry.url, &parts);
                let place = std::iter::once(source.name.as_str())
                    .chain(
                        parts
                            .iter()
                            .take(parts.len().saturating_sub(1))
                            .map(String::as_str),
                    )
                    .collect::<Vec<_>>()
                    .join(" › ");
                unmatched.push(self.file_row(entry, &name, place));
            }
        }
        self.state.unmatched_count = unmatched.len() as i64;
        self.state.unmatched = unmatched;

        self.update_folder(&sources, &entries);
        self.update_matching();
        if self.active_session.is_some() {
            self.remote_folders_stale = true;
        } else {
            self.refresh_remote_folders(&sources, &entries, None);
        }
    }

    fn update_matching(&mut self) {
        self.state.matching = self
            .session
            .as_ref()
            .map_or_else(matching::closed, Session::view);
    }

    fn update_folder(&mut self, sources: &[Source], entries: &[Entry]) {
        let mut at_changed = false;
        if self.at.as_ref().is_some_and(|(id, _)| {
            !sources
                .iter()
                .find(|source| source.id == *id)
                .is_some_and(|source| network(&source.kind) || root_of(source).is_some())
        }) {
            self.at = None;
            at_changed = true;
        }
        let mut folder = self.folder(sources, entries);
        while !folder.missing && folder.empty {
            let Some((_, path)) = self.at.as_mut() else {
                break;
            };
            if path.is_empty() {
                break;
            }
            path.pop();
            at_changed = true;
            folder = self.folder(sources, entries);
        }
        if at_changed {
            self.save_last_source_path();
        }
        self.state.browsing = self.at.is_some();
        self.state.folder = folder;
    }

    /// Moving within a source changes the folder view, not the catalogue.
    fn load_folder(&mut self, sources: &[Source]) {
        let entries = self
            .at
            .as_ref()
            .map(|(id, _)| self.db.entries(Some(*id)))
            .unwrap_or_default();
        self.update_folder(sources, &entries);
    }

    /// Progress, availability and picker replies have no catalog write to compare.
    fn load_status(&mut self) {
        let sources = self.load_sources();
        self.load_folder(&sources);
        self.update_matching();
    }

    /// The folder being browsed: the folders in it with how many videos
    /// they hold, and its own videos.
    fn folder(&self, sources: &[Source], entries: &[Entry]) -> LibraryFolder {
        let Some((id, path)) = &self.at else {
            return no_folder();
        };
        let Some(source) = sources.iter().find(|source| source.id == *id) else {
            return no_folder();
        };
        if network(&source.kind) {
            return self.shared_folder(source, path, entries);
        }
        let Some(root) = root_of(source) else {
            return no_folder();
        };
        let mut dirs: BTreeMap<String, (i64, i64)> = BTreeMap::new();
        let mut files = Vec::new();
        for entry in entries.iter().filter(|entry| entry.source == *id) {
            let Some(parts) = self.parts_of(&root, &entry.url) else {
                continue;
            };
            if parts.len() <= path.len() || parts[..path.len()] != path[..] {
                continue;
            }
            if parts.len() == path.len() + 1 {
                files.push(self.file_row(entry, &parts[path.len()], String::new()));
            } else {
                let counts = dirs.entry(parts[path.len()].clone()).or_default();
                counts.0 += 1;
                counts.1 += self.content(entry).is_none() as i64;
            }
        }
        files.sort_by(|a, b| natural(&a.name, &b.name));
        let mut dirs: Vec<LibraryDir> = dirs
            .into_iter()
            .map(|(name, (files, unmatched))| LibraryDir {
                name,
                files,
                unmatched,
            })
            .collect();
        dirs.sort_by(|a, b| natural(&a.name, &b.name));
        let mut crumbs = vec![LibraryCrumb {
            depth: 0,
            name: source.name.clone(),
        }];
        crumbs.extend(path.iter().enumerate().map(|(index, name)| LibraryCrumb {
            depth: index as i64 + 1,
            name: name.clone(),
        }));
        let missing = self.missing.contains(id);
        LibraryFolder {
            source: *id,
            shared: false,
            dandanplay: false,
            content: content_of(&source.content),
            title: path.last().cloned().unwrap_or_else(|| source.name.clone()),
            location: root.display_sub(path),
            crumbs,
            can_batch: !missing && files.len() >= 2,
            empty: dirs.is_empty() && files.is_empty(),
            missing,
            dirs,
            files,
        }
    }

    fn import_shared(&mut self, id: i64, videos: &[shared::Video]) {
        let present: HashSet<&str> = videos.iter().map(|video| video.url.as_str()).collect();
        let gone: Vec<String> = self
            .db
            .seen(id)
            .into_iter()
            .map(|seen| seen.url)
            .filter(|url| !present.contains(url.as_str()))
            .collect();
        for video in videos {
            self.names.insert(video.url.clone(), video.name.clone());
            if let Some(file) = self.db.saw(
                id,
                &video.url,
                video.fingerprint.size as i64,
                0,
                Some(&video.fingerprint),
            ) && let Some((anime, episode)) = &video.matched
            {
                self.db.link_episode(file, anime, episode, false);
            }
        }
        self.db.forget(id, &gone);
    }

    /// Import file and provider identities; artwork is resolved from TMDB.
    fn import_remote(&mut self, id: i64, snapshot: &remote::Snapshot) {
        self.import_shared(id, &snapshot.videos);
    }

    /// The name of the video at `url`: the last of `parts` leading to it
    /// in its folder, the name its shared device gave, or its address's.
    fn name_of(&self, url: &str, parts: &[String]) -> String {
        parts
            .last()
            .cloned()
            .or_else(|| self.names.get(url).cloned())
            .or_else(|| bern::files::name(url))
            .unwrap_or_default()
    }

    fn shared_folder(&self, source: &Source, path: &[String], entries: &[Entry]) -> LibraryFolder {
        let mut dirs: BTreeMap<String, i64> = BTreeMap::new();
        let mut files = Vec::new();
        for entry in entries.iter().filter(|entry| entry.source == source.id) {
            let Some(content) = self.content(entry) else {
                if path.is_empty() {
                    files.push(self.file_row(entry, &self.name_of(&entry.url, &[]), String::new()));
                }
                continue;
            };
            if path.is_empty() {
                *dirs.entry(content.root.title.clone()).or_default() += 1;
            } else if path[0] == content.root.title {
                files.push(self.file_row(entry, &self.name_of(&entry.url, &[]), String::new()));
            }
        }
        files.sort_by(|a, b| natural(&a.name, &b.name));
        let mut crumbs = vec![LibraryCrumb {
            depth: 0,
            name: source.name.clone(),
        }];
        crumbs.extend(path.iter().enumerate().map(|(index, name)| LibraryCrumb {
            depth: index as i64 + 1,
            name: name.clone(),
        }));
        LibraryFolder {
            source: source.id,
            shared: true,
            dandanplay: source.kind == remote::KIND,
            content: content_of(&source.content),
            title: path.last().cloned().unwrap_or_else(|| source.name.clone()),
            location: source.location.clone(),
            crumbs,
            empty: dirs.is_empty() && files.is_empty(),
            dirs: dirs
                .into_iter()
                .map(|(name, files)| LibraryDir {
                    name,
                    files,
                    unmatched: 0,
                })
                .collect(),
            files,
            can_batch: false,
            missing: self.missing.contains(&source.id),
        }
    }

    /// Scan source `id`, or queue one follow-up scan if it is already busy.
    fn start_scan(&mut self, id: i64) {
        if self.busy.contains_key(&id) {
            self.pending_rescan.insert(id);
            return;
        }
        if let Some(source) = self
            .db
            .sources()
            .into_iter()
            .find(|source| source.id == id && source.kind == remote::KIND)
        {
            let token = self
                .db
                .setting(&remote::token_setting(id))
                .unwrap_or_default();
            self.busy.insert(id, Busy::Scanning { done: 0, total: 0 });
            in_background(&self.inbox, move |send| {
                let result = remote::fetch(&source.location, &token);
                send(Done::RemoteRefresh(id, source.location, result))
            });
            return;
        }
        if let Some(source) = self
            .db
            .sources()
            .into_iter()
            .find(|source| source.id == id && source.kind == shared::KIND)
        {
            self.busy.insert(id, Busy::Scanning { done: 0, total: 0 });
            in_background(&self.inbox, move |send| {
                let result = shared::fetch(&source.location);
                send(Done::SharedRefresh(id, source.location, result))
            });
            return;
        }
        if cfg!(target_arch = "wasm32") {
            self.notify(LibraryNotice::CannotScan);
            return;
        }
        #[cfg(not(target_arch = "wasm32"))]
        self.start_local_scan(id);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn start_local_scan(&mut self, id: i64) {
        let Some(root) = self
            .db
            .sources()
            .iter()
            .find(|source| source.id == id)
            .and_then(root_of)
        else {
            return;
        };
        let owner = erika_catalog::MediaId::new().0;
        let generation = match self.db.catalog_scan_begin(id, &owner, erika_store::now()) {
            Ok(generation) => generation,
            Err(error) => {
                eprintln!("erika: cannot claim source scan: {error}");
                self.announce.remove(&id);
                return;
            }
        };
        let ticket = ScanTicket { owner, generation };
        self.scans.insert(id, ticket.clone());
        let known: HashMap<String, scan::Known> = self
            .db
            .seen(id)
            .into_iter()
            .map(|seen| {
                (
                    seen.url,
                    scan::Known {
                        size: seen.size,
                        modified: seen.modified,
                        fingerprinted: seen.fingerprint.is_some(),
                    },
                )
            })
            .collect();
        let skip = scan::SkipPaths::parse(self.db.setting("downloads.active_v1").as_deref());
        let root_url = root.url();
        self.busy.insert(id, Busy::Scanning { done: 0, total: 0 });
        in_background(&self.inbox, move |send| {
            scan::scan(&root_url, &known, &skip, &|done| {
                send(Done::Scan(id, ticket.clone(), done))
            })
        });
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn took_scan(&mut self, id: i64, ticket: &ScanTicket, event: Scanned) -> bool {
        if self.scans.get(&id) != Some(ticket) {
            return false;
        }
        let at = erika_store::now();
        let mut changed = false;
        let result: erika_store::catalog::Result<()> = (|| {
            match event {
                Scanned::Walked { entries } => {
                    for (url, rel) in &entries {
                        if !rel.is_empty() {
                            self.rel_paths.insert(url.clone(), rel.clone());
                        }
                    }
                    let urls: Vec<String> = entries.into_iter().map(|(url, _)| url).collect();
                    for paths in urls.chunks(10000) {
                        self.db.catalog_scan_saw(
                            id,
                            &ticket.owner,
                            ticket.generation,
                            paths,
                            at,
                        )?;
                    }
                }
                Scanned::Heartbeat | Scanned::Progress { .. } => {
                    self.db
                        .catalog_scan_saw(id, &ticket.owner, ticket.generation, &[], at)?;
                    if let Scanned::Progress { done, total } = event {
                        self.busy.insert(id, Busy::Scanning { done, total });
                    }
                }
                Scanned::Read { found, fingerprint } => {
                    if !found.path.is_empty() {
                        self.rel_paths.insert(found.url.clone(), found.path.clone());
                    }
                    self.db.catalog_scan_read(
                        id,
                        &ticket.owner,
                        ticket.generation,
                        &found.url,
                        found.size,
                        found.modified,
                        fingerprint.as_ref(),
                        at,
                    )?;
                    changed = true;
                }
                Scanned::Finished { failed } => {
                    changed |= self.db.catalog_scan_finish(
                        id,
                        &ticket.owner,
                        ticket.generation,
                        !failed,
                        at,
                    )? > 0;
                    self.scans.remove(&id);
                    self.busy.remove(&id);
                    if failed {
                        self.missing.insert(id);
                        self.pending_rescan.remove(&id);
                        if let Some(target) = self.announce.remove(&id) {
                            self.notify_for(target.as_deref(), LibraryNotice::FolderUnreadable);
                        }
                    } else {
                        self.missing.remove(&id);
                        self.start_matching(id);
                    }
                }
            }
            Ok(())
        })();
        if let Err(error) = result {
            eprintln!("erika: source scan result rejected: {error}");
            self.scans.remove(&id);
            self.busy.remove(&id);
            self.pending_rescan.remove(&id);
            self.missing.insert(id);
            if let Some(target) = self.announce.remove(&id) {
                self.notify_for(target.as_deref(), LibraryNotice::FolderUnreadable);
            }
        }
        changed
    }

    /// Anonymous filename/TMDB resolution remains available without an account.
    fn start_matching(&mut self, id: i64) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Err(error) = self.prepare_matching(id) {
            eprintln!("erika: cannot prepare recognition: {error}");
            self.announce.remove(&id);
        }
        #[cfg(target_arch = "wasm32")]
        self.finish(id);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn record_retry_at(&mut self, source: i64, at: i64) {
        if at <= 0 {
            return;
        }
        self.next_retry_at
            .entry(source)
            .and_modify(|existing| {
                if at < *existing {
                    *existing = at;
                }
            })
            .or_insert(at);
    }

    fn run_due_retries(&mut self) -> bool {
        if !self.full_loaded || self.next_retry_at.is_empty() {
            return false;
        }
        let now = erika_store::now();
        let due: Vec<i64> = self
            .next_retry_at
            .iter()
            .filter(|&(id, &at)| at <= now && !self.busy.contains_key(id))
            .map(|(&id, _)| id)
            .collect();
        if due.is_empty() {
            return false;
        }
        for id in due {
            self.next_retry_at.remove(&id);
            self.start_matching(id);
        }
        true
    }

    fn prepare_matching(&mut self, id: i64) -> erika_store::catalog::Result<()> {
        if self.busy.contains_key(&id) {
            return Ok(());
        }
        let Some(source) = self.db.sources().into_iter().find(|s| s.id == id) else {
            return Ok(());
        };
        if source.kind == shared::KIND {
            return Ok(());
        }
        let kind = match source.content.as_str() {
            "movie" => Some(erika_catalog::Kind::Movie),
            "series" => Some(erika_catalog::Kind::Tv),
            _ => None,
        };
        let retry_unresolved = self.retry_sources.remove(&id);
        let signed_in = erika_dandanplay::token().is_some();
        let source_root = root_of(&source);
        let mut videos = std::collections::VecDeque::new();
        let mut files = HashSet::new();
        for seen in self
            .db
            .seen(id)
            .into_iter()
            .filter(|s| (!s.matched || s.fallback) && !s.decided)
        {
            let Some(fingerprint) = seen.fingerprint else {
                continue;
            };
            let Some(file) = self.db.file_id(&fingerprint) else {
                continue;
            };
            if !files.insert(file) {
                continue;
            }
            let revision = self.db.catalog_revision(file)?;
            let now = erika_store::now();
            let previous = self.db.catalog_file_job(file, now)?;
            if previous.as_ref().is_some_and(|job| {
                if job.input_revision != revision {
                    return false;
                }
                if job.state == "running" {
                    return true;
                }
                if job.state == "retry" {
                    if !retry_unresolved && job.next_attempt > now {
                        self.record_retry_at(id, job.next_attempt);
                        return true;
                    }
                    if retry_unresolved && job.next_attempt > now {
                        let _ = self.db.catalog_job_transition(
                            &job.id,
                            "retry",
                            "cancelled",
                            "cancelled",
                            "重新扫描覆盖重试等待",
                            0,
                        );
                    }
                    return false;
                }
                if matches!(job.state.as_str(), "pending" | "failed") {
                    if retry_unresolved {
                        return false;
                    }
                    let missed_sign_in = signed_in && job_missed_sign_in(&job.payload);
                    return !missed_sign_in;
                }
                false
            }) {
                continue;
            }
            let rel_parts = source_root
                .as_ref()
                .and_then(|root| self.parts_of(root, &seen.url))
                .unwrap_or_default();
            let name = self.name_of(&seen.url, &rel_parts);
            let directory = match rel_parts.len() {
                0 | 1 => String::new(),
                2 => rel_parts[0].clone(),
                n => {
                    let parent = &rel_parts[n - 2];
                    let parsed = erika_catalog::names::parse(parent);
                    if parsed.titles.is_empty() && parsed.season.is_some() {
                        format!("{} {parent}", rel_parts[n - 3])
                    } else {
                        parent.clone()
                    }
                }
            };
            let job = match previous.filter(|j| j.state == "queued" && j.input_revision == revision)
            {
                Some(job) => job,
                None => {
                    let job = erika_store::catalog::CatalogJob {
                        id: erika_catalog::MediaId::new().0,
                        file: Some(file),
                        input_revision: revision,
                        phase: "recognition".into(),
                        state: "queued".into(),
                        payload: serde_json::json!({"name":name,"directory":directory,"kind":kind})
                            .to_string(),
                        error: String::new(),
                        next_attempt: 0,
                    };
                    self.db.catalog_job_enqueue(&job)?;
                    job
                }
            };
            videos.push_back(scan::Video {
                job: job.id,
                danmaku_revision: self.db.catalog_danmaku_revision(file)?,
                name,
                directory,
                fingerprint,
            });
        }
        if videos.is_empty() {
            self.complete_or_rescan(id);
            return Ok(());
        }
        self.match_runs.insert(
            id,
            MatchingRun {
                id: erika_catalog::MediaId::new().0,
                total: videos.len(),
                videos,
                kind,
                done: 0,
            },
        );
        self.next_matching_batch(id);
        Ok(())
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn next_matching_batch(&mut self, id: i64) {
        let Some(run) = self.match_runs.get_mut(&id) else {
            return;
        };
        let mut batch = Vec::new();
        while batch.len() < scan::AT_ONCE {
            let Some(video) = run.videos.pop_front() else {
                break;
            };
            match self.db.catalog_job_transition(
                &video.job,
                "queued",
                "running",
                "recognition",
                "",
                0,
            ) {
                Ok(job) if job.state == "running" => batch.push(video),
                Ok(_) => run.done += 1,
                Err(error) => {
                    eprintln!("erika: recognition claim skipped: {error}");
                    run.done += 1;
                }
            }
        }
        if batch.is_empty() {
            self.match_runs.remove(&id);
            self.busy.remove(&id);
            self.complete_or_rescan(id);
            return;
        }
        self.busy.insert(
            id,
            Busy::Matching {
                done: run.done,
                total: run.total,
            },
        );
        let (generation, kind, client) = (run.id.clone(), run.kind, self.metadata.clone());
        in_background(&self.inbox, move |send| {
            scan::match_videos(batch, &client, kind, &|event| {
                send(Done::Match(id, generation.clone(), event))
            });
        });
    }

    /// Start a queued follow-up scan if one arrived while `id` was busy;
    /// otherwise announce completion when the user asked.
    fn complete_or_rescan(&mut self, id: i64) {
        if self.pending_rescan.remove(&id) {
            self.start_scan(id);
        } else {
            self.finish(id);
        }
    }

    /// Source `id` is scanned and matched: say so when the user asked.
    fn finish(&mut self, id: i64) {
        let Some(target) = self.announce.remove(&id) else {
            return;
        };
        let Some(source) = self.db.sources().into_iter().find(|source| source.id == id) else {
            return;
        };
        self.notify_for(
            target.as_deref(),
            LibraryNotice::Scanned {
                name: source.name,
                files: source.files,
                unmatched: source.unmatched,
            },
        );
    }

    /// Take in what the other threads came back with.
    fn take_done(&mut self) -> bool {
        let mut any = false;
        let mut changed = false;
        loop {
            let done: Vec<Done> = std::mem::take(
                &mut *self
                    .inbox
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner()),
            );
            if done.is_empty() {
                break;
            }
            any = true;
            for done in done {
                match done {
                    Done::SharedMount(session, request, name, address, result) => {
                        let apply = |this: &mut Self| -> bool {
                            if request != this.shared_request || !this.state.shared_prompt {
                                return false;
                            }
                            this.state.shared_connecting = false;
                            match result {
                                Ok(videos) => {
                                    if let Some(id) =
                                        this.db.add_source(shared::KIND, &name, &address, "anime")
                                    {
                                        this.import_shared(id, &videos);
                                        this.missing.remove(&id);
                                        this.state.shared_prompt = false;
                                        this.state.shared_error.clear();
                                        true
                                    } else {
                                        this.state.shared_error =
                                            "无法保存共享媒体来源，请重试".into();
                                        false
                                    }
                                }
                                Err(error) => {
                                    this.state.shared_error = error;
                                    false
                                }
                            }
                        };
                        changed |= match session {
                            None => apply(self),
                            Some(sid) if self.remote_sessions.contains_key(&sid) => {
                                self.with_session(Some(&sid), apply)
                            }
                            Some(_) => false,
                        };
                    }
                    Done::SharedRefresh(id, address, result) => {
                        // A removed source's ID may have been reused by a different source.
                        if !self.db.sources().iter().any(|source| {
                            source.id == id
                                && source.kind == shared::KIND
                                && source.location == address
                        }) {
                            continue;
                        }
                        self.busy.remove(&id);
                        match result {
                            Ok(videos) => {
                                self.import_shared(id, &videos);
                                self.missing.remove(&id);
                                changed = true;
                                self.complete_or_rescan(id);
                            }
                            Err(_) => {
                                self.missing.insert(id);
                                self.pending_rescan.remove(&id);
                                self.announce.remove(&id);
                            }
                        }
                    }
                    Done::RemoteMount(session, request, editing, name, address, result) => {
                        let apply = |this: &mut Self| -> Option<i64> {
                            if request != this.remote_request || !this.state.remote_prompt {
                                return None;
                            }
                            this.state.remote_connecting = false;
                            let snapshot = match result {
                                Ok(snapshot) => snapshot,
                                Err(error) => {
                                    this.state.remote_error = error;
                                    return None;
                                }
                            };
                            let id = if editing > 0 {
                                if !this.db.sources().iter().any(|source| source.id == editing) {
                                    this.state.remote_error = "这个来源已经被移除了".into();
                                    return None;
                                }
                                this.db.set_source(editing, &name, &address);
                                Some(editing)
                            } else {
                                this.db.add_source(remote::KIND, &name, &address, "anime")
                            };
                            let Some(id) = id else {
                                this.state.remote_error =
                                    "无法保存弹弹play共享媒体来源，请重试".into();
                                return None;
                            };
                            this.db.set_setting(
                                &remote::token_setting(id),
                                Some(snapshot.token.as_str()).filter(|token| !token.is_empty()),
                            );
                            this.import_remote(id, &snapshot);
                            this.missing.remove(&id);
                            this.state.remote_prompt = false;
                            this.state.remote_error.clear();
                            this.state.remote_editing = 0;
                            this.state.remote_saved += 1;
                            Some(id)
                        };
                        let mounted_id = match session.as_deref() {
                            None => apply(self),
                            Some(sid) if self.remote_sessions.contains_key(sid) => {
                                self.with_session(Some(sid), apply)
                            }
                            Some(_) => None,
                        };
                        if let Some(id) = mounted_id {
                            self.announce.insert(id, session);
                            self.start_matching(id);
                            changed = true;
                        }
                    }
                    Done::RemoteRefresh(id, address, result) => {
                        // A removed source's ID may have been reused by a different source.
                        if !self.db.sources().iter().any(|source| {
                            source.id == id
                                && source.kind == remote::KIND
                                && source.location == address
                        }) {
                            continue;
                        }
                        self.busy.remove(&id);
                        match result {
                            Ok(snapshot) => {
                                self.import_remote(id, &snapshot);
                                self.missing.remove(&id);
                                changed = true;
                                self.start_matching(id);
                            }
                            Err(_) => {
                                self.missing.insert(id);
                                self.pending_rescan.remove(&id);
                                self.announce.remove(&id);
                            }
                        }
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    Done::Scan(id, ticket, event) => {
                        changed |= self.took_scan(id, &ticket, event);
                    }
                    #[cfg(not(target_arch = "wasm32"))]
                    Done::Match(id, generation, event) => {
                        if !self
                            .match_runs
                            .get(&id)
                            .is_some_and(|run| run.id == generation)
                        {
                            continue;
                        }
                        match event {
                            Matched::Resolved {
                                job,
                                danmaku_revision,
                                report,
                            } => {
                                match self.db.catalog_finish_resolution(
                                    &job,
                                    danmaku_revision,
                                    &report,
                                ) {
                                    Ok(finished) => {
                                        changed = true;
                                        if finished.state == "bound"
                                            && let Some(file) = finished.file
                                        {
                                            self.trigger_danmaku_bridge_for_files([file], false);
                                        }
                                        if finished.state == "retry" && finished.next_attempt > 0 {
                                            self.record_retry_at(id, finished.next_attempt);
                                        }
                                    }
                                    Err(error) => {
                                        eprintln!("erika: recognition result rejected: {error}")
                                    }
                                }
                                if let Some(run) = self.match_runs.get_mut(&id) {
                                    run.done += 1;
                                    self.busy.insert(
                                        id,
                                        Busy::Matching {
                                            done: run.done,
                                            total: run.total,
                                        },
                                    );
                                }
                            }
                            Matched::Finished => self.next_matching_batch(id),
                        }
                    }
                    Done::Picker(session, reply) => match session {
                        None => {
                            self.take_picker(reply);
                            self.update_matching();
                        }
                        Some(sid) if self.remote_sessions.contains_key(&sid) => {
                            self.with_session(Some(&sid), |this| {
                                this.take_picker(reply);
                                this.update_matching();
                            });
                        }
                        Some(_) => {}
                    },
                    Done::Catalog(reply) => {
                        changed |= self.take_api(reply);
                    }
                    Done::DanmakuBridge(target, bridged) => {
                        self.danmaku_bridge_in_flight.remove(&target);
                        if let Some(bridged) = bridged {
                            let written = self.apply_danmaku_bridge(&target, &bridged);
                            self.danmaku_bridge_cache.insert(target, Some(bridged));
                            if written > 0 {
                                changed = true;
                            }
                        } else {
                            self.danmaku_bridge_cache.insert(target, None);
                        }
                    }
                }
            }
        }
        if !any {
            return false;
        }
        if changed {
            self.load();
            library::emit::files_changed();
        } else {
            self.load_status();
        }
        true
    }

    fn apply_danmaku_bridge(
        &self,
        target: &erika_catalog::MediaId,
        bridged: &erika_dandanplay::catalog::DandanplayBridge,
    ) -> usize {
        erika_store::catalog_danmaku::apply_danmaku_batch(
            &self.db,
            target,
            &bridged.reference,
            None,
            |file, rev, media| {
                erika_dandanplay::catalog::danmaku_binding_for_media(
                    file,
                    rev,
                    media,
                    &bridged.details,
                )
            },
        )
    }

    /// Asynchronously bridge TMDB seasons/movies to dandanplay once per target
    /// (deduplicating concurrent runs and reusing the session's cached
    /// `DandanplayBridge` for subsequent episodes) to batch-populate missing
    /// `danmaku_binding` rows without fetching comment tracks upfront.
    pub(crate) fn trigger_danmaku_bridge_for_files(
        &mut self,
        files: impl IntoIterator<Item = erika_store::FileId>,
        force_retry_miss: bool,
    ) {
        if erika_dandanplay::token().is_none() {
            return;
        }
        let mut seen_targets = HashSet::new();
        let mut plans = Vec::new();
        for file in files {
            if let Some(plan) = erika_store::catalog_danmaku::bridge_target_for_file(&self.db, file)
                && seen_targets.insert(plan.target.clone())
            {
                plans.push(plan);
            }
        }
        for plan in plans {
            if let Some(cached) = self.danmaku_bridge_cache.get(&plan.target).cloned() {
                match cached {
                    Some(bridged) => {
                        let _ = self.apply_danmaku_bridge(&plan.target, &bridged);
                        continue;
                    }
                    None if !force_retry_miss => continue,
                    None => {
                        self.danmaku_bridge_cache.remove(&plan.target);
                    }
                }
            }
            if !self.danmaku_bridge_in_flight.insert(plan.target.clone()) {
                continue;
            }
            let titles = erika_dandanplay::catalog::bridge_titles(&plan.work, plan.season.as_ref());
            let target = plan.target.clone();
            let inbox = Arc::clone(&self.inbox);
            let waker = bern::wake::waker();
            erika_catalog::client::spawn(async move {
                let bridged = erika_dandanplay::catalog::resolve_dandanplay_bridge(
                    &plan.work_ref,
                    &titles,
                    plan.season_number,
                    &plan.premiere_date,
                    plan.bangumi_subject,
                    plan.existing_dandanplay_id.as_deref(),
                )
                .await;
                inbox
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push(Done::DanmakuBridge(target, bridged));
                if let Some(waker) = waker {
                    waker.wake();
                }
            });
        }
    }

    /// Capture both the address identity and the binding revision before any
    /// network work. A subsequent scan or another editor invalidates the batch.
    fn video_of(&self, key: i64) -> Option<(Video, String)> {
        let entry = self.db.entries(None).into_iter().find(|e| e.key == key)?;
        let source = self
            .db
            .sources()
            .into_iter()
            .find(|s| s.id == entry.source)?;
        let parts = root_of(&source)
            .and_then(|r| self.parts_of(&r, &entry.url))
            .unwrap_or_default();
        let name = self.name_of(&entry.url, &parts);
        let place = std::iter::once(source.name.clone())
            .chain(parts.iter().cloned())
            .collect::<Vec<_>>()
            .join(" › ");
        let directory = parts
            .get(parts.len().wrapping_sub(2))
            .map(String::as_str)
            .unwrap_or("");
        let mut hints = erika_catalog::names::with_directory(&name, directory);
        let (previous, revision) = match entry.file {
            Some(f) => {
                let revision = self.db.catalog_revision(f).ok()?;
                let previous = self.db.catalog_binding(f).ok()?;
                if previous.as_ref().is_some_and(|b| b.revision != revision) {
                    return None;
                }
                (previous, revision)
            }
            None => (None, 0),
        };
        // A reliable existing canonical binding is a better preview than a name.
        if let Some(content) = self.content(&entry) {
            if content
                .items
                .iter()
                .all(|n| n.kind == erika_catalog::Kind::Episode)
                && content
                    .items
                    .iter()
                    .all(|n| n.parent == content.items[0].parent)
            {
                hints.season = content.items[0].season_number;
                hints.season_from_directory = false;
                hints.episodes = content
                    .items
                    .iter()
                    .filter_map(|n| n.episode_number)
                    .collect();
            }
        }
        let current = match self.file_row(&entry, &name, String::new()).note {
            FileNote::Content { title } => title,
            _ => String::new(),
        };
        let address = entry.file.map(|file| erika_store::catalog::AddressCheck {
            key,
            source: entry.source,
            url: entry.url.clone(),
            file,
        });
        Some((
            Video {
                key,
                name,
                file: entry.file,
                address,
                revision,
                hints,
                previous,
                current,
            },
            place,
        ))
    }

    fn with_matching_session(&mut self, change: impl FnOnce(&mut Session)) {
        if let Some(session) = self.session.as_mut() {
            change(session);
        }
        self.update_matching();
    }

    fn listing(
        &self,
        source: i64,
        filter: LibraryFilter,
        sort: LibrarySort,
    ) -> erika_store::catalog::Result<LibraryListing> {
        let cache_key = (source, filter_key(&filter), sort_key(&sort));
        if self.browse_sources.is_some()
            && let Ok(cache) = self.listing_cache.lock()
            && cache.revision == self.state.browse_revision
            && let Some(cached) = cache.entries.get(&cache_key)
        {
            return Ok(cached.clone());
        }

        let matches_filter = |watching: bool, watched: i64, episodes: i64| match filter {
            LibraryFilter::All => true,
            LibraryFilter::Watching => watching,
            LibraryFilter::Unwatched => watched == 0,
            LibraryFilter::Finished => watched >= episodes,
        };

        let (mut posters, total, watching, unwatched, finished) =
            if let Some(walls) = &self.browse_sources {
                if source == 0 {
                    let mut total = 0i64;
                    let mut watching = 0i64;
                    let mut unwatched = 0i64;
                    let mut out = Vec::new();
                    for p in &self.state.posters {
                        total += 1;
                        if p.watching {
                            watching += 1;
                        }
                        if p.watched == 0 {
                            unwatched += 1;
                        }
                        if matches_filter(p.watching, p.watched, p.episodes) {
                            out.push(p.clone());
                        }
                    }
                    let finished = total - watching - unwatched;
                    (out, total, watching, unwatched, finished)
                } else {
                    let rows = walls.source_rows(source);
                    let mut total = 0i64;
                    let mut watching = 0i64;
                    let mut unwatched = 0i64;
                    let mut out = Vec::new();
                    for (id, raw_episodes, row_watched) in rows {
                        let Some(base) = self
                            .poster_index
                            .get(&id.0)
                            .and_then(|&idx| self.state.posters.get(idx))
                            .or_else(|| walls.extra_poster(id))
                        else {
                            continue;
                        };
                        let episodes = (*raw_episodes).max(1);
                        let watched = *row_watched;
                        let is_watching = watched > 0 && watched < episodes;
                        total += 1;
                        if is_watching {
                            watching += 1;
                        }
                        if watched == 0 {
                            unwatched += 1;
                        }
                        if matches_filter(is_watching, watched, episodes) {
                            let mut p = base.clone();
                            p.episodes = episodes;
                            p.watched = watched;
                            p.progress = watched as f64 / episodes as f64;
                            p.watching = is_watching;
                            out.push(p);
                        }
                    }
                    let finished = total - watching - unwatched;
                    (out, total, watching, unwatched, finished)
                }
            } else {
                let scope = (source != 0).then_some(source);
                let rows = if catalog_view::merge_seasons(&self.db) {
                    self.db.catalog_shelf(scope)?
                } else {
                    self.db.catalog_season_shelf(scope)?
                };
                let images = self.db.catalog_images();
                let mut memo = PosterMemo::default();
                let mut total = 0i64;
                let mut watching = 0i64;
                let mut unwatched = 0i64;
                let mut out = Vec::new();
                for s in &rows {
                    let episodes = s.episodes.max(1);
                    let watched = s.watched;
                    let is_watching = watched > 0 && watched < episodes;
                    total += 1;
                    if is_watching {
                        watching += 1;
                    }
                    if watched == 0 {
                        unwatched += 1;
                    }
                    if matches_filter(is_watching, watched, episodes) {
                        out.push(memo.poster(&self.db, s, &images));
                    }
                }
                let finished = total - watching - unwatched;
                (out, total, watching, unwatched, finished)
            };

        match sort {
            LibrarySort::Recent => posters.sort_by_key(|p| !p.watching),
            LibrarySort::Name => posters.sort_by(|a, b| {
                a.initial
                    .cmp(&b.initial)
                    .then_with(|| a.title.cmp(&b.title))
            }),
            LibrarySort::Rating => posters.sort_by(|a, b| b.rating.total_cmp(&a.rating)),
        }

        const LETTERS: &[u8; 23] = b"ABCDEFGHJKLMNOPQRSTWXYZ";
        let mut first_by_letter: [Option<&str>; 23] = [None; 23];
        for p in &posters {
            let bytes = p.initial.as_bytes();
            if bytes.len() == 1
                && let Some(pos) = LETTERS.iter().position(|&b| b == bytes[0])
            {
                first_by_letter[pos].get_or_insert(p.id.as_str());
            }
        }
        let letters = LETTERS
            .iter()
            .zip(first_by_letter)
            .map(|(&byte, target)| LibraryLetter {
                letter: (byte as char).to_string(),
                target: target.unwrap_or_default().to_string(),
            })
            .collect();
        let filters = [
            ("all", LibraryFilter::All, total),
            ("watching", LibraryFilter::Watching, watching),
            ("unwatched", LibraryFilter::Unwatched, unwatched),
            ("finished", LibraryFilter::Finished, finished),
        ]
        .into_iter()
        .map(|(id, value, count)| LibraryFilterChip {
            id: id.into(),
            value,
            count,
        })
        .collect();
        let listing = LibraryListing {
            filters,
            empty: posters.is_empty(),
            posters,
            letters,
            total,
            watching,
            unwatched,
            finished,
            source_name: self
                .state
                .sources
                .iter()
                .find(|row| row.id == source)
                .map(|row| row.name.clone())
                .or_else(|| {
                    (source != 0 && !self.full_loaded).then(|| {
                        self.db
                            .sources()
                            .into_iter()
                            .find(|row| row.id == source)
                            .map(|row| row.name)
                            .unwrap_or_default()
                    })
                })
                .unwrap_or_default(),
        };
        if self.browse_sources.is_some()
            && let Ok(mut cache) = self.listing_cache.lock()
        {
            if cache.revision != self.state.browse_revision {
                cache.entries.clear();
                cache.revision = self.state.browse_revision;
            }
            if cache.entries.len() >= LISTING_CACHE_CAPACITY {
                cache.entries.clear();
            }
            cache.entries.insert(cache_key, listing.clone());
        }
        Ok(listing)
    }
}

fn unknown_source() -> CommandError {
    CommandError::new("unknown_source", "unknown library source")
}

fn unknown_file() -> CommandError {
    CommandError::new("unknown_file", "unknown library file")
}

/// A real TMDB episode may be numbered zero. Bound numeric input before arithmetic.
fn typed(text: &str) -> Option<i64> {
    text.trim()
        .parse()
        .ok()
        .filter(|number| (0..=u32::MAX as i64).contains(number))
}

impl LibraryEngine {
    /// Resolve poster `id` (or a root work matching one of its seasons).
    fn resolve_poster(&self, id: &str) -> Option<library::LibraryPoster> {
        self.state
            .posters
            .iter()
            .chain(self.state.recent.iter())
            .find(|p| p.id == id)
            .cloned()
            .or_else(|| {
                let parsed = erika_catalog::MediaId::parse(id).ok()?;
                let children = self.db.catalog_children(&parsed).ok()?;
                self.state
                    .posters
                    .iter()
                    .chain(self.state.recent.iter())
                    .find_map(|p| children.iter().any(|c| c.id.0 == p.id).then(|| p.clone()))
            })
    }

    /// Open poster `id`, from the home page when `home`.
    fn open_poster(&mut self, id: String, home: bool) -> Result<(), CommandError> {
        let show = match self.resolve_poster(&id) {
            Some(show) => show,
            None if !self.full_loaded => {
                self.load();
                self.resolve_poster(&id)
                    .ok_or_else(|| CommandError::new("unknown_show", "unknown library show"))?
            }
            None => return Err(CommandError::new("unknown_show", "unknown library show")),
        };
        let target = show.id.clone();
        self.state.show = show;
        self.state.opened = target.clone();
        library::emit::open_show(target, home);
        Ok(())
    }
}

impl library::Commands for LibraryEngine {
    fn catalog_fetch(
        &mut self,
        request: String,
        reference: library::CatalogReference,
        season: Option<i64>,
    ) -> Result<(), CommandError> {
        self.api_fetch(request, reference, season)
    }
    fn catalog_resolve(
        &mut self,
        request: String,
        file: i64,
        revision: i64,
        dry_run: bool,
    ) -> Result<(), CommandError> {
        self.api_resolve(request, file, revision, dry_run)
    }
    fn catalog_bind(
        &mut self,
        request: String,
        bindings: Vec<library::CatalogBinding>,
        preview: bool,
    ) -> Result<(), CommandError> {
        let batch = erika_store::catalog::CatalogBatch {
            bindings: catalog_api::input_bindings(bindings)?,
            ..Default::default()
        };
        self.api_apply(request, batch, preview)
    }
    fn catalog_unbind(
        &mut self,
        request: String,
        file: i64,
        revision: i64,
        preview: bool,
    ) -> Result<(), CommandError> {
        self.catalog_bind(
            request,
            vec![library::CatalogBinding {
                file,
                revision,
                decision: library::CatalogDecision::Blocked,
                items: vec![],
                evidence: "explicit unbind".into(),
            }],
            preview,
        )
    }
    fn catalog_bind_danmaku(
        &mut self,
        request: String,
        bindings: Vec<library::CatalogDanmaku>,
        preview: bool,
    ) -> Result<(), CommandError> {
        let batch = erika_store::catalog::CatalogBatch {
            danmaku: catalog_api::input_danmaku(bindings)?,
            ..Default::default()
        };
        self.api_apply(request, batch, preview)
    }
    fn catalog_map_provider(
        &mut self,
        request: String,
        mappings: Vec<library::CatalogMapping>,
        preview: bool,
    ) -> Result<(), CommandError> {
        let batch = erika_store::catalog::CatalogBatch {
            links: catalog_api::input_mappings(mappings)?,
            ..Default::default()
        };
        self.api_apply(request, batch, preview)
    }
    fn catalog_allow_auto(&mut self, file: i64, revision: i64) -> Result<(), CommandError> {
        let revision =
            u64::try_from(revision).map_err(|_| CommandError::new("invalid", "版本不能为负数"))?;
        self.db
            .catalog_allow_auto(file, revision)
            .map_err(catalog_api::store_error)?;
        self.load();
        library::emit::files_changed();
        Ok(())
    }
    fn catalog_undo(&mut self, change: String) -> Result<(), CommandError> {
        self.db
            .catalog_undo(&change)
            .map_err(catalog_api::store_error)?;
        self.load();
        library::emit::files_changed();
        Ok(())
    }
    fn open(&mut self, id: String) -> Result<(), CommandError> {
        self.with_current_session(|this| this.open_poster(id, false))
    }

    fn open_recent(&mut self, id: String) -> Result<(), CommandError> {
        self.with_current_session(|this| this.open_poster(id, true))
    }

    fn prefetch(&mut self, id: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            if let Some(show) = this.resolve_poster(&id) {
                library::emit::prefetch(show.id);
            }
            Ok(())
        })
    }

    fn close(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            this.state.opened.clear();
            Ok(())
        })
    }

    fn history_changed(&mut self) -> Result<(), CommandError> {
        if self.full_loaded {
            self.restore_saved_source_path();
            self.load();
        } else {
            self.load_recent_only();
        }
        self.sync_dirty();
        Ok(())
    }

    fn account_changed(&mut self, signed_in: bool) -> Result<(), CommandError> {
        if self.full_loaded {
            if signed_in {
                for source in self.db.sources() {
                    self.retry_sources.insert(source.id);
                    if self.busy.contains_key(&source.id) {
                        self.pending_rescan.insert(source.id);
                    } else {
                        self.start_matching(source.id);
                    }
                }
            }
            self.load();
        } else {
            if signed_in {
                for source in self.db.sources() {
                    self.retry_sources.insert(source.id);
                }
            }
            self.load_recent_only();
        }
        self.sync_dirty();
        Ok(())
    }

    fn add_folder(
        &mut self,
        folder: MediaSource,
        content: SourceContent,
    ) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            if cfg!(target_arch = "wasm32") {
                this.notify(LibraryNotice::CannotScan);
                return Ok(());
            }
            let (location, name) = if let Some(path) = bern::files::file_path(&folder.url) {
                if !path.is_dir() {
                    this.notify(LibraryNotice::FolderUnreadable);
                    return Ok(());
                }
                let location = MediaSource::file(&path).url;
                let name = path.file_name().map_or_else(
                    || path.display().to_string(),
                    |name| name.to_string_lossy().into_owned(),
                );
                (location, name)
            } else if is_local_folder_url(&folder.url) {
                if bern::files::list(&folder.url).is_err() {
                    this.notify(LibraryNotice::FolderUnreadable);
                    return Ok(());
                }
                let location = folder.url.clone();
                let name = bern::files::name(&folder.url)
                    .filter(|name| !name.is_empty())
                    .or_else(|| content_folder_name(&folder.url))
                    .unwrap_or_else(|| folder.url.clone());
                (location, name)
            } else {
                this.notify(LibraryNotice::FolderUnreadable);
                return Ok(());
            };
            if let Some(id) = this
                .db
                .add_source("folder", &name, &location, content_text(&content))
            {
                let session = this.current_task_session();
                this.announce.insert(id, session);
                this.retry_sources.insert(id);
                this.start_scan(id);
            }
            this.load();
            this.sync_dirty();
            Ok(())
        })
    }

    fn open_shared_mount(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            this.shared_request += 1;
            this.state.shared_prompt = true;
            this.state.shared_connecting = false;
            this.state.shared_error.clear();
            Ok(())
        })
    }

    fn cancel_shared_mount(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            this.shared_request += 1;
            this.state.shared_prompt = false;
            this.state.shared_connecting = false;
            this.state.shared_error.clear();
            Ok(())
        })
    }

    fn mount_shared(&mut self, name: String, address: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            if this.state.shared_connecting {
                return Ok(());
            }
            this.state.shared_prompt = true;
            this.state.shared_error.clear();
            let address = match shared::address(&address) {
                Ok(address) => address,
                Err(error) => {
                    this.state.shared_error = error;
                    return Ok(());
                }
            };
            let name = if name.trim().is_empty() {
                address.clone()
            } else {
                name.trim().to_owned()
            };
            this.shared_request += 1;
            let request = this.shared_request;
            let session = this.current_task_session();
            this.state.shared_connecting = true;
            in_background(&this.inbox, move |send| {
                let result = shared::fetch(&address);
                send(Done::SharedMount(session, request, name, address, result));
            });
            Ok(())
        })
    }

    fn open_remote_mount(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            this.remote_request += 1;
            this.state.remote_prompt = true;
            this.state.remote_connecting = false;
            this.state.remote_error.clear();
            this.state.remote_editing = 0;
            this.state.remote_name.clear();
            this.state.remote_address.clear();
            this.state.remote_has_token = false;
            Ok(())
        })
    }

    fn edit_remote(&mut self, source: i64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            let known = this
                .db
                .sources()
                .into_iter()
                .find(|known| known.id == source && known.kind == remote::KIND)
                .ok_or_else(unknown_source)?;
            this.remote_request += 1;
            this.state.remote_prompt = true;
            this.state.remote_connecting = false;
            this.state.remote_error.clear();
            this.state.remote_editing = source;
            this.state.remote_name = known.name;
            this.state.remote_address = known.location;
            this.state.remote_has_token = this.db.setting(&remote::token_setting(source)).is_some();
            Ok(())
        })
    }

    fn cancel_remote_mount(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            this.remote_request += 1;
            this.state.remote_prompt = false;
            this.state.remote_connecting = false;
            this.state.remote_error.clear();
            this.state.remote_editing = 0;
            Ok(())
        })
    }

    fn mount_remote(
        &mut self,
        name: String,
        address: String,
        token: String,
    ) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            if this.state.remote_connecting {
                return Ok(());
            }
            this.state.remote_prompt = true;
            this.state.remote_error.clear();
            let editing = this.state.remote_editing;
            let known = this
                .db
                .sources()
                .into_iter()
                .find(|known| editing > 0 && known.id == editing);
            let address = match (address.trim(), &known) {
                ("", Some(known)) => known.location.clone(),
                (address, _) => match erika_dandanplay::remote::address(address) {
                    Ok(address) => address,
                    Err(error) => {
                        this.state.remote_error = error;
                        return Ok(());
                    }
                },
            };
            if editing > 0
                && this.db.sources().iter().any(|other| {
                    other.id != editing && other.kind == remote::KIND && other.location == address
                })
            {
                this.state.remote_error = "这个地址已经挂载过了".into();
                return Ok(());
            }
            let name = match (name.trim(), &known) {
                ("", Some(known)) => known.name.clone(),
                ("", None) => address.clone(),
                (name, _) => name.to_owned(),
            };
            let token = match token.trim() {
                "" if editing > 0 => this
                    .db
                    .setting(&remote::token_setting(editing))
                    .unwrap_or_default(),
                token => token.to_owned(),
            };
            this.remote_request += 1;
            let request = this.remote_request;
            let session = this.current_task_session();
            this.state.remote_connecting = true;
            in_background(&this.inbox, move |send| {
                let result = remote::fetch(&address, &token);
                send(Done::RemoteMount(
                    session, request, editing, name, address, result,
                ));
            });
            Ok(())
        })
    }

    fn set_content(&mut self, source: i64, content: SourceContent) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            let known = this
                .db
                .sources()
                .into_iter()
                .find(|known| known.id == source)
                .ok_or_else(unknown_source)?;
            this.db.set_source_content(source, content_text(&content));
            this.notify(LibraryNotice::Retyped {
                name: known.name,
                content,
            });
            this.retry_sources.insert(source);
            if this.busy.contains_key(&source) {
                this.pending_rescan.insert(source);
            } else {
                this.start_matching(source);
            }
            this.load();
            Ok(())
        })
    }

    fn rescan(&mut self, source: i64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            this.ensure_full_loaded();
            if !this.db.sources().iter().any(|known| known.id == source) {
                return Err(unknown_source());
            }
            let session = this.current_task_session();
            this.announce.insert(source, session);
            this.retry_sources.insert(source);
            this.start_scan(source);
            this.load_status();
            Ok(())
        })
    }

    fn remove_source(&mut self, source: i64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            let known = this
                .db
                .sources()
                .into_iter()
                .find(|known| known.id == source)
                .ok_or_else(unknown_source)?;
            this.db.remove_source(source);
            #[cfg(not(target_arch = "wasm32"))]
            {
                this.scans.remove(&source);
                this.match_runs.remove(&source);
            }
            this.db.set_setting(&remote::token_setting(source), None);
            if this.saved_source_path().is_some_and(|(id, _)| id == source) {
                this.db.set_setting(LAST_SOURCE_PATH_SETTING, None);
            }
            this.busy.remove(&source);
            this.pending_rescan.remove(&source);
            this.retry_sources.remove(&source);
            this.next_retry_at.remove(&source);
            this.missing.remove(&source);
            this.notify(LibraryNotice::Removed { name: known.name });
            this.load();
            library::emit::files_changed();
            Ok(())
        })
    }

    fn open_source(&mut self, source: i64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            this.ensure_full_loaded();
            let sources = this.db.sources();
            if !sources.iter().any(|known| known.id == source) {
                return Err(unknown_source());
            }
            this.at = Some((source, Vec::new()));
            this.save_last_source_path();
            this.load_folder(&sources);
            Ok(())
        })
    }

    fn open_dir(&mut self, name: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            if let Some((_, path)) = this.at.as_mut() {
                path.push(name);
            }
            this.save_last_source_path();
            this.load_folder(&this.db.sources());
            Ok(())
        })
    }

    fn go_up(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            match this.at.as_mut() {
                Some((_, path)) if !path.is_empty() => {
                    path.pop();
                }
                _ => this.at = None,
            }
            this.save_last_source_path();
            this.load_folder(&this.db.sources());
            Ok(())
        })
    }

    fn go_to(&mut self, depth: i64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            if let Some((_, path)) = this.at.as_mut() {
                path.truncate(depth.max(0) as usize);
            }
            this.save_last_source_path();
            this.load_folder(&this.db.sources());
            Ok(())
        })
    }

    fn close_source(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            this.at = None;
            this.save_last_source_path();
            this.session = None;
            this.update_folder(&[], &[]);
            this.update_matching();
            Ok(())
        })
    }

    fn play_file(&mut self, key: i64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            // Re-read the address rather than trusting an earlier visible row.
            // Neither a provider episode nor a canonical binding is required.
            let entry = this
                .db
                .entries(None)
                .into_iter()
                .find(|entry| entry.key == key && entry.file.is_some())
                .ok_or_else(unknown_file)?;
            let source = this
                .db
                .sources()
                .into_iter()
                .find(|source| source.id == entry.source)
                .ok_or_else(unknown_file)?;
            let parts = root_of(&source)
                .and_then(|root| this.parts_of(&root, &entry.url))
                .unwrap_or_default();
            let title = this.name_of(&entry.url, &parts);
            library::emit::play_source(MediaSource::new(entry.url), title);
            Ok(())
        })
    }

    fn assign(&mut self, key: i64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            this.ensure_full_loaded();
            let (video, place) = this.video_of(key).ok_or_else(unknown_file)?;
            let words = names::search_words(&video.name);
            let session = Session::one(video, place);
            this.begin(session, words);
            this.update_matching();
            Ok(())
        })
    }

    fn unlink(&mut self, key: i64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            this.ensure_full_loaded();
            let (video, _) = this.video_of(key).ok_or_else(unknown_file)?;
            this.block_content(&video)?;
            this.notify(LibraryNotice::Unlinked);
            library::emit::files_changed();
            this.load();
            Ok(())
        })
    }

    fn match_folder(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            let keys: Vec<i64> = this
                .state
                .folder
                .files
                .iter()
                .map(|file| file.key)
                .collect();
            let found: Vec<(Video, String)> =
                keys.iter().filter_map(|key| this.video_of(*key)).collect();
            let videos: Vec<Video> = found.into_iter().map(|(video, _)| video).collect();
            if videos.is_empty() {
                return Ok(());
            }
            let place = this
                .state
                .folder
                .crumbs
                .iter()
                .map(|crumb| crumb.name.as_str())
                .collect::<Vec<_>>()
                .join(" › ");
            let words = names::search_words(&this.state.folder.title);
            let session = Session::folder(videos, place);
            this.begin(session, words);
            this.update_matching();
            Ok(())
        })
    }

    fn match_search(&mut self, text: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            this.search(text);
            this.update_matching();
            Ok(())
        })
    }

    fn match_work(&mut self, id: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            this.choose_work(id)?;
            this.update_matching();
            Ok(())
        })
    }

    fn match_season(&mut self, id: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            this.choose_season(id)?;
            this.update_matching();
            Ok(())
        })
    }

    fn match_by_order(&mut self, by_order: bool) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            this.with_matching_session(|session| session.by_order = by_order);
            Ok(())
        })
    }

    fn match_start(&mut self, text: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            if let Some(start) = typed(&text) {
                this.with_matching_session(|session| session.start = start);
            }
            Ok(())
        })
    }

    fn match_align(&mut self, text: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            if let Some(episode) = typed(&text) {
                this.with_matching_session(|session| session.align(episode));
            }
            Ok(())
        })
    }

    fn match_edit(&mut self, key: i64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            this.with_matching_session(|session| {
                session.editing = if session.editing == Some(key) {
                    None
                } else {
                    Some(key)
                }
            });
            Ok(())
        })
    }

    fn match_number(&mut self, key: i64, text: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            this.with_matching_session(|session| session.type_number(key, text));
            Ok(())
        })
    }

    fn match_toggle(&mut self, key: i64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            this.with_matching_session(|session| session.toggle(key));
            Ok(())
        })
    }

    fn match_odd(&mut self, only: bool) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            this.with_matching_session(|session| session.odd_only = only);
            Ok(())
        })
    }

    fn match_confirm(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            this.confirm_content()?;
            this.load();
            Ok(())
        })
    }

    fn match_unlink(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            if let Some(video) = this
                .session
                .as_ref()
                .filter(|s| s.single)
                .and_then(|s| s.videos.first())
            {
                this.block_content(video)?;
                this.notify(LibraryNotice::Unlinked);
                this.session = None;
                library::emit::files_changed();
            }
            this.load();
            Ok(())
        })
    }

    fn match_cancel(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            this.session = None;
            this.update_matching();
            Ok(())
        })
    }

    fn expire_notice(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            let _ = this.clear_expired_notice();
            Ok(())
        })
    }

    fn visit(&mut self) -> Result<(), CommandError> {
        let mut loaded_now = false;
        if !self.full_loaded {
            self.restore_saved_source_path();
            self.load();
            loaded_now = true;
        }
        if !self.initial_scan_started {
            self.initial_scan_started = true;
            for source in self.db.sources() {
                if !self.busy.contains_key(&source.id) {
                    self.start_scan(source.id);
                }
            }
            self.take_done();
            if !loaded_now {
                self.load_status();
            }
        }
        self.dirty.sync(&self.state);
        Ok(())
    }
}

impl library::Queries for LibraryEngine {
    fn catalog_files(&self, offset: i64, answer: Answer<Vec<library::LibraryFile>>) {
        let Ok(offset) = usize::try_from(offset) else {
            return answer.fail(CommandError::new(
                "invalid_offset",
                "Expected a non-negative offset",
            ));
        };
        let (browsing, folder_files) = if !bern::current_is_primary_session()
            && let Some(sid) = bern::current_session()
            && let Some(slot) = self.remote_sessions.get(&sid)
        {
            (slot.state.browsing, &slot.state.folder.files)
        } else {
            (self.state.browsing, &self.state.folder.files)
        };
        if !browsing && !self.full_loaded {
            let sources = self.db.sources();
            let entries = self.db.entries(None);
            let mut unmatched: Vec<LibraryFile> = Vec::new();
            for source in &sources {
                let root = root_of(source);
                for entry in entries.iter().filter(|entry| entry.source == source.id) {
                    let has_binding = entry.file.is_some_and(|file| {
                        self.db
                            .catalog_binding(file)
                            .ok()
                            .flatten()
                            .is_some_and(|binding| !binding.items.is_empty())
                    });
                    if has_binding {
                        continue;
                    }
                    let parts = root
                        .as_ref()
                        .and_then(|root| self.parts_of(root, &entry.url))
                        .unwrap_or_default();
                    let name = self.name_of(&entry.url, &parts);
                    let place = std::iter::once(source.name.as_str())
                        .chain(
                            parts
                                .iter()
                                .take(parts.len().saturating_sub(1))
                                .map(String::as_str),
                        )
                        .collect::<Vec<_>>()
                        .join(" › ");
                    unmatched.push(LibraryFile {
                        key: entry.key,
                        show: String::new(),
                        name,
                        note: if entry.file.is_some() {
                            FileNote::Unmatched
                        } else {
                            FileNote::Unreadable
                        },
                        matched: false,
                        readable: entry.file.is_some(),
                        place,
                    });
                }
            }
            return answer.ok(unmatched.into_iter().skip(offset).take(24).collect());
        }
        let files = if browsing {
            folder_files
        } else {
            &self.state.unmatched
        };
        answer.ok(files.iter().skip(offset).take(24).cloned().collect());
    }

    fn catalog_inspect(&self, file: i64, answer: Answer<library::CatalogInspection>) {
        answer.send(self.api_inspect(file));
    }
    fn catalog_media(&self, id: String, answer: Answer<library::CatalogNode>) {
        answer.send(self.api_media(&id));
    }
    fn catalog_children(&self, id: String, answer: Answer<Vec<library::CatalogNode>>) {
        answer.send(self.api_children(&id));
    }
    fn catalog_search(
        &self,
        kind: library::CatalogKind,
        text: String,
        year: Option<i64>,
        page: i64,
        answer: Answer<library::CatalogSearch>,
    ) {
        self.api_search(kind, text, year, page, answer);
    }
    fn catalog_job(&self, id: String, answer: Answer<library::CatalogJob>) {
        answer.send(self.api_job(&id));
    }
    fn catalog_receipt(&self, request: String, answer: Answer<library::CatalogReceipt>) {
        answer.send(self.api_receipt(&request));
    }
    fn browse(
        &self,
        source: i64,
        filter: LibraryFilter,
        sort: LibrarySort,
        answer: Answer<LibraryListing>,
    ) {
        answer.send(
            self.listing(source, filter, sort)
                .map_err(|e| CommandError::new(e.code, e.message)),
        );
    }
}

impl library::Engine for LibraryEngine {
    fn state(&self) -> &State {
        &self.state
    }

    fn session_state(&self, session_id: &str) -> Option<&library::SessionState> {
        self.remote_sessions.get(session_id).map(|slot| &slot.state)
    }

    fn session_opened(&mut self, session_id: &str) {
        if !bern::current_is_primary_session() && !self.remote_sessions.contains_key(session_id) {
            let slot = self.new_session_slot();
            self.remote_sessions.insert(session_id.to_string(), slot);
        }
    }

    fn session_closed(&mut self, session_id: &str) {
        self.remote_sessions.remove(session_id);
        self.dirty_sessions.remove(session_id);
    }

    fn take_dirty_sessions(&mut self) -> Option<Vec<String>> {
        Some(
            std::mem::take(&mut self.dirty_sessions)
                .into_iter()
                .collect(),
        )
    }

    fn take_dirty_fields(&mut self) -> Option<Vec<usize>> {
        let mut fields = self.dirty.take(&self.state);
        if !self.extra_dirty_fields.is_empty() {
            for idx in std::mem::take(&mut self.extra_dirty_fields) {
                if !fields.contains(&idx) {
                    fields.push(idx);
                }
            }
        }
        Some(fields)
    }

    fn quiet(&self) -> bool {
        self.quiet && self.dirty_sessions.is_empty() && self.extra_dirty_fields.is_empty()
    }

    /// Scans and requests come back; initial full load and source scans are
    /// deferred until the user visits the Library page (`visit`).
    fn wake(&mut self) {
        let mut notice_cleared = self.clear_expired_notice();
        let expired_sessions: Vec<String> = self
            .remote_sessions
            .iter()
            .filter(|(_, slot)| {
                slot.notice_at
                    .is_some_and(|at| at.elapsed() >= std::time::Duration::from_secs(3))
            })
            .map(|(sid, _)| sid.clone())
            .collect();
        for sid in expired_sessions {
            notice_cleared |= self.with_session(Some(&sid), |this| this.clear_expired_notice());
        }
        let had_done = self.take_done();
        let started_retries = self.run_due_retries();
        self.quiet = !notice_cleared && !had_done && !started_retries;
        if !self.quiet {
            self.dirty.sync(&self.state);
        }
    }
}
