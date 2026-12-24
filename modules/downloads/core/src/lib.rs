//! Downloads with librqbit (`erika-torrent`), as NipaPlay's downloader runs
//! them. The session starts on another thread as the app does, its tasks
//! resumed from the app's data; the page's clock reads their progress. A
//! magnet link or a .torrent file is read on another thread to list its
//! files, then added into the folder chosen, in a folder of its own if the
//! user likes. A finished download says so and, if the user wants, hands
//! its folder to the library; a video plays from its file once done and
//! streams while it downloads.

mod dirty;

use bern::{CommandError, media::MediaSource};
use erika_downloads_protocol::downloads::{
    self, AddProblem, AddSheet, DataSize, DownloadNotice, DownloadTab, DownloadTask, DownloadVideo,
    PreviewFile, SavePlace, State, field_index,
};
use erika_torrent::{AddOutcome, Preview, Task, TaskFile, TaskState};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// The settings kept: the folders downloaded into (newest first, one a
/// line), the one chosen, a folder per task, and joining the library.
const PLACES: &str = "downloads.places";
const PLACE: &str = "downloads.place";
const OWN_FOLDER: &str = "downloads.own_folder";
const TO_LIBRARY: &str = "downloads.to_library";
const SPEED_LIMIT_ENABLED: &str = "downloads.speed_limit_enabled";
const SPEED_LIMIT_MBPS: &str = "downloads.speed_limit_mbps";
const SCHEDULE_START: &str = "downloads.schedule_start";
const SCHEDULE_STOP: &str = "downloads.schedule_stop";
const SCHEDULES: &str = "downloads.schedules_v1";
const FINISHED: &str = "downloads.finished_v1";
const COMPLETED_CACHE: &str = "downloads.completed_v1";
/// Active (unfinished) download file/folder URLs persisted for the library
/// scanner so half-written `.mkv`/`.mp4` files are not hashed and locked as
/// unmatched before the torrent completes.
const ACTIVE_PATHS: &str = "downloads.active_v1";
/// How many folders the quick choice keeps, and files the sheet lists.
const MAX_PLACES: usize = 6;
const PREVIEW_FILES: usize = 30;
const DEFAULT_SPEED_LIMIT_MBPS: f64 = 5.0;
const MIN_SPEED_LIMIT_MBPS: f64 = 0.1;
const MAX_SPEED_LIMIT_MBPS: f64 = 1000.0;
/// Default scheduled start (02:00) and pause (07:00) in minutes since midnight.
const DEFAULT_SCHEDULE_START: i64 = 120;
const DEFAULT_SCHEDULE_STOP: i64 = 420;

/// Per-task scheduled download timing (start time and optional auto-pause time).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct TaskSchedule {
    /// UTC unix timestamp when the task should auto-start (`None` once started).
    start_at: Option<i64>,
    /// Local minute of day (`0..=1439`) shown as `HH:MM`.
    start_minute: i64,
    /// UTC unix timestamp when the task should auto-pause (`None` if disabled).
    stop_at: Option<i64>,
    /// Local minute of day (`0..=1439`) shown as `HH:MM` when `stop_at` is set.
    stop_minute: Option<i64>,
}

/// Schedule specification captured when the user submits `download_add`:
/// `(start_minute, optional_stop_minute)`.
type ScheduleSpec = (i64, Option<i64>);

/// What work on other threads came back with.
enum Done {
    Started(erika_torrent::Result<()>),
    /// A torrent read for the sheet: originating session, which reading, from what, and it.
    Read(Option<String>, u64, String, erika_torrent::Result<Preview>),
    /// A task added, for the originating session, the pending row it replaces,
    /// and any scheduled timing chosen when adding.
    Added(
        Option<String>,
        u64,
        Option<ScheduleSpec>,
        erika_torrent::Result<AddOutcome>,
    ),
}

/// Per-session state and sheet preview runtime isolated from the primary session.
struct SessionSlot {
    state: downloads::SessionState,
    preview: Option<(String, Preview)>,
    last_link: Option<String>,
    reading: u64,
}

/// A task being read and added, shown until librqbit has it.
struct Pending {
    key: u64,
    name: String,
}

pub struct DownloadsEngine {
    state: State,
    db: erika_store::Db,
    inbox: Arc<Mutex<Vec<Done>>>,
    checked_persisted: bool,
    starting: bool,
    started: bool,
    quiet: bool,
    dirty: dirty::DirtyTracker,
    tasks: Vec<Task>,
    /// Each task's files, read once its torrent is known.
    files: HashMap<usize, Vec<TaskFile>>,
    /// The torrent read in the sheet and where it came from.
    preview: Option<(String, Preview)>,
    /// The last valid link passed to `read_link`, so confirming `add("")` while
    /// preview is still loading (or timed out) can still enqueue that link.
    last_link: Option<String>,
    reading: u64,
    place: PathBuf,
    places: Vec<PathBuf>,
    own_folder: bool,
    default_schedule_start: i64,
    default_schedule_stop: i64,
    /// Per-task scheduled start/pause entries keyed by torrent `info_hash`.
    schedules: BTreeMap<String, TaskSchedule>,
    pending: Vec<Pending>,
    next_pending: u64,
    /// The downloads seen finished; persisted in SQLite so completed tasks
    /// never re-trigger `download_finished` or force librqbit startup on cold boot.
    finished: HashSet<String>,
    /// Info hashes present in `session.json` before librqbit started; tasks that
    /// finish hash-verification on startup without downloading stay silent.
    startup_hashes: HashSet<String>,
    /// Last serialized completed snapshot saved to SQLite, to skip redundant writes.
    completed_snapshot: String,
    /// Last serialized active (unfinished) paths saved to SQLite.
    active_snapshot: String,
    /// True when `session.json` could not be read at startup, so we fall back
    /// to suppressing already-finished tasks seen on the first read.
    startup_unknown: bool,
    /// Deferred forget/delete operations requested while librqbit was not started yet:
    /// `(info_hash, delete_files)`.
    pending_removals: Vec<(String, bool)>,
    seen: bool,
    remote_sessions: BTreeMap<String, SessionSlot>,
    dirty_sessions: BTreeSet<String>,
    extra_dirty_fields: BTreeSet<usize>,
    active_session: Option<String>,
    places_stale: bool,
}

fn escape_field(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            other => out.push(other),
        }
    }
    out
}

fn unescape_field(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('\\') => out.push('\\'),
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn serialize_completed(tasks: &[Task], files: &HashMap<usize, Vec<TaskFile>>) -> String {
    let mut out = String::new();
    for task in tasks.iter().filter(|t| t.finished) {
        out.push_str(&format!(
            "T\t{}\t{}\t{}\t{}\t{}\n",
            task.id,
            escape_field(&task.info_hash),
            task.total,
            escape_field(&task.name),
            escape_field(&task.folder.to_string_lossy()),
        ));
        if let Some(list) = files.get(&task.id) {
            for file in list {
                out.push_str(&format!(
                    "F\t{}\t{}\t{}\n",
                    file.index,
                    file.length,
                    escape_field(&file.path),
                ));
            }
        }
    }
    out
}

fn deserialize_completed(text: &str) -> (Vec<Task>, HashMap<usize, Vec<TaskFile>>) {
    let mut tasks = Vec::new();
    let mut files: HashMap<usize, Vec<TaskFile>> = HashMap::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        match parts.as_slice() {
            ["T", id, info_hash, total, name, folder] => {
                if let (Ok(id), Ok(total)) = (id.parse::<usize>(), total.parse::<u64>()) {
                    tasks.push(Task {
                        id,
                        info_hash: unescape_field(info_hash),
                        name: unescape_field(name),
                        folder: PathBuf::from(unescape_field(folder)),
                        state: TaskState::Paused,
                        progress: total,
                        total,
                        uploaded: 0,
                        fetched: 0,
                        finished: true,
                        down: 0.0,
                        up: 0.0,
                        error: None,
                    });
                }
            }
            ["F", index, length, path] => {
                if let (Some(current), Ok(index), Ok(length)) =
                    (tasks.last(), index.parse::<usize>(), length.parse::<u64>())
                {
                    files.entry(current.id).or_default().push(TaskFile {
                        index,
                        path: unescape_field(path),
                        length,
                    });
                }
            }
            _ => {}
        }
    }
    (tasks, files)
}

fn sanitize_speed_limit(mbps: f64) -> f64 {
    if !mbps.is_finite() {
        return DEFAULT_SPEED_LIMIT_MBPS;
    }
    let clamped = mbps.clamp(MIN_SPEED_LIMIT_MBPS, MAX_SPEED_LIMIT_MBPS);
    (clamped * 10.0).round() / 10.0
}

fn speed_limit_bps(enabled: bool, mbps: f64) -> Option<u32> {
    if !enabled {
        return None;
    }
    let bytes = (sanitize_speed_limit(mbps) * 1_048_576.0).round() as u64;
    Some(bytes.clamp(16_384, u32::MAX as u64) as u32)
}

fn format_minute(minute: i64) -> String {
    let clamped = minute.clamp(0, 1439);
    format!("{:02}:{:02}", clamped / 60, clamped % 60)
}

