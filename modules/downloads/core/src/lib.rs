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
    PreviewFile, SavePlace, State,
};
use erika_torrent::{Preview, Task, TaskFile, TaskState};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// The settings kept: the folders downloaded into (newest first, one a
/// line), the one chosen, a folder per task, and joining the library.
const PLACES: &str = "downloads.places";
const PLACE: &str = "downloads.place";
const OWN_FOLDER: &str = "downloads.own_folder";
const TO_LIBRARY: &str = "downloads.to_library";
const FINISHED: &str = "downloads.finished_v1";
const COMPLETED_CACHE: &str = "downloads.completed_v1";
/// Active (unfinished) download file/folder URLs persisted for the library
/// scanner so half-written `.mkv`/`.mp4` files are not hashed and locked as
/// unmatched before the torrent completes.
const ACTIVE_PATHS: &str = "downloads.active_v1";
/// How many folders the quick choice keeps, and files the sheet lists.
const MAX_PLACES: usize = 6;
const PREVIEW_FILES: usize = 30;

/// What work on other threads came back with.
enum Done {
    Started(erika_torrent::Result<()>),
    /// A torrent read for the sheet: which reading, from what, and it.
    Read(u64, String, erika_torrent::Result<Preview>),
    /// A task added, for the pending row it replaces.
    Added(u64, erika_torrent::Result<usize>),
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
                problem: None,
            },
            deleting: 0,
            deleting_title: String::new(),
            to_library,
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
            pending: Vec::new(),
            next_pending: 1,
            finished,
            startup_hashes: HashSet::new(),
            completed_snapshot,
            active_snapshot,
            startup_unknown: false,
            pending_removals: Vec::new(),
            seen: false,
        };
        engine.refresh();
        engine.dirty = dirty::DirtyTracker::new(&engine.state);
        engine
    }
}

impl DownloadsEngine {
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
        DownloadTask {
            id: task.id as i64 + 1,
            title: task.name.clone(),
            fetching: task.total == 0 && task.state == TaskState::Initializing,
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
        self.state.active_count = active.len() as i64;
        self.state.completed_count = completed.len() as i64;
        self.state.running = active.iter().any(|task| task.running) || self.state.adding.reading;
        self.state.active = active;
        self.state.completed = completed;

        let sheet = &mut self.state.adding;
        sheet.place = self.place.display().to_string();
        sheet.places = self
            .places
            .iter()
            .enumerate()
            .map(|(id, place)| SavePlace {
                id: id as i64,
                name: place.file_name().map_or_else(
                    || place.display().to_string(),
                    |name| name.to_string_lossy().into_owned(),
                ),
                path: place.display().to_string(),
                chosen: *place == self.place,
            })
            .collect();
        sheet.has_places = self.places.len() > 1
            || self
                .places
                .first()
                .is_some_and(|place| *place != self.place);
        sheet.own_folder = self.own_folder;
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
                }
                Done::Started(Err(error)) => {
                    eprintln!("erika: start downloads: {error}");
                    self.starting = false;
                    self.state.available = false;
                }
                Done::Read(reading, from, result) if reading == self.reading => {
                    if !self.started && erika_torrent::is_started() {
                        self.started = true;
                    } else if !self.started {
                        self.starting = false;
                    }
                    self.state.adding.reading = false;
                    match result {
                        Ok(preview) => {
                            downloads::emit::read(preview.name.clone());
                            self.preview = Some((from, preview));
                        }
                        Err(detail) => {
                            self.state.adding.problem = Some(AddProblem::Unreadable { detail })
                        }
                    }
                }
                Done::Read(..) => {
                    if !self.started && erika_torrent::is_started() {
                        self.started = true;
                    }
                }
                Done::Added(key, result) => {
                    if !self.started && erika_torrent::is_started() {
                        self.started = true;
                    } else if !self.started {
                        self.starting = false;
                    }
                    self.pending.retain(|pending| pending.key != key);
                    match result {
                        Ok(_) => self.notify(DownloadNotice::Added),
                        Err(detail) => self.notify(DownloadNotice::Failed { detail }),
                    }
                    self.read_tasks();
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
        self.preview = None;
        self.state.adding.problem = None;
        self.state.adding.reading = true;
        in_background(&self.inbox, move || Done::Read(reading, from, work()));
    }
}