/// Next local wall-clock occurrence of `minute_of_day` (`0..=1439`) strictly
/// after `now_unix`, returned as a UTC unix timestamp.
fn next_occurrence_unix(now_unix: i64, offset_secs: i64, minute_of_day: i64) -> i64 {
    const DAY: i64 = 86_400;
    let minute = minute_of_day.clamp(0, 1439);
    let target_secs = minute * 60;
    let now_local = now_unix + offset_secs;
    let day_start_local = now_local.div_euclid(DAY) * DAY;
    let mut candidate_local = day_start_local + target_secs;
    if candidate_local <= now_local {
        candidate_local += DAY;
    }
    candidate_local - offset_secs
}

fn build_schedule(
    now_unix: i64,
    offset_secs: i64,
    start_minute: i64,
    stop_minute: Option<i64>,
) -> TaskSchedule {
    let start_minute = start_minute.clamp(0, 1439);
    let start_at = next_occurrence_unix(now_unix, offset_secs, start_minute);
    let (stop_at, stop_minute) = match stop_minute {
        Some(minute) => {
            let minute = minute.clamp(0, 1439);
            (
                Some(next_occurrence_unix(start_at, offset_secs, minute)),
                Some(minute),
            )
        }
        None => (None, None),
    };
    TaskSchedule {
        start_at: Some(start_at),
        start_minute,
        stop_at,
        stop_minute,
    }
}

fn serialize_schedules(schedules: &BTreeMap<String, TaskSchedule>) -> String {
    let opt = |value: Option<i64>| value.map_or_else(|| "-".to_string(), |v| v.to_string());
    let mut out = String::new();
    for (hash, entry) in schedules {
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\n",
            escape_field(hash),
            opt(entry.start_at),
            entry.start_minute.clamp(0, 1439),
            opt(entry.stop_at),
            opt(entry.stop_minute),
        ));
    }
    out
}

fn deserialize_schedules(text: &str) -> BTreeMap<String, TaskSchedule> {
    let parse_opt = |raw: &str| -> Option<Option<i64>> {
        if raw == "-" {
            Some(None)
        } else {
            raw.parse::<i64>().ok().map(Some)
        }
    };
    let mut out = BTreeMap::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        let [hash, start_at, start_min, stop_at, stop_min] = parts.as_slice() else {
            continue;
        };
        let hash = unescape_field(hash);
        if hash.is_empty() {
            continue;
        }
        let (Some(start_at), Ok(start_minute), Some(stop_at), Some(stop_minute)) = (
            parse_opt(start_at),
            start_min.parse::<i64>(),
            parse_opt(stop_at),
            parse_opt(stop_min),
        ) else {
            continue;
        };
        if start_at.is_none() && stop_at.is_none() {
            continue;
        }
        out.insert(
            hash,
            TaskSchedule {
                start_at,
                start_minute: start_minute.clamp(0, 1439),
                stop_at,
                stop_minute: stop_minute.map(|m| m.clamp(0, 1439)),
            },
        );
    }
    out
}

/// Run `work` on another thread; its result waits in `inbox` and the engine
/// is woken to take it. The browser has no threads and tests want the work
/// done before they look: there it runs at once.
fn in_background(inbox: &Arc<Mutex<Vec<Done>>>, work: impl FnOnce() -> Done + Send + 'static) {
    let inbox = Arc::clone(inbox);
    let waker = bern::wake::waker();
    let run = move || {
        let done = work();
        inbox
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(done);
        if let Some(waker) = waker {
            waker.wake();
        }
    };
    if cfg!(any(target_arch = "wasm32", test)) {
        run();
    } else {
        std::thread::spawn(run);
    }
}

/// Where downloads go until the user picks: the user's Downloads folder on
/// a computer, where people look for them; elsewhere the app's data.
#[cfg(target_arch = "wasm32")]
fn default_place() -> PathBuf {
    PathBuf::from("downloads")
}

#[cfg(not(target_arch = "wasm32"))]
fn default_place() -> PathBuf {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    match home
        .map(|home| home.join("Downloads"))
        .filter(|downloads| downloads.is_dir())
    {
        Some(downloads) => downloads.join("Erika"),
        None => bern::storage::data_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("downloads"),
    }
}

/// A size as the rows write it.
fn data_size(bytes: u64) -> DataSize {
    const KB: f64 = 1024.0;
    let bytes = bytes as f64;
    let tenth = |value: f64| (value * 10.0).round() / 10.0;
    match bytes {
        0.0 => DataSize::Unknown,
        _ if bytes < KB * KB => DataSize::Kilobytes {
            kilobytes: (bytes / KB).ceil(),
        },
        _ if bytes < KB * KB * KB => DataSize::Megabytes {
            megabytes: (bytes / KB / KB).round(),
        },
        _ => DataSize::Gigabytes {
            gigabytes: tenth(bytes / KB / KB / KB),
        },
    }
}

fn unknown_task() -> CommandError {
    CommandError::new("unknown_task", "unknown download")
}

/// The name a magnet link gives its torrent (`dn`), if any.
fn magnet_name(link: &str) -> String {
    link.split(['?', '&'])
        .find_map(|part| part.strip_prefix("dn="))
        .map(|name| {
            let name = name.replace('+', " ");
            let bytes = name.as_bytes();
            let mut decoded = Vec::with_capacity(bytes.len());
            let mut at = 0;
            while at < bytes.len() {
                match (
                    bytes[at],
                    bytes.get(at + 1..at + 3).and_then(|hex| {
                        u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()
                    }),
                ) {
                    (b'%', Some(byte)) => {
                        decoded.push(byte);
                        at += 3;
                    }
                    (byte, _) => {
                        decoded.push(byte);
                        at += 1;
                    }
                }
            }
            String::from_utf8_lossy(&decoded).into_owned()
        })
        .unwrap_or_default()
}

impl Default for DownloadsEngine {
    fn default() -> Self {
        let db = erika_store::Db::open();
        let places: Vec<PathBuf> = db
            .setting(PLACES)
            .map(|text| {
                text.lines()
                    .filter(|line| !line.is_empty())
                    .map(PathBuf::from)
                    .collect()
            })
            .unwrap_or_default();
        let place = db
            .setting(PLACE)
            .map(PathBuf::from)
            .unwrap_or_else(default_place);
        let own_folder = db.setting(OWN_FOLDER).is_none_or(|on| on == "1");
        let to_library = db.setting(TO_LIBRARY).is_none_or(|on| on == "1");
        let speed_limit_enabled = db.setting(SPEED_LIMIT_ENABLED).is_some_and(|on| on == "1");
        let speed_limit_mbps = db
            .setting(SPEED_LIMIT_MBPS)
            .and_then(|raw| raw.parse::<f64>().ok())
            .map(sanitize_speed_limit)
            .unwrap_or(DEFAULT_SPEED_LIMIT_MBPS);
        let default_schedule_start = db
            .setting(SCHEDULE_START)
            .and_then(|raw| raw.parse::<i64>().ok())
            .map(|m| m.clamp(0, 1439))
            .unwrap_or(DEFAULT_SCHEDULE_START);
        let default_schedule_stop = db
            .setting(SCHEDULE_STOP)
            .and_then(|raw| raw.parse::<i64>().ok())
            .map(|m| m.clamp(0, 1439))
            .unwrap_or(DEFAULT_SCHEDULE_STOP);
        erika_torrent::set_download_limit(speed_limit_bps(speed_limit_enabled, speed_limit_mbps));
        let mut schedules = db
            .setting(SCHEDULES)
            .map(|raw| deserialize_schedules(&raw))
            .unwrap_or_default();
        let state = State {
            tab: DownloadTab::Active,
            active: Vec::new(),
            completed: Vec::new(),
            active_count: 0,
            completed_count: 0,
            running: false,
            available: erika_torrent::available() && bern::storage::data_dir().is_some(),
            adding: AddSheet {
                open: false,
                reading: false,
                read: false,
                name: String::new(),
                size: DataSize::Unknown,
                file_count: 0,
                files: Vec::new(),
                more_files: 0,
                folder_name: String::new(),
                place: String::new(),
                places: Vec::new(),
                has_places: false,
                own_folder,
                scheduled: false,
                schedule_start: default_schedule_start,
                schedule_stop_enabled: false,
                schedule_stop: default_schedule_stop,
                problem: None,
            },
            deleting: 0,
            deleting_title: String::new(),
            to_library,
            speed_limit_enabled,
            speed_limit_mbps,
            has_scheduled: false,
            notice: None,
            notice_revision: 0,
        };
        let finished: HashSet<String> = db
            .setting(FINISHED)
            .map(|text| {
                text.lines()
                    .filter(|line| !line.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        schedules.retain(|hash, _| !finished.contains(hash));
        let completed_snapshot = db.setting(COMPLETED_CACHE).unwrap_or_default();
        let active_snapshot = db.setting(ACTIVE_PATHS).unwrap_or_default();
        let (mut cached_tasks, mut cached_files) = deserialize_completed(&completed_snapshot);
        if let Some((session, _)) = Self::session_paths()
            && let Some(persisted) = erika_torrent::persisted_torrents(&session)
        {
            let present: HashSet<&str> = persisted.iter().map(|(h, _)| h.as_str()).collect();
            cached_tasks.retain(|t| present.contains(t.info_hash.as_str()));
            let ids: HashSet<usize> = cached_tasks.iter().map(|t| t.id).collect();
            cached_files.retain(|id, _| ids.contains(id));
            schedules.retain(|hash, _| present.contains(hash.as_str()));
        }
        let dirty = dirty::DirtyTracker::new(&state);
        let mut engine = Self {
            state,
            db,
            inbox: Arc::default(),
            checked_persisted: false,
            starting: false,
            started: false,
            quiet: false,
            dirty,
            tasks: cached_tasks,
            files: cached_files,
            preview: None,
            last_link: None,
            reading: 0,
            place,
            places,
            own_folder,
            default_schedule_start,
            default_schedule_stop,
            schedules,
            pending: Vec::new(),
            next_pending: 1,
            finished,
            startup_hashes: HashSet::new(),
            completed_snapshot,
            active_snapshot,
            startup_unknown: false,
            pending_removals: Vec::new(),
            seen: false,
            remote_sessions: BTreeMap::new(),
            dirty_sessions: BTreeSet::new(),
            extra_dirty_fields: BTreeSet::new(),
            active_session: None,
            places_stale: false,
        };
        engine.refresh();
        engine.dirty = dirty::DirtyTracker::new(&engine.state);
        engine
    }
}

impl DownloadsEngine {
    fn fill_sheet_places(sheet: &mut AddSheet, place: &Path, places: &[PathBuf], own_folder: bool) {
        sheet.place = place.display().to_string();
        sheet.places = places
            .iter()
            .enumerate()
            .map(|(id, p)| SavePlace {
                id: id as i64,
                name: p.file_name().map_or_else(
                    || p.display().to_string(),
                    |name| name.to_string_lossy().into_owned(),
                ),
                path: p.display().to_string(),
                chosen: p == place,
            })
            .collect();
        sheet.has_places = places.len() > 1 || places.first().is_some_and(|p| p != place);
        sheet.own_folder = own_folder;
    }

    fn new_session_slot(&self) -> SessionSlot {
        let mut adding = AddSheet {
            open: false,
            reading: false,
            read: false,
            name: String::new(),
            size: DataSize::Unknown,
            file_count: 0,
            files: Vec::new(),
            more_files: 0,
            folder_name: String::new(),
            place: String::new(),
            places: Vec::new(),
            has_places: false,
            own_folder: self.own_folder,
            scheduled: false,
            schedule_start: self.default_schedule_start,
            schedule_stop_enabled: false,
            schedule_stop: self.default_schedule_stop,
            problem: None,
        };
        Self::fill_sheet_places(&mut adding, &self.place, &self.places, self.own_folder);
        SessionSlot {
            state: downloads::SessionState {
                tab: DownloadTab::Active,
                adding,
                deleting: 0,
                deleting_title: String::new(),
                notice: None,
                notice_revision: 0,
            },
            preview: None,
            last_link: None,
            reading: 0,
        }
    }

    fn swap_session_slot(&mut self, slot: &mut SessionSlot) {
        let downloads::SessionState {
            tab,
            adding,
            deleting,
            deleting_title,
            notice,
            notice_revision,
        } = &mut slot.state;
        std::mem::swap(&mut self.state.tab, tab);
        std::mem::swap(&mut self.state.adding, adding);
        std::mem::swap(&mut self.state.deleting, deleting);
        std::mem::swap(&mut self.state.deleting_title, deleting_title);
        std::mem::swap(&mut self.state.notice, notice);
        std::mem::swap(&mut self.state.notice_revision, notice_revision);
        std::mem::swap(&mut self.preview, &mut slot.preview);
        std::mem::swap(&mut self.last_link, &mut slot.last_link);
        std::mem::swap(&mut self.reading, &mut slot.reading);
    }

    fn record_session_diff(
        &mut self,
        session_id: &str,
        before: &downloads::SessionState,
        after: &downloads::SessionState,
    ) {
        let downloads::SessionState {
            tab,
            adding,
            deleting,
            deleting_title,
            notice,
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
        diff!(tab, field_index::TAB);
        diff!(adding, field_index::ADDING);
        diff!(deleting, field_index::DELETING);
        diff!(deleting_title, field_index::DELETING_TITLE);
        diff!(notice, field_index::NOTICE);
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

    fn current_task_session(&self) -> Option<String> {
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
            if std::mem::take(&mut self.places_stale) {
                self.sync_all_session_places(Some(sid));
            }
            self.dirty.sync(&self.state);
        }
        result
    }

    fn sync_all_session_places(&mut self, skip_remote: Option<&str>) {
        if self.active_session.is_some() {
            self.places_stale = true;
            return;
        }
        Self::fill_sheet_places(
            &mut self.state.adding,
            &self.place,
            &self.places,
            self.own_folder,
        );
        let place = self.place.clone();
        let places = self.places.clone();
        let own_folder = self.own_folder;
        for (sid, slot) in &mut self.remote_sessions {
            if skip_remote == Some(sid.as_str()) {
                continue;
            }
            let before = slot.state.adding.clone();
            Self::fill_sheet_places(&mut slot.state.adding, &place, &places, own_folder);
            if slot.state.adding != before {
                self.dirty_sessions.insert(sid.clone());
                self.extra_dirty_fields.insert(field_index::ADDING);
            }
        }
    }

    fn notify(&mut self, notice: DownloadNotice) {
        self.state.notice = Some(notice);
        self.state.notice_revision += 1;
    }

    fn save_places(&self) {
        let text: Vec<String> = self
            .places
            .iter()
            .map(|place| place.display().to_string())
            .collect();
        self.db.set_setting(PLACES, Some(&text.join("\n")));
        self.db
            .set_setting(PLACE, Some(&self.place.display().to_string()));
    }

    /// Download into `place` from now on, and keep it among the choices.
    fn choose(&mut self, place: PathBuf) {
        self.places.retain(|known| *known != place);
        self.places.insert(0, place.clone());
        self.places.truncate(MAX_PLACES);
        self.place = place;
        self.save_places();
    }

    fn task(&self, id: i64) -> Option<&Task> {
        self.tasks.iter().find(|task| task.id as i64 + 1 == id)
    }

    /// The folder a finished task joins the library by: the folder chosen
    /// for it, which holds its own folder, or its own.
    fn library_folder(&self, task: &Task) -> PathBuf {
        std::iter::once(&self.place)
            .chain(self.places.iter())
            .find(|place| task.folder.starts_with(place))
            .cloned()
            .unwrap_or_else(|| task.folder.clone())
    }

    fn save_finished(&self) {
        let mut hashes: Vec<&str> = self.finished.iter().map(String::as_str).collect();
        hashes.sort_unstable();
        self.db.set_setting(FINISHED, Some(&hashes.join("\n")));
    }

    fn save_schedules(&self) {
        let encoded = serialize_schedules(&self.schedules);
        self.db.set_setting(
            SCHEDULES,
            (!encoded.is_empty()).then_some(encoded.as_str()),
        );
    }

    /// Evaluate all pending per-task schedules against `now_unix`, starting
    /// tasks whose start time has arrived and pausing tasks whose stop time
    /// has been reached.
    fn process_schedules(&mut self, now_unix: i64) -> bool {
        if self.schedules.is_empty() {
            return false;
        }
        let mut schedules_changed = false;
        let mut need_start = false;
        let mut mutated = false;
        let hashes: Vec<String> = self.schedules.keys().cloned().collect();
        for hash in hashes {
            if self.finished.contains(&hash) {
                self.schedules.remove(&hash);
                schedules_changed = true;
                continue;
            }
            let task = self.tasks.iter().find(|t| t.info_hash == hash).cloned();
            if self.started {
                match &task {
                    None => {
                        self.schedules.remove(&hash);
                        schedules_changed = true;
                        continue;
                    }
                    Some(t) if t.finished => {
                        self.schedules.remove(&hash);
                        schedules_changed = true;
                        continue;
                    }
                    Some(_) => {}
                }
            }
            let Some(mut schedule) = self.schedules.get(&hash).copied() else {
                continue;
            };
            if let Some(stop_at) = schedule.stop_at
                && now_unix >= stop_at
            {
                self.schedules.remove(&hash);
                schedules_changed = true;
                if self.started
                    && let Some(task) = task
                    && !task.finished
                    && matches!(task.state, TaskState::Live | TaskState::Initializing)
                {
                    let notice = match erika_torrent::pause(task.id) {
                        Ok(()) => DownloadNotice::SchedulePaused {
                            title: task.name.clone(),
                        },
                        Err(detail) => DownloadNotice::Failed { detail },
                    };
                    self.notify(notice);
                    mutated = true;
                }
                continue;
            }
            if let Some(start_at) = schedule.start_at
                && now_unix >= start_at
            {
                if !self.started {
                    need_start = true;
                    continue;
                }
                if let Some(task) = task {
                    if !task.finished && task.state == TaskState::Initializing {
                        continue;
                    }
                    schedule.start_at = None;
                    if schedule.stop_at.is_none() {
                        self.schedules.remove(&hash);
                    } else {
                        self.schedules.insert(hash.clone(), schedule);
                    }
                    schedules_changed = true;
                    if !task.finished && task.state == TaskState::Paused {
                        let notice = match erika_torrent::resume(task.id) {
                            Ok(()) => DownloadNotice::ScheduleStarted {
                                title: task.name.clone(),
                            },
                            Err(detail) => DownloadNotice::Failed { detail },
                        };
                        self.notify(notice);
                        mutated = true;
                    }
                }
            }
        }
        if schedules_changed {
            self.save_schedules();
        }
        if need_start {
            self.ensure_started();
        }
        if mutated && self.started {
            self.read_tasks();
        }
        schedules_changed || need_start || mutated
    }

    fn save_completed_cache(&mut self) {
        let encoded = serialize_completed(&self.tasks, &self.files);
        if encoded != self.completed_snapshot {
            self.completed_snapshot = encoded;
            self.db
                .set_setting(COMPLETED_CACHE, Some(&self.completed_snapshot));
        }
    }

    /// Persist file/folder URLs of all unfinished downloads so the library
    /// scanner skips in-progress files until they finish.
    fn save_active_paths(&mut self) {
        let mut lines: Vec<String> = Vec::new();
        for task in self.tasks.iter().filter(|t| !t.finished) {
            let root = self.library_folder(task);
            if task.folder != root && !task.folder.as_os_str().is_empty() {
                lines.push(format!("D\t{}", MediaSource::file(&task.folder).url));
            }
            if let Some(files) = self.files.get(&task.id) {
                for file in files.iter().filter(|f| f.is_video()) {
                    let path = task.folder.join(&file.path);
                    lines.push(format!("F\t{}", MediaSource::file(&path).url));
                }
            }
        }
        lines.sort_unstable();
        lines.dedup();
        let encoded = lines.join("\n");
        if encoded != self.active_snapshot {
            self.active_snapshot = encoded;
            self.db.set_setting(
                ACTIVE_PATHS,
                (!self.active_snapshot.is_empty()).then_some(self.active_snapshot.as_str()),
            );
        }
    }

    /// The tasks as librqbit has them now; a download finished since the
    /// last look is announced and, if wanted, joins the library.
    fn read_tasks(&mut self) {
        if !self.started {
            return;
        }
        let mut tasks = erika_torrent::tasks();
        if !self.pending_removals.is_empty() {
            let pending = std::mem::take(&mut self.pending_removals);
            let mut mutated = false;
            for (info_hash, delete_files) in pending {
                if let Some(task) = tasks.iter().find(|t| t.info_hash == info_hash) {
                    let result = if delete_files {
                        erika_torrent::delete(task.id)
                    } else {
                        erika_torrent::forget(task.id)
                    };
                    if let Err(detail) = result {
                        self.notify(DownloadNotice::Failed { detail });
                    }
                    mutated = true;
                }
            }
            if mutated {
                tasks = erika_torrent::tasks();
            }
        }
        for task in &tasks {
            if task.total > 0 && !self.files.contains_key(&task.id) {
                let files = erika_torrent::files(task.id);
                if !files.is_empty() {
                    self.files.insert(task.id, files);
                }
            }
        }
        self.apply_tasks(tasks);
    }

    /// Reconcile a fresh snapshot of tasks, update active-path exclusions first,
    /// then announce any newly finished tasks to the UI and library.
    fn apply_tasks(&mut self, tasks: Vec<Task>) {
        self.tasks = tasks;
        self.files
            .retain(|id, _| self.tasks.iter().any(|task| task.id == *id));
        for task in &self.tasks {
            // A restored task that enters Live while incomplete or downloads
            // any bytes in this session is an active download, not a silent
            // hash-check of an already-completed file.
            if !task.finished && (task.state == TaskState::Live || task.fetched > 0) {
                self.startup_hashes.remove(&task.info_hash);
            }
        }
        let done: Vec<Task> = self
            .tasks
            .iter()
            .filter(|task| task.finished && !self.finished.contains(&task.info_hash))
            .cloned()
            .collect();
        // Publish updated active-download exclusions before emitting `finished`,
        // so the immediate library scan sees the completed files right away.
        self.save_active_paths();
        let mut finished_changed = false;
        let first_unknown_read = self.startup_unknown && !self.seen;
        for task in done {
            self.finished.insert(task.info_hash.clone());
            finished_changed = true;
            let was_startup = self.startup_hashes.remove(&task.info_hash);
            let silent_preexisting = (was_startup || first_unknown_read) && task.fetched == 0;
            if !silent_preexisting {
                self.notify(DownloadNotice::Finished {
                    title: task.name.clone(),
                });
                if self.state.to_library {
                    downloads::emit::finished(MediaSource::file(self.library_folder(&task)));
                }
            }
        }
        self.seen = true;
        let mut schedules_changed = false;
        for hash in &self.finished {
            if self.schedules.remove(hash).is_some() {
                schedules_changed = true;
            }
        }
        if schedules_changed {
            self.save_schedules();
        }
        if finished_changed {
            self.save_finished();
        }
        self.save_completed_cache();
    }

    fn row(&self, task: &Task) -> DownloadTask {
        let files = self
            .files
            .get(&task.id)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let videos: Vec<DownloadVideo> = files
            .iter()
            .filter(|file| file.is_video())
            .map(|file| DownloadVideo {
                index: file.index as i64,
                name: file.name().to_string(),
            })
            .collect();
        let progress = if task.total > 0 {
            (task.progress as f64 / task.total as f64).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let tenth = |value: f64| (value * 10.0).round() / 10.0;
        let schedule = (!task.finished)
            .then(|| self.schedules.get(&task.info_hash))
            .flatten();
        let waiting_schedule = schedule.is_some_and(|s| s.start_at.is_some())
            && matches!(task.state, TaskState::Paused | TaskState::Initializing);
        let schedule_start = schedule
            .filter(|s| s.start_at.is_some())
            .map(|s| format_minute(s.start_minute))
            .unwrap_or_default();
        let schedule_stop = schedule
            .and_then(|s| s.stop_at.and(s.stop_minute))
            .map(format_minute)
            .unwrap_or_default();
        DownloadTask {
            id: task.id as i64 + 1,
            title: task.name.clone(),
            fetching: !waiting_schedule && task.total == 0 && task.state == TaskState::Initializing,
            size: data_size(task.total),
            progress: if task.finished { 1.0 } else { progress },
            percent: if task.finished {
                100
            } else {
                (progress * 100.0).floor() as i64
            },
            speed: tenth(task.down),
            upload: tenth(task.up),
            running: !task.finished
                && !waiting_schedule
                && matches!(task.state, TaskState::Live | TaskState::Initializing),
            completed: task.finished,
            failed: task.state == TaskState::Error,
            error: task.error.clone().unwrap_or_default(),
            first: false,
            first_video: videos.first().map_or(0, |video| video.index),
            playable: !videos.is_empty(),
            single: videos.len() == 1,
            videos,
            folder: task.folder.display().to_string(),
            scheduled: schedule.is_some(),
            waiting_schedule,
            schedule_start,
            schedule_stop,
        }
    }

    /// The page as the tasks, the sheet and the settings stand.
    fn refresh(&mut self) {
        let mut active: Vec<DownloadTask> = self
            .pending
            .iter()
            .map(|pending| DownloadTask {
                id: -(pending.key as i64),
                title: pending.name.clone(),
                fetching: true,
                size: DataSize::Unknown,
                progress: 0.0,
                percent: 0,
                speed: 0.0,
                upload: 0.0,
                running: true,
                completed: false,
                failed: false,
                error: String::new(),
                first: false,
                videos: Vec::new(),
                playable: false,
                single: false,
                first_video: 0,
                folder: String::new(),
                scheduled: false,
                waiting_schedule: false,
                schedule_start: String::new(),
                schedule_stop: String::new(),
            })
            .collect();
        active.extend(
            self.tasks
                .iter()
                .filter(|task| !task.finished)
                .map(|task| self.row(task)),
        );
        let mut completed: Vec<DownloadTask> = self
            .tasks
            .iter()
            .filter(|task| task.finished)
            .map(|task| self.row(task))
            .collect();
        completed.reverse();
        for rows in [&mut active, &mut completed] {
            if let Some(first) = rows.first_mut() {
                first.first = true;
            }
        }
        let any_reading = self.state.adding.reading
            || self
                .remote_sessions
                .values()
                .any(|slot| slot.state.adding.reading);
        self.state.active_count = active.len() as i64;
        self.state.completed_count = completed.len() as i64;
        self.state.running = active.iter().any(|task| task.running) || any_reading;
        self.state.has_scheduled = !self.schedules.is_empty();
        self.state.active = active;
        self.state.completed = completed;

        let sheet = &mut self.state.adding;
        Self::fill_sheet_places(sheet, &self.place, &self.places, self.own_folder);
        match &self.preview {
            Some((_, preview)) => {
                sheet.read = true;
                sheet.name = preview.name.clone();
                sheet.size = data_size(preview.total);
                sheet.file_count = preview.files.len() as i64;
                sheet.files = preview
                    .files
                    .iter()
                    .take(PREVIEW_FILES)
                    .map(|file| PreviewFile {
                        index: file.index as i64,
                        name: file.path.clone(),
                        size: data_size(file.length),
                    })
                    .collect();
                sheet.more_files = preview.files.len().saturating_sub(PREVIEW_FILES) as i64;
                sheet.folder_name = preview.folder_name.clone();
            }
            None => {
                sheet.read = false;
                sheet.name.clear();
                sheet.size = DataSize::Unknown;
                sheet.file_count = 0;
                sheet.files.clear();
                sheet.more_files = 0;
                sheet.folder_name.clear();
            }
        }
    }

    fn session_paths() -> Option<(PathBuf, PathBuf)> {
        let data = bern::storage::data_dir()?;
        Some((data.join("torrents"), data.join("downloads")))
    }

    /// Start the torrent session on demand when downloads are available and not
    /// yet starting or running.
    fn ensure_started(&mut self) -> bool {
        if self.starting || self.started || !self.state.available {
            return false;
        }
        let Some((session, fallback)) = Self::session_paths() else {
            return false;
        };
        self.starting = true;
        // Every task names its folder; the session's own stays in the app's
        // data, so nothing appears in the user's folders before a download does.
        in_background(&self.inbox, move || {
            Done::Started(erika_torrent::start(&session, &fallback))
        });
        self.take_done();
        true
    }

    /// Take in what the other threads came back with.
    fn take_done(&mut self) -> bool {
        let done: Vec<Done> = std::mem::take(
            &mut *self
                .inbox
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        );
        if done.is_empty() {
            return false;
        }
        for done in done {
            match done {
                Done::Started(Ok(())) => {
                    self.started = true;
                    self.read_tasks();
                    self.process_schedules(bern::date::now().unix);
                }
                Done::Started(Err(error)) => {
                    eprintln!("erika: start downloads: {error}");
                    self.starting = false;
                    self.state.available = false;
                }
                Done::Read(session, reading, from, result) => {
                    if !self.started && erika_torrent::is_started() {
                        self.started = true;
                    } else if !self.started {
                        self.starting = false;
                    }
                    let apply = |this: &mut Self| {
                        if reading != this.reading {
                            return;
                        }
                        this.state.adding.reading = false;
                        match result {
                            Ok(preview) => {
                                downloads::emit::read(preview.name.clone());
                                this.preview = Some((from, preview));
                            }
                            Err(detail) => {
                                this.state.adding.problem = Some(AddProblem::Unreadable { detail })
                            }
                        }
                        this.refresh();
                    };
                    match session {
                        None => apply(self),
                        Some(sid) if self.remote_sessions.contains_key(&sid) => {
                            self.with_session(Some(&sid), apply);
                        }
                        Some(_) => {}
                    }
                }
                Done::Added(session, key, schedule_spec, result) => {
                    if !self.started && erika_torrent::is_started() {
                        self.started = true;
                    } else if !self.started {
                        self.starting = false;
                    }
                    self.pending.retain(|pending| pending.key != key);
                    self.read_tasks();
                    let (notice, show_completed) = match result {
                        Ok(AddOutcome::Added(id)) => {
                            if let Some((start_min, stop_min)) = schedule_spec {
                                let info_hash = self
                                    .tasks
                                    .iter()
                                    .find(|task| task.id == id)
                                    .map(|task| task.info_hash.clone())
                                    .or_else(|| erika_torrent::task_info_hash(id));
                                if let Some(info_hash) = info_hash {
                                    let now = bern::date::now();
                                    let entry = build_schedule(
                                        now.unix, now.offset, start_min, stop_min,
                                    );
                                    self.schedules.insert(info_hash, entry);
                                    self.save_schedules();
                                    (
                                        DownloadNotice::Scheduled {
                                            time: format_minute(start_min),
                                        },
                                        false,
                                    )
                                } else {
                                    (DownloadNotice::Added, false)
                                }
                            } else {
                                (DownloadNotice::Added, false)
                            }
                        }
                        Ok(AddOutcome::AlreadyExists { id, finished }) => {
                            let is_finished = finished
                                || self.tasks.iter().any(|task| {
                                    task.id == id
                                        && (task.finished
                                            || self.finished.contains(&task.info_hash))
                                });
                            if is_finished {
                                (DownloadNotice::AlreadyCompleted, true)
                            } else {
                                (DownloadNotice::AlreadyExists, false)
                            }
                        }
                        Err(detail) => (DownloadNotice::Failed { detail }, false),
                    };
                    let apply = |this: &mut Self| {
                        if show_completed {
                            this.state.tab = DownloadTab::Completed;
                        }
                        this.notify(notice);
                    };
                    match session {
                        None => apply(self),
                        Some(sid) if self.remote_sessions.contains_key(&sid) => {
                            self.with_session(Some(&sid), apply);
                        }
                        Some(_) => {}
                    }
                }
            }
        }
        self.refresh();
        true
    }

    /// Start reading a torrent for the sheet; an older reading is dropped.
    fn read(
        &mut self,
        from: String,
        work: impl FnOnce() -> erika_torrent::Result<Preview> + Send + 'static,
    ) {
        self.reading += 1;
        let reading = self.reading;
        let session = self.current_task_session();
        self.preview = None;
        self.state.adding.problem = None;
        self.state.adding.reading = true;
        in_background(&self.inbox, move || {
            Done::Read(session, reading, from, work())
        });
    }
}

impl downloads::Commands for DownloadsEngine {
    fn set_tab(&mut self, tab: DownloadTab) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            this.state.tab = tab;
            Ok(())
        })
    }

    fn open_add(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            this.state.adding.open = true;
            this.state.adding.scheduled = false;
            this.state.adding.schedule_start = this.default_schedule_start;
            this.state.adding.schedule_stop_enabled = false;
            this.state.adding.schedule_stop = this.default_schedule_stop;
            this.state.adding.problem = (!this.state.available).then_some(AddProblem::Unavailable);
            this.refresh();
            this.sync_dirty();
        });
        self.ensure_started();
        Ok(())
    }