impl downloads::Commands for DownloadsEngine {
    fn set_tab(&mut self, tab: DownloadTab) -> Result<(), CommandError> {
        self.state.tab = tab;
        Ok(())
    }

    fn open_add(&mut self) -> Result<(), CommandError> {
        self.state.adding.open = true;
        self.state.adding.problem = (!self.state.available).then_some(AddProblem::Unavailable);
        self.ensure_started();
        self.refresh();
        self.dirty.sync(&self.state);
        Ok(())
    }

    fn close_add(&mut self) -> Result<(), CommandError> {
        self.state.adding.open = false;
        self.state.adding.reading = false;
        self.state.adding.problem = None;
        self.reading += 1;
        self.preview = None;
        self.last_link = None;
        self.refresh();
        Ok(())
    }

    fn read_link(&mut self, link: String) -> Result<(), CommandError> {
        let link = link.trim().to_string();
        if !self.state.available {
            self.state.adding.problem = Some(AddProblem::Unavailable);
            self.refresh();
            self.dirty.sync(&self.state);
            return Err(CommandError::new(
                "downloads_unavailable",
                "downloads are not available here",
            ));
        }
        if link.is_empty() {
            self.state.adding.problem = Some(AddProblem::Empty);
            self.refresh();
            self.dirty.sync(&self.state);
            return Err(CommandError::new(
                "invalid_link",
                "magnet or torrent link must not be empty",
            ));
        }
        if !erika_torrent::is_supported_link(&link) {
            self.state.adding.problem = Some(AddProblem::NotMagnet);
            self.refresh();
            self.dirty.sync(&self.state);
            return Err(CommandError::new(
                "invalid_link",
                "link must be a magnet:? or http(s):// torrent URL",
            ));
        }
        self.last_link = Some(link.clone());
        let from = link.clone();
        let paths = (!self.started).then(Self::session_paths).flatten();
        if paths.is_some() {
            self.starting = true;
        }
        self.read(from, move || {
            if let Some((session, fallback)) = paths {
                erika_torrent::start(&session, &fallback)?;
            }
            erika_torrent::preview_link(&link)
        });
        self.refresh();
        self.dirty.sync(&self.state);
        Ok(())
    }

    fn read_file(&mut self, file: MediaSource) -> Result<(), CommandError> {
        match bern::files::file_path(&file.url).filter(|_| self.state.available) {
            Some(path) => {
                let paths = (!self.started).then(Self::session_paths).flatten();
                if paths.is_some() {
                    self.starting = true;
                }
                self.read(file.url.clone(), move || {
                    if let Some((session, fallback)) = paths {
                        erika_torrent::start(&session, &fallback)?;
                    }
                    erika_torrent::preview_file(&path)
                });
            }
            None if !self.state.available => {
                self.state.adding.problem = Some(AddProblem::Unavailable)
            }
            None => self.state.adding.problem = Some(AddProblem::Unreadable { detail: file.url }),
        }
        self.refresh();
        Ok(())
    }

    fn choose_place(&mut self, folder: MediaSource) -> Result<(), CommandError> {
        if let Some(path) = bern::files::file_path(&folder.url) {
            self.choose(path);
        }
        self.refresh();
        Ok(())
    }

    fn use_place(&mut self, id: i64) -> Result<(), CommandError> {
        if let Some(place) = self.places.get(id as usize).cloned() {
            self.choose(place);
        }
        self.refresh();
        Ok(())
    }

    fn forget_place(&mut self, id: i64) -> Result<(), CommandError> {
        if (id as usize) < self.places.len() {
            self.places.remove(id as usize);
            self.save_places();
        }
        self.refresh();
        Ok(())
    }

    fn set_own_folder(&mut self, on: bool) -> Result<(), CommandError> {
        self.own_folder = on;
        self.db
            .set_setting(OWN_FOLDER, Some(if on { "1" } else { "0" }));
        self.refresh();
        Ok(())
    }

    fn add(&mut self, link: String) -> Result<(), CommandError> {
        let mut link = link.trim().to_string();
        if !self.state.available {
            self.state.adding.problem = Some(AddProblem::Unavailable);
            self.refresh();
            self.dirty.sync(&self.state);
            return Err(CommandError::new(
                "downloads_unavailable",
                "downloads are not available here",
            ));
        }
        let read = self
            .preview
            .take()
            .filter(|(from, _)| link.is_empty() || *from == link)
            .map(|(_, preview)| preview);
        if read.is_none()
            && link.is_empty()
            && let Some(previous) = self.last_link.clone()
        {
            link = previous;
        }
        let name = match &read {
            Some(preview) => preview.name.clone(),
            None if link.is_empty() => {
                self.state.adding.problem = Some(AddProblem::Empty);
                self.refresh();
                self.dirty.sync(&self.state);
                return Err(CommandError::new(
                    "invalid_link",
                    "magnet or torrent link must not be empty",
                ));
            }
            None if !erika_torrent::is_supported_link(&link) => {
                self.state.adding.problem = Some(AddProblem::NotMagnet);
                self.refresh();
                self.dirty.sync(&self.state);
                return Err(CommandError::new(
                    "invalid_link",
                    "link must be a magnet:? or http(s):// torrent URL",
                ));
            }
            None => magnet_name(&link),
        };
        let (place, own_folder) = (self.place.clone(), self.own_folder);
        self.choose(place.clone());
        let key = self.next_pending;
        self.next_pending += 1;
        self.pending.push(Pending { key, name });
        self.state.adding.open = false;
        self.state.adding.reading = false;
        self.state.adding.problem = None;
        self.reading += 1;
        self.last_link = None;
        self.state.tab = DownloadTab::Active;
        let paths = (!self.started).then(Self::session_paths).flatten();
        if paths.is_some() {
            self.starting = true;
        }
        in_background(&self.inbox, move || {
            if let Some((session, fallback)) = paths
                && let Err(error) = erika_torrent::start(&session, &fallback)
            {
                return Done::Added(key, Err(error));
            }
            let result = match read {
                Some(preview) => erika_torrent::add(&preview, &place, own_folder),
                None => erika_torrent::add_link(&link, &place, own_folder),
            };
            Done::Added(key, result)
        });
        self.refresh();
        self.dirty.sync(&self.state);
        Ok(())
    }

    fn toggle(&mut self, id: i64) -> Result<(), CommandError> {
        let task = self.task(id).cloned().ok_or_else(unknown_task)?;
        let result = match task.state {
            TaskState::Paused | TaskState::Error => {
                erika_torrent::resume(task.id).map(|()| DownloadNotice::Resumed)
            }
            _ => erika_torrent::pause(task.id).map(|()| DownloadNotice::Paused),
        };
        self.notify(result.unwrap_or_else(|detail| DownloadNotice::Failed { detail }));
        self.read_tasks();
        self.refresh();
        Ok(())
    }