    fn close_add(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            this.state.adding.open = false;
            this.state.adding.reading = false;
            this.state.adding.scheduled = false;
            this.state.adding.schedule_stop_enabled = false;
            this.state.adding.problem = None;
            this.reading += 1;
            this.preview = None;
            this.last_link = None;
            this.refresh();
            Ok(())
        })
    }

    fn read_link(&mut self, link: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            let link = link.trim().to_string();
            if !this.state.available {
                this.state.adding.problem = Some(AddProblem::Unavailable);
                this.refresh();
                this.sync_dirty();
                return Err(CommandError::new(
                    "downloads_unavailable",
                    "downloads are not available here",
                ));
            }
            if link.is_empty() {
                this.state.adding.problem = Some(AddProblem::Empty);
                this.refresh();
                this.sync_dirty();
                return Err(CommandError::new(
                    "invalid_link",
                    "magnet or torrent link must not be empty",
                ));
            }
            if !erika_torrent::is_supported_link(&link) {
                this.state.adding.problem = Some(AddProblem::NotMagnet);
                this.refresh();
                this.sync_dirty();
                return Err(CommandError::new(
                    "invalid_link",
                    "link must be a magnet:? or http(s):// torrent URL",
                ));
            }
            this.last_link = Some(link.clone());
            let from = link.clone();
            let paths = (!this.started).then(Self::session_paths).flatten();
            if paths.is_some() {
                this.starting = true;
            }
            this.read(from, move || {
                if let Some((session, fallback)) = paths {
                    erika_torrent::start(&session, &fallback)?;
                }
                erika_torrent::preview_link(&link)
            });
            this.refresh();
            this.sync_dirty();
            Ok(())
        })
    }

    fn read_file(&mut self, file: MediaSource) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            match bern::files::file_path(&file.url).filter(|_| this.state.available) {
                Some(path) => {
                    let paths = (!this.started).then(Self::session_paths).flatten();
                    if paths.is_some() {
                        this.starting = true;
                    }
                    this.read(file.url.clone(), move || {
                        if let Some((session, fallback)) = paths {
                            erika_torrent::start(&session, &fallback)?;
                        }
                        erika_torrent::preview_file(&path)
                    });
                }
                None if !this.state.available => {
                    this.state.adding.problem = Some(AddProblem::Unavailable)
                }
                None => {
                    this.state.adding.problem = Some(AddProblem::Unreadable { detail: file.url })
                }
            }
            this.refresh();
            Ok(())
        })
    }

    fn choose_place(&mut self, folder: MediaSource) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            if let Some(path) = bern::files::file_path(&folder.url) {
                this.choose(path);
                this.sync_all_session_places(None);
            }
            this.refresh();
            Ok(())
        })
    }

    fn use_place(&mut self, id: i64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            if let Some(place) = this.places.get(id as usize).cloned() {
                this.choose(place);
                this.sync_all_session_places(None);
            }
            this.refresh();
            Ok(())
        })
    }

    fn forget_place(&mut self, id: i64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            if (id as usize) < this.places.len() {
                this.places.remove(id as usize);
                this.save_places();
                this.sync_all_session_places(None);
            }
            this.refresh();
            Ok(())
        })
    }

    fn set_own_folder(&mut self, on: bool) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            this.own_folder = on;
            this.db
                .set_setting(OWN_FOLDER, Some(if on { "1" } else { "0" }));
            this.sync_all_session_places(None);
            this.refresh();
            Ok(())
        })
    }

    fn add(&mut self, link: String) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            let mut link = link.trim().to_string();
            if !this.state.available {
                this.state.adding.problem = Some(AddProblem::Unavailable);
                this.refresh();
                this.sync_dirty();
                return Err(CommandError::new(
                    "downloads_unavailable",
                    "downloads are not available here",
                ));
            }
            let read = this
                .preview
                .take()
                .filter(|(from, _)| link.is_empty() || *from == link)
                .map(|(_, preview)| preview);
            if read.is_none()
                && link.is_empty()
                && let Some(previous) = this.last_link.clone()
            {
                link = previous;
            }
            let name = match &read {
                Some(preview) => preview.name.clone(),
                None if link.is_empty() => {
                    this.state.adding.problem = Some(AddProblem::Empty);
                    this.refresh();
                    this.sync_dirty();
                    return Err(CommandError::new(
                        "invalid_link",
                        "magnet or torrent link must not be empty",
                    ));
                }
                None if !erika_torrent::is_supported_link(&link) => {
                    this.state.adding.problem = Some(AddProblem::NotMagnet);
                    this.refresh();
                    this.sync_dirty();
                    return Err(CommandError::new(
                        "invalid_link",
                        "link must be a magnet:? or http(s):// torrent URL",
                    ));
                }
                None => magnet_name(&link),
            };
            let (place, own_folder) = (this.place.clone(), this.own_folder);
            let schedule_spec: Option<ScheduleSpec> = this.state.adding.scheduled.then(|| {
                (
                    this.state.adding.schedule_start.clamp(0, 1439),
                    this.state
                        .adding
                        .schedule_stop_enabled
                        .then_some(this.state.adding.schedule_stop.clamp(0, 1439)),
                )
            });
            let start_paused = schedule_spec.is_some();
            this.choose(place.clone());
            this.sync_all_session_places(None);
            let key = this.next_pending;
            this.next_pending += 1;
            this.pending.push(Pending { key, name });
            this.state.adding.open = false;
            this.state.adding.reading = false;
            this.state.adding.scheduled = false;
            this.state.adding.schedule_stop_enabled = false;
            this.state.adding.problem = None;
            this.reading += 1;
            this.last_link = None;
            this.state.tab = DownloadTab::Active;
            let session = this.current_task_session();
            let paths = (!this.started).then(Self::session_paths).flatten();
            if paths.is_some() {
                this.starting = true;
            }
            in_background(&this.inbox, move || {
                if let Some((session_dir, fallback)) = paths
                    && let Err(error) = erika_torrent::start(&session_dir, &fallback)
                {
                    return Done::Added(session, key, schedule_spec, Err(error));
                }
                let result = match read {
                    Some(preview) => {
                        erika_torrent::add_paused(&preview, &place, own_folder, start_paused)
                    }
                    None => erika_torrent::add_link_paused(&link, &place, own_folder, start_paused),
                };
                Done::Added(session, key, schedule_spec, result)
            });
            this.refresh();
            this.sync_dirty();
            Ok(())
        })
    }

    fn toggle(&mut self, id: i64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            let task = this.task(id).cloned().ok_or_else(unknown_task)?;
            let resuming = matches!(task.state, TaskState::Paused | TaskState::Error);
            let result = if resuming {
                erika_torrent::resume(task.id).map(|()| DownloadNotice::Resumed)
            } else {
                erika_torrent::pause(task.id).map(|()| DownloadNotice::Paused)
            };
            if resuming && result.is_ok() {
                let mut changed = false;
                if let Some(entry) = this.schedules.get_mut(&task.info_hash)
                    && entry.start_at.is_some()
                {
                    entry.start_at = None;
                    if entry.stop_at.is_none() {
                        this.schedules.remove(&task.info_hash);
                    }
                    changed = true;
                }
                if changed {
                    this.save_schedules();
                }
            }
            this.notify(result.unwrap_or_else(|detail| DownloadNotice::Failed { detail }));
            this.read_tasks();
            this.refresh();
            Ok(())
        })
    }

    fn play(&mut self, id: i64, video: i64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            let task = this.task(id).cloned().ok_or_else(unknown_task)?;
            let Some(file) = this
                .files
                .get(&task.id)
                .and_then(|files| {
                    files
                        .iter()
                        .find(|file| file.index as i64 == video && file.is_video())
                })
                .cloned()
            else {
                this.notify(DownloadNotice::NothingToPlay);
                return Ok(());
            };
            let path = task.folder.join(&file.path);
            if task.finished {
                downloads::emit::play(file.name().to_string(), MediaSource::file(&path), false);
                return Ok(());
            }
            match erika_torrent::stream_url(task.id, file.index, file.name()) {
                Ok(url) => {
                    downloads::emit::play(file.name().to_string(), MediaSource::new(url), true)
                }
                Err(detail) => this.notify(DownloadNotice::Failed { detail }),
            }
            Ok(())
        })
    }

    fn remove(&mut self, id: i64) -> Result<(), CommandError> {
        let need_start = self.with_current_session(|this| -> Result<bool, CommandError> {
            let task = this.task(id).cloned().ok_or_else(unknown_task)?;
            if !this.started {
                this.tasks.retain(|t| t.id != task.id);
                this.files.remove(&task.id);
                this.startup_hashes.remove(&task.info_hash);
                if this.finished.remove(&task.info_hash) {
                    this.save_finished();
                }
                if this.schedules.remove(&task.info_hash).is_some() {
                    this.save_schedules();
                }
                this.save_active_paths();
                this.save_completed_cache();
                this.pending_removals.push((task.info_hash, false));
                this.notify(DownloadNotice::Removed);
                this.refresh();
                return Ok(true);
            }
            this.notify(
                erika_torrent::forget(task.id)
                    .map(|()| DownloadNotice::Removed)
                    .unwrap_or_else(|detail| DownloadNotice::Failed { detail }),
            );
            this.startup_hashes.remove(&task.info_hash);
            if this.finished.remove(&task.info_hash) {
                this.save_finished();
            }
            if this.schedules.remove(&task.info_hash).is_some() {
                this.save_schedules();
            }
            this.read_tasks();
            this.refresh();
            Ok(false)
        })?;
        if need_start {
            self.ensure_started();
        }
        Ok(())
    }

    fn ask_delete(&mut self, id: i64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            let task = this.task(id).cloned().ok_or_else(unknown_task)?;
            this.state.deleting = id;
            this.state.deleting_title = task.name;
            Ok(())
        })
    }

    fn cancel_delete(&mut self) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            this.state.deleting = 0;
            Ok(())
        })
    }

    fn delete(&mut self) -> Result<(), CommandError> {
        let need_start = self.with_current_session(|this| {
            if let Some(task) = this.task(this.state.deleting).cloned() {
                if !this.started {
                    this.tasks.retain(|t| t.id != task.id);
                    this.files.remove(&task.id);
                    this.startup_hashes.remove(&task.info_hash);
                    if this.finished.remove(&task.info_hash) {
                        this.save_finished();
                    }
                    if this.schedules.remove(&task.info_hash).is_some() {
                        this.save_schedules();
                    }
                    this.save_active_paths();
                    this.save_completed_cache();
                    this.pending_removals.push((task.info_hash, true));
                    this.notify(DownloadNotice::Deleted);
                    this.state.deleting = 0;
                    this.refresh();
                    return true;
                }
                this.notify(
                    erika_torrent::delete(task.id)
                        .map(|()| DownloadNotice::Deleted)
                        .unwrap_or_else(|detail| DownloadNotice::Failed { detail }),
                );
                this.startup_hashes.remove(&task.info_hash);
                if this.finished.remove(&task.info_hash) {
                    this.save_finished();
                }
                if this.schedules.remove(&task.info_hash).is_some() {
                    this.save_schedules();
                }
            }
            this.state.deleting = 0;
            this.read_tasks();
            this.refresh();
            false
        });
        if need_start {
            self.ensure_started();
        }
        Ok(())
    }

    fn set_to_library(&mut self, on: bool) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            this.state.to_library = on;
            this.db
                .set_setting(TO_LIBRARY, Some(if on { "1" } else { "0" }));
            Ok(())
        })
    }

    fn set_speed_limit_enabled(&mut self, on: bool) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            this.state.speed_limit_enabled = on;
            this.db
                .set_setting(SPEED_LIMIT_ENABLED, Some(if on { "1" } else { "0" }));
            erika_torrent::set_download_limit(speed_limit_bps(on, this.state.speed_limit_mbps));
            Ok(())
        })
    }

    fn set_speed_limit(&mut self, mbps: f64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            let value = sanitize_speed_limit(mbps);
            this.state.speed_limit_mbps = value;
            this.db
                .set_setting(SPEED_LIMIT_MBPS, Some(&format!("{value:.1}")));
            if this.state.speed_limit_enabled {
                erika_torrent::set_download_limit(speed_limit_bps(true, value));
            }
            Ok(())
        })
    }

    fn set_add_scheduled(&mut self, on: bool) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            this.state.adding.scheduled = on;
            if !on {
                this.state.adding.schedule_stop_enabled = false;
            }
            Ok(())
        })
    }

    fn set_add_schedule_start(&mut self, minutes: i64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            let clamped = minutes.clamp(0, 1439);
            this.state.adding.schedule_start = clamped;
            this.default_schedule_start = clamped;
            this.db
                .set_setting(SCHEDULE_START, Some(&clamped.to_string()));
            Ok(())
        })
    }

    fn set_add_schedule_stop_enabled(&mut self, on: bool) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            this.state.adding.schedule_stop_enabled = on;
            Ok(())
        })
    }

    fn set_add_schedule_stop(&mut self, minutes: i64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            let clamped = minutes.clamp(0, 1439);
            this.state.adding.schedule_stop = clamped;
            this.default_schedule_stop = clamped;
            this.db
                .set_setting(SCHEDULE_STOP, Some(&clamped.to_string()));
            Ok(())
        })
    }

    fn clear_schedule(&mut self, id: i64) -> Result<(), CommandError> {
        self.with_current_session(|this| {
            let task = this.task(id).cloned().ok_or_else(unknown_task)?;
            if this.schedules.remove(&task.info_hash).is_some() {
                this.save_schedules();
                this.notify(DownloadNotice::ScheduleCleared);
                this.refresh();
            }
            Ok(())
        })
    }

    fn tick(&mut self) -> Result<(), CommandError> {
        self.take_done();
        let needs_poll = !self.pending.is_empty()
            || !self.pending_removals.is_empty()
            || self.tasks.iter().any(|task| {
                !task.finished && matches!(task.state, TaskState::Live | TaskState::Initializing)
            });
        if needs_poll {
            self.read_tasks();
        }
        self.process_schedules(bern::date::now().unix);
        self.refresh();
        Ok(())
    }
}