    fn play(&mut self, id: i64, video: i64) -> Result<(), CommandError> {
        let task = self.task(id).cloned().ok_or_else(unknown_task)?;
        let Some(file) = self
            .files
            .get(&task.id)
            .and_then(|files| {
                files
                    .iter()
                    .find(|file| file.index as i64 == video && file.is_video())
            })
            .cloned()
        else {
            self.notify(DownloadNotice::NothingToPlay);
            return Ok(());
        };
        let path = task.folder.join(&file.path);
        if task.finished {
            downloads::emit::play(file.name().to_string(), MediaSource::file(&path), false);
            return Ok(());
        }
        match erika_torrent::stream_url(task.id, file.index, file.name()) {
            Ok(url) => downloads::emit::play(file.name().to_string(), MediaSource::new(url), true),
            Err(detail) => self.notify(DownloadNotice::Failed { detail }),
        }
        Ok(())
    }

    fn remove(&mut self, id: i64) -> Result<(), CommandError> {
        let task = self.task(id).cloned().ok_or_else(unknown_task)?;
        if !self.started {
            self.tasks.retain(|t| t.id != task.id);
            self.files.remove(&task.id);
            self.startup_hashes.remove(&task.info_hash);
            if self.finished.remove(&task.info_hash) {
                self.save_finished();
            }
            self.save_active_paths();
            self.save_completed_cache();
            self.pending_removals.push((task.info_hash, false));
            self.ensure_started();
            self.notify(DownloadNotice::Removed);
            self.refresh();
            return Ok(());
        }
        self.notify(
            erika_torrent::forget(task.id)
                .map(|()| DownloadNotice::Removed)
                .unwrap_or_else(|detail| DownloadNotice::Failed { detail }),
        );
        self.startup_hashes.remove(&task.info_hash);
        if self.finished.remove(&task.info_hash) {
            self.save_finished();
        }
        self.read_tasks();
        self.refresh();
        Ok(())
    }

    fn ask_delete(&mut self, id: i64) -> Result<(), CommandError> {
        let task = self.task(id).cloned().ok_or_else(unknown_task)?;
        self.state.deleting = id;
        self.state.deleting_title = task.name;
        Ok(())
    }

    fn cancel_delete(&mut self) -> Result<(), CommandError> {
        self.state.deleting = 0;
        Ok(())
    }

    fn delete(&mut self) -> Result<(), CommandError> {
        if let Some(task) = self.task(self.state.deleting).cloned() {
            if !self.started {
                self.tasks.retain(|t| t.id != task.id);
                self.files.remove(&task.id);
                self.startup_hashes.remove(&task.info_hash);
                if self.finished.remove(&task.info_hash) {
                    self.save_finished();
                }
                self.save_active_paths();
                self.save_completed_cache();
                self.pending_removals.push((task.info_hash, true));
                self.ensure_started();
                self.notify(DownloadNotice::Deleted);
                self.state.deleting = 0;
                self.refresh();
                return Ok(());
            }
            self.notify(
                erika_torrent::delete(task.id)
                    .map(|()| DownloadNotice::Deleted)
                    .unwrap_or_else(|detail| DownloadNotice::Failed { detail }),
            );
            self.startup_hashes.remove(&task.info_hash);
            if self.finished.remove(&task.info_hash) {
                self.save_finished();
            }
        }
        self.state.deleting = 0;
        self.read_tasks();
        self.refresh();
        Ok(())
    }

    fn set_to_library(&mut self, on: bool) -> Result<(), CommandError> {
        self.state.to_library = on;
        self.db
            .set_setting(TO_LIBRARY, Some(if on { "1" } else { "0" }));
        Ok(())
    }

    fn tick(&mut self) -> Result<(), CommandError> {
        self.take_done();
        self.read_tasks();
        self.refresh();
        Ok(())
    }
}

impl downloads::Engine for DownloadsEngine {
    fn state(&self) -> &State {
        &self.state
    }

    fn take_dirty_fields(&mut self) -> Option<Vec<usize>> {
        Some(self.dirty.take(&self.state))
    }

    fn quiet(&self) -> bool {
        self.quiet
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
                        torrents
                            .iter()
                            .any(|(hash, paused)| !paused && !self.finished.contains(hash))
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
        self.quiet = !had_work && !started_now;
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
}