impl downloads::Engine for DownloadsEngine {
    fn state(&self) -> &State {
        &self.state
    }

    fn session_state(&self, session_id: &str) -> Option<&downloads::SessionState> {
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

    /// Work comes back; on startup, only start the torrent session immediately
    /// when unfinished active tasks exist on disk. Completed or paused history
    /// renders directly from SQLite without spinning up Tokio or librqbit DHT.
    fn wake(&mut self) {
        let had_work = self.take_done();
        let mut started_now = false;
        if !self.checked_persisted {
            self.checked_persisted = true;
            if self.state.available
                && let Some((session, _)) = Self::session_paths()
            {
                let needs_active_session = match erika_torrent::persisted_torrents(&session) {
                    Some(torrents) => {
                        self.startup_hashes =
                            torrents.iter().map(|(hash, _)| hash.clone()).collect();
                        let has_unfinished = torrents
                            .iter()
                            .any(|(hash, _)| !self.finished.contains(hash));
                        if !has_unfinished && !self.active_snapshot.is_empty() {
                            self.active_snapshot.clear();
                            self.db.set_setting(ACTIVE_PATHS, None);
                        }
                        torrents.iter().any(|(hash, paused)| {
                            !self.finished.contains(hash)
                                && (!paused || self.schedules.contains_key(hash))
                        })
                    }
                    None => {
                        self.startup_unknown = true;
                        true
                    }
                };
                if needs_active_session {
                    started_now = self.ensure_started();
                }
            }
        }
        let schedule_changed = self.process_schedules(bern::date::now().unix);
        if schedule_changed {
            self.refresh();
        }
        self.quiet = !had_work && !started_now && !schedule_changed;
        if !self.quiet {
            self.dirty.sync(&self.state);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use downloads::Commands;
    use std::path::Path;

    #[test]
    fn sizes_read_as_people_write_them() {
        assert_eq!(data_size(0), DataSize::Unknown);
        assert_eq!(data_size(16_384), DataSize::Kilobytes { kilobytes: 16.0 });
        assert_eq!(
            data_size(860 << 20),
            DataSize::Megabytes { megabytes: 860.0 }
        );
        assert_eq!(
            data_size((1.24 * (1u64 << 30) as f64) as u64),
            DataSize::Gigabytes { gigabytes: 1.2 }
        );
    }

    #[test]
    fn magnet_links_name_their_torrent() {
        assert_eq!(
            magnet_name("magnet:?xt=urn:btih:abc&dn=%5BSakura%5D+Frieren+-+01.mkv&tr=x"),
            "[Sakura] Frieren - 01.mkv"
        );
        assert_eq!(magnet_name("magnet:?xt=urn:btih:abc"), "");
    }

    /// Without a data folder (tests) downloads do not start; the sheet says
    /// so rather than read anything.
    #[test]
    fn without_a_session_the_sheet_says_downloads_are_unavailable() {
        let mut engine = DownloadsEngine::default();
        assert!(!engine.state.available);
        engine.open_add().unwrap();
        assert!(engine.state.adding.open);
        assert_eq!(engine.state.adding.problem, Some(AddProblem::Unavailable));
        assert_eq!(
            engine
                .add("magnet:?xt=urn:btih:abc".into())
                .unwrap_err()
                .code,
            "downloads_unavailable"
        );
        assert_eq!(
            engine
                .read_link("magnet:?xt=urn:btih:abc".into())
                .unwrap_err()
                .code,
            "downloads_unavailable"
        );
        assert!(engine.state.active.is_empty());
        assert_eq!(engine.toggle(1).unwrap_err().code, "unknown_task");
        engine.close_add().unwrap();
        assert!(!engine.state.adding.open);
    }

    #[test]
    fn folders_used_come_first_and_stay_a_few() {
        let mut engine = DownloadsEngine::default();
        for index in 0..8 {
            engine.choose(PathBuf::from(format!("/d/{index}")));
        }
        engine.choose(PathBuf::from("/d/3"));
        engine.refresh();
        assert_eq!(engine.places.len(), MAX_PLACES);
        assert_eq!(engine.state.adding.place, "/d/3");
        assert!(engine.state.adding.places[0].chosen && engine.state.adding.has_places);
        engine.forget_place(0).unwrap();
        assert!(engine.places.iter().all(|place| place != Path::new("/d/3")));
    }

    #[test]
    fn dirty_tracker_reports_only_mutated_fields() {
        use downloads::{Engine, field_index};
        let mut engine = DownloadsEngine::default();
        assert_eq!(engine.take_dirty_fields(), Some(Vec::new()));

        engine.set_tab(DownloadTab::Completed).unwrap();
        assert_eq!(engine.take_dirty_fields(), Some(vec![field_index::TAB]));
        assert_eq!(engine.take_dirty_fields(), Some(Vec::new()));

        engine.set_to_library(!engine.state.to_library).unwrap();
        assert_eq!(
            engine.take_dirty_fields(),
            Some(vec![field_index::TO_LIBRARY])
        );
    }

    fn sample_task(id: usize, hash: &str, folder: &Path, finished: bool, fetched: u64) -> Task {
        Task {
            id,
            info_hash: hash.to_string(),
            name: format!("Show {id}"),
            folder: folder.to_path_buf(),
            state: if finished {
                TaskState::Paused
            } else {
                TaskState::Live
            },
            progress: if finished { 100 } else { 50 },
            total: 100,
            uploaded: 0,
            fetched,
            finished,
            down: 0.0,
            up: 0.0,
            error: None,
        }
    }

    #[test]
    fn newly_added_and_resumed_fetched_tasks_announce_and_maintain_active_paths() {
        let mut engine = DownloadsEngine::default();
        engine.place = PathBuf::from("/downloads/Erika");
        let task_dir = engine.place.join("Frieren");
        let hash_new = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let hash_resumed = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        let hash_old = "cccccccccccccccccccccccccccccccccccccccc";
        engine.startup_hashes.insert(hash_resumed.into());
        engine.startup_hashes.insert(hash_old.into());
        engine.files.insert(
            0,
            vec![TaskFile {
                index: 0,
                path: "ep01.mkv".into(),
                length: 100,
            }],
        );

        // 1) Active unfinished download writes its folder & video file into `downloads.active_v1`.
        engine.apply_tasks(vec![sample_task(0, hash_new, &task_dir, false, 10)]);
        let active = engine.db.setting(ACTIVE_PATHS).unwrap_or_default();
        assert!(active.contains("D\tfile:///downloads/Erika/Frieren"));
        assert!(active.contains("F\tfile:///downloads/Erika/Frieren/ep01.mkv"));
        assert!(engine.state.notice.is_none());

        // 2) Pre-existing completed task verified from disk (`fetched == 0`) stays silent.
        engine.apply_tasks(vec![
            sample_task(0, hash_new, &task_dir, false, 20),
            sample_task(2, hash_old, &engine.place.join("Old"), true, 0),
        ]);
        assert!(engine.finished.contains(hash_old));
        assert!(engine.state.notice.is_none());

        // 3) Resumed startup task that fetched bytes (`fetched > 0`) announces even if
        //    it finished before a tick saw it incomplete.
        engine.apply_tasks(vec![
            sample_task(0, hash_new, &task_dir, false, 30),
            sample_task(1, hash_resumed, &engine.place.join("Resumed"), true, 42),
            sample_task(2, hash_old, &engine.place.join("Old"), true, 0),
        ]);
        assert_eq!(
            engine.state.notice,
            Some(DownloadNotice::Finished {
                title: "Show 1".into()
            })
        );

        // 4) Active task completes: `downloads.active_v1` clears and Finished notice fires.
        engine.apply_tasks(vec![
            sample_task(0, hash_new, &task_dir, true, 100),
            sample_task(1, hash_resumed, &engine.place.join("Resumed"), true, 42),
            sample_task(2, hash_old, &engine.place.join("Old"), true, 0),
        ]);
        assert!(engine.db.setting(ACTIVE_PATHS).is_none());
        assert_eq!(
            engine.state.notice,
            Some(DownloadNotice::Finished {
                title: "Show 0".into()
            })
        );

        // 5) Cold-boot first read (`seen == false`) with a freshly added task that
        //    finishes immediately must still announce (not swallowed by `seen`).
        let mut cold = DownloadsEngine::default();
        cold.place = PathBuf::from("/downloads/Erika");
        assert!(!cold.seen);
        cold.apply_tasks(vec![sample_task(
            0,
            "dddddddddddddddddddddddddddddddddddddddd",
            &cold.place.join("Instant"),
            true,
            0,
        )]);
        assert_eq!(
            cold.state.notice,
            Some(DownloadNotice::Finished {
                title: "Show 0".into()
            })
        );
    }

    #[test]
    fn invalid_links_return_explicit_errors_and_add_clears_stale_reading_state() {
        let mut engine = DownloadsEngine::default();
        engine.state.available = true;
        engine.open_add().unwrap();

        assert_eq!(
            engine.read_link("   ".into()).unwrap_err().code,
            "invalid_link"
        );
        assert_eq!(engine.state.adding.problem, Some(AddProblem::Empty));

        assert_eq!(
            engine.read_link("not-a-magnet".into()).unwrap_err().code,
            "invalid_link"
        );
        assert_eq!(engine.state.adding.problem, Some(AddProblem::NotMagnet));

        assert_eq!(engine.add("".into()).unwrap_err().code, "invalid_link");
        assert_eq!(engine.state.adding.problem, Some(AddProblem::Empty));

        assert_eq!(
            engine
                .add("ftp://example.com/a.torrent".into())
                .unwrap_err()
                .code,
            "invalid_link"
        );
        assert_eq!(engine.state.adding.problem, Some(AddProblem::NotMagnet));

        // Simulate an in-flight preview (`reading: true`) for a magnet link, then
        // confirm with empty `add("")` (e.g. after `clears: draft.link` or CLI confirm).
        // `add` must reuse `last_link`, clear `adding.reading`, and ignore stale `Done::Read`.
        engine.state.adding.reading = true;
        engine.reading = 4;
        engine.last_link =
            Some("magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567".into());
        let old_reading = engine.reading;
        // `add` runs synchronously under `#[cfg(test)]` via `in_background`, pushing `Done::Added`.
        engine.add("".into()).unwrap();
        assert!(!engine.state.adding.open);
        assert!(!engine.state.adding.reading);
        assert!(engine.reading > old_reading);
        assert!(engine.last_link.is_none());

        // Drain via `tick()` (not only `wake()`) so completed background results never stall.
        engine.tick().unwrap();
        assert!(engine.pending.is_empty());
        assert!(matches!(
            engine.state.notice,
            Some(DownloadNotice::Failed { .. })
        ));
    }

    #[test]
    fn duplicate_add_outcomes_distinguish_new_active_and_completed_tasks() {
        let mut engine = DownloadsEngine::default();
        engine.place = PathBuf::from("/downloads/Erika");
        let hash_done = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
        engine.tasks = vec![
            sample_task(0, "1111111111111111111111111111111111111111", &engine.place.join("A"), false, 10),
            sample_task(1, hash_done, &engine.place.join("B"), false, 0),
        ];
        engine.finished.insert(hash_done.into());

        // 1) Newly added task -> Added notice, stays on Active tab.
        engine.state.tab = DownloadTab::Active;
        engine.inbox.lock().unwrap().push(Done::Added(
            None,
            1,
            None,
            Ok(AddOutcome::Added(2)),
        ));
        assert!(engine.take_done());
        assert_eq!(engine.state.notice, Some(DownloadNotice::Added));
        assert_eq!(engine.state.tab, DownloadTab::Active);

        // 2) Existing active task -> AlreadyExists notice, stays on Active tab.
        engine.inbox.lock().unwrap().push(Done::Added(
            None,
            2,
            None,
            Ok(AddOutcome::AlreadyExists {
                id: 0,
                finished: false,
            }),
        ));
        assert!(engine.take_done());
        assert_eq!(engine.state.notice, Some(DownloadNotice::AlreadyExists));
        assert_eq!(engine.state.tab, DownloadTab::Active);

        // 3) Existing completed task (reported finished by librqbit) -> AlreadyCompleted & switches tab.
        engine.inbox.lock().unwrap().push(Done::Added(
            None,
            3,
            None,
            Ok(AddOutcome::AlreadyExists {
                id: 0,
                finished: true,
            }),
        ));
        assert!(engine.take_done());
        assert_eq!(engine.state.notice, Some(DownloadNotice::AlreadyCompleted));
        assert_eq!(engine.state.tab, DownloadTab::Completed);

        // 4) Existing task still initializing after restart (`finished: false`),
        //    but already recorded in `self.finished` -> AlreadyCompleted & switches tab.
        engine.state.tab = DownloadTab::Active;
        engine.inbox.lock().unwrap().push(Done::Added(
            None,
            4,
            None,
            Ok(AddOutcome::AlreadyExists {
                id: 1,
                finished: false,
            }),
        ));
        assert!(engine.take_done());
        assert_eq!(engine.state.notice, Some(DownloadNotice::AlreadyCompleted));
        assert_eq!(engine.state.tab, DownloadTab::Completed);
    }

    #[test]
    fn speed_limit_sanitizes_persists_and_updates_dirty_fields() {
        use downloads::{Engine, field_index};
        let mut engine = DownloadsEngine::default();
        assert!(!engine.state.speed_limit_enabled);
        assert_eq!(engine.state.speed_limit_mbps, DEFAULT_SPEED_LIMIT_MBPS);
        assert_eq!(engine.take_dirty_fields(), Some(Vec::new()));

        engine.set_speed_limit_enabled(true).unwrap();
        assert!(engine.state.speed_limit_enabled);
        assert_eq!(
            engine.take_dirty_fields(),
            Some(vec![field_index::SPEED_LIMIT_ENABLED])
        );
        assert_eq!(
            erika_torrent::download_limit(),
            speed_limit_bps(true, DEFAULT_SPEED_LIMIT_MBPS)
        );

        engine.set_speed_limit(2.36).unwrap();
        assert_eq!(engine.state.speed_limit_mbps, 2.4);
        assert_eq!(
            engine.take_dirty_fields(),
            Some(vec![field_index::SPEED_LIMIT_MBPS])
        );
        assert_eq!(erika_torrent::download_limit(), speed_limit_bps(true, 2.4));

        engine.set_speed_limit(-10.0).unwrap();
        assert_eq!(engine.state.speed_limit_mbps, MIN_SPEED_LIMIT_MBPS);

        engine.set_speed_limit_enabled(false).unwrap();
        assert_eq!(erika_torrent::download_limit(), None);
    }

    #[test]
    fn schedule_math_handles_same_day_next_day_and_overnight_stop() {
        // 2026-12-25 21:30:00 UTC+8 (offset = +28800).
        // Local midnight 2026-12-25 00:00:00+08:00 = 1798128000 UTC.
        let local_midnight_utc = 1_798_128_000i64;
        let offset = 8 * 3600;
        let now_2130 = local_midnight_utc + 21 * 3600 + 30 * 60;

        // 22:00 is still later today.
        let at_2200 = next_occurrence_unix(now_2130, offset, 22 * 60);
        assert_eq!(at_2200, local_midnight_utc + 22 * 3600);

        // 02:00 has already passed today -> tomorrow 02:00.
        let at_0200 = next_occurrence_unix(now_2130, offset, 2 * 60);
        assert_eq!(at_0200, local_midnight_utc + 86_400 + 2 * 3600);

        // Overnight window: start 23:00 today, stop 07:00 tomorrow.
        let sched = build_schedule(now_2130, offset, 23 * 60, Some(7 * 60));
        assert_eq!(sched.start_at, Some(local_midnight_utc + 23 * 3600));
        assert_eq!(sched.stop_at, Some(local_midnight_utc + 86_400 + 7 * 3600));
        assert_eq!(format_minute(sched.start_minute), "23:00");
        assert_eq!(format_minute(sched.stop_minute.unwrap()), "07:00");

        // Serialization round-trip preserves all fields.
        let mut map = BTreeMap::new();
        map.insert("abc123".to_string(), sched);
        let encoded = serialize_schedules(&map);
        assert_eq!(deserialize_schedules(&encoded), map);
    }

    #[test]
    fn scheduled_task_row_display_and_clear_schedule_work() {
        let mut engine = DownloadsEngine::default();
        engine.place = PathBuf::from("/downloads/Erika");
        let hash = "9999999999999999999999999999999999999999";
        let mut task = sample_task(0, hash, &engine.place.join("Night"), false, 0);
        task.state = TaskState::Paused;
        engine.tasks = vec![task];
        engine.inbox.lock().unwrap().push(Done::Added(
            None,
            1,
            Some((120, Some(420))),
            Ok(AddOutcome::Added(0)),
        ));
        assert!(engine.take_done());
        assert_eq!(
            engine.state.notice,
            Some(DownloadNotice::Scheduled {
                time: "02:00".into()
            })
        );
        assert!(engine.state.has_scheduled);
        assert_eq!(engine.state.active.len(), 1);
        let row = &engine.state.active[0];
        assert!(row.scheduled);
        assert!(row.waiting_schedule);
        assert_eq!(row.schedule_start, "02:00");
        assert_eq!(row.schedule_stop, "07:00");

        // Clearing the schedule removes it and notifies the user.
        engine.clear_schedule(row.id).unwrap();
        assert!(!engine.state.has_scheduled);
        assert_eq!(engine.state.notice, Some(DownloadNotice::ScheduleCleared));
        assert!(!engine.state.active[0].scheduled);
        assert!(!engine.state.active[0].waiting_schedule);
    }
}
