//! The database on devices with files.

use crate::{
    Anime, Entry, Episode, EpisodeFile, FileId, Fingerprint, Mark, Recent, Seen, Shelf, Source,
    Watching, now,
};
use rusqlite::{Connection, OptionalExtension, Result, TransactionBehavior, params};
use std::cell::UnsafeCell;
use std::collections::HashMap;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, OnceLock, Weak};
use std::thread::ThreadId;

mod account_sync;
mod catalog;
mod catalog_jobs;
mod catalog_playback;
mod catalog_portable;
mod catalog_resolution;
mod catalog_selection;
mod plugin_sources;
mod portable;
mod schema;
#[cfg(test)]
mod settings_tests;

/// The source of the videos the user opens one by one; every other source
/// is a folder or a server the user adds.
const OPENED: i64 = 1;

const SCHEMA_VERSION: i64 = 1;
const APPLICATION_ID: i64 = 0x4552494b;
const SCHEMA: &str = include_str!("sqlite/schema.sql");

fn sql_error(error: impl std::error::Error + Send + Sync + 'static) -> rusqlite::Error {
    rusqlite::Error::ToSqlConversionFailure(Box::new(error))
}
fn invalid_schema() -> rusqlite::Error {
    sql_error(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        "数据库格式不匹配；此开发版不提供旧数据迁移，原文件未修改",
    ))
}

struct ReentrantState {
    owner: Option<ThreadId>,
    depth: usize,
}

pub(super) struct SharedConn {
    lock: Mutex<ReentrantState>,
    available: Condvar,
    conn: UnsafeCell<Connection>,
}

// SAFETY: Every access to `conn` is serialized by `lock` + `available`.
// Only the single owning thread (with `depth >= 1`) may read `&Connection`
// through `ConnGuard`, and `&mut Connection` is never exposed once shared.
unsafe impl Send for SharedConn {}
unsafe impl Sync for SharedConn {}

impl SharedConn {
    fn new(conn: Connection) -> Self {
        Self {
            lock: Mutex::new(ReentrantState {
                owner: None,
                depth: 0,
            }),
            available: Condvar::new(),
            conn: UnsafeCell::new(conn),
        }
    }

    fn lock(&self) -> ConnGuard<'_> {
        let me = std::thread::current().id();
        let mut state = self
            .lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        while state.owner.is_some() && state.owner != Some(me) {
            state = self
                .available
                .wait(state)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
        state.owner = Some(me);
        state.depth += 1;
        ConnGuard { shared: self }
    }
}

pub(super) struct ConnGuard<'a> {
    shared: &'a SharedConn,
}

impl Deref for ConnGuard<'_> {
    type Target = Connection;

    fn deref(&self) -> &Connection {
        // SAFETY: The current thread owns the reentrant lock (`depth >= 1`).
        unsafe { &*self.shared.conn.get() }
    }
}

impl Drop for ConnGuard<'_> {
    fn drop(&mut self) {
        let mut state = self
            .shared
            .lock
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        debug_assert_eq!(state.owner, Some(std::thread::current().id()));
        state.depth -= 1;
        if state.depth == 0 {
            state.owner = None;
            self.shared.available.notify_one();
        }
    }
}

static SHARED_POOL: OnceLock<Mutex<HashMap<PathBuf, Weak<SharedConn>>>> = OnceLock::new();

fn shared_pool() -> &'static Mutex<HashMap<PathBuf, Weak<SharedConn>>> {
    SHARED_POOL.get_or_init(|| Mutex::new(HashMap::new()))
}

fn normalize_path(path: &Path) -> PathBuf {
    if let Ok(canonical) = std::fs::canonicalize(path) {
        return canonical;
    }
    if let (Some(parent), Some(name)) = (path.parent(), path.file_name()) {
        let parent_dir = if parent.as_os_str().is_empty() {
            Path::new(".")
        } else {
            parent
        };
        if let Ok(canonical_parent) = std::fs::canonicalize(parent_dir) {
            return canonical_parent.join(name);
        }
    }
    std::env::current_dir()
        .map(|cwd| cwd.join(path))
        .unwrap_or_else(|_| path.to_path_buf())
}

/// A handle to the app's database; engines opening the same file share one
/// pooled SQLite connection so page cache, schema metadata and WAL state are
/// allocated once per process and released automatically when the last handle
/// drops.
pub struct Db {
    conn: Arc<SharedConn>,
}

/// Storage is best effort: a failure is reported and the app carries on
/// with what it has in memory.
fn logged<T>(result: Result<T>, what: &str) -> Option<T> {
    result
        .map_err(|error| eprintln!("erika-store: {what}: {error}"))
        .ok()
}

impl Db {
    pub(super) fn conn(&self) -> ConnGuard<'_> {
        self.conn.lock()
    }

    #[cfg(test)]
    pub(crate) fn shares_connection_with(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.conn, &other.conn)
    }

    #[cfg(test)]
    fn ready(mut conn: Connection) -> Result<Db> {
        Self::prepare_conn(&mut conn)?;
        Ok(Db {
            conn: Arc::new(SharedConn::new(conn)),
        })
    }

    #[cfg(test)]
    fn into_conn(self) -> Connection {
        Arc::try_unwrap(self.conn)
            .ok()
            .expect("exclusive Db handle")
            .conn
            .into_inner()
    }

    /// Open the durable database without replacing an unreadable file.
    pub fn open() -> Db {
        Self::try_open().unwrap_or_else(|error| panic!("媒体库未能打开，原数据未清空：{error}"))
    }

    pub fn try_open() -> Result<Db> {
        match bern::storage::data_dir() {
            Some(dir) => Self::at(&dir.join("erika.db")),
            None => {
                let mut conn = Connection::open_in_memory()?;
                Self::prepare_conn(&mut conn)?;
                Ok(Db {
                    conn: Arc::new(SharedConn::new(conn)),
                })
            }
        }
    }

    /// The database at `path`, created with the current schema when empty.
    pub fn at(path: &Path) -> Result<Db> {
        let mut pool = shared_pool()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let key = normalize_path(path);
        if let Some(existing) = pool.get(&key).and_then(Weak::upgrade) {
            return Ok(Db { conn: existing });
        }
        pool.retain(|_, weak| weak.strong_count() > 0);
        let mut conn = Connection::open(path)?;
        // Other processes (e.g. CLI) may still open the same file.
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        Self::check_schema(&conn)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "cache_size", -256)?;
        conn.pragma_update(None, "mmap_size", 0)?;
        conn.pragma_update(None, "journal_size_limit", 8_388_608)?;
        Self::prepare_conn(&mut conn)?;
        let shared = Arc::new(SharedConn::new(conn));
        let final_key = normalize_path(path);
        pool.insert(final_key, Arc::downgrade(&shared));
        Ok(Db { conn: shared })
    }

    /// Ask SQLite to release unused page cache memory back to the allocator.
    pub fn shrink_memory(&self) {
        let conn = self.conn();
        let _ = conn.execute_batch("PRAGMA shrink_memory;");
    }

    /// A database of its own in memory.
    pub fn in_memory() -> Db {
        let mut conn = Connection::open_in_memory().expect("an in-memory database opens");
        Self::prepare_conn(&mut conn).expect("an in-memory database opens");
        Db {
            conn: Arc::new(SharedConn::new(conn)),
        }
    }

    fn prepare_conn(conn: &mut Connection) -> Result<()> {
        conn.pragma_update(None, "foreign_keys", true)?;
        Self::initialize(conn)
    }

    fn check_schema(conn: &Connection) -> Result<bool> {
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        let app: i64 = conn.query_row("PRAGMA application_id", [], |r| r.get(0))?;
        let structure = schema::structure(conn)?;
        if structure.is_empty() && version == 0 && app == 0 {
            return Ok(false);
        }
        if version == SCHEMA_VERSION && app == APPLICATION_ID && schema::matches(&structure)? {
            return Ok(true);
        }
        Err(invalid_schema())
    }

    fn initialize(conn: &mut Connection) -> Result<()> {
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if !Self::check_schema(&tx)? {
            schema::create(&tx)?;
            tx.pragma_update(None, "application_id", APPLICATION_ID)?;
            tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        }
        tx.commit()
    }

    /// The file with `fingerprint`, added when new.
    fn file(&self, fingerprint: &Fingerprint) -> Result<FileId> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO file (md5, size) VALUES (?1, ?2) ON CONFLICT (md5, size) DO NOTHING",
            params![fingerprint.md5, fingerprint.size as i64],
        )?;
        conn.query_row(
            "SELECT id FROM file WHERE md5 = ?1 AND size = ?2",
            params![fingerprint.md5, fingerprint.size as i64],
            |row| row.get(0),
        )
    }

    /// Note that the video at `url` was opened directly, and which file it
    /// is when its fingerprint is known, or when a source holds it there (a
    /// stream a shared device serves cannot be read for its fingerprint).
    /// Returns that file.
    pub fn opened(&self, url: &str, fingerprint: Option<&Fingerprint>) -> Option<FileId> {
        let conn = self.conn();
        logged(
            (|| {
                let file = match fingerprint {
                    Some(fingerprint) => Some(self.file(fingerprint)?),
                    None => conn
                        .query_row(
                            "SELECT file_id FROM address
                             WHERE path = ?1 AND file_id IS NOT NULL
                             ORDER BY seen_at DESC LIMIT 1",
                            [url],
                            |row| row.get(0),
                        )
                        .optional()?,
                };
                conn.execute(
                    "INSERT INTO address (source_id, path, file_id, size, seen_at) VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT (source_id, path) DO UPDATE SET
                         file_id = coalesce(excluded.file_id, file_id),
                         size = coalesce(excluded.size, size),
                         seen_at = excluded.seen_at",
                    params![
                        OPENED,
                        url,
                        file,
                        fingerprint.map(|fingerprint| fingerprint.size as i64),
                        now()
                    ],
                )?;
                Ok(file)
            })(),
            "remember an opened video",
        )
        .flatten()
    }

    /// Which file the video at `url` is, wherever it was seen.
    pub fn address_file(&self, url: &str) -> Option<FileId> {
        let conn = self.conn();
        logged(
            conn.query_row(
                "SELECT file_id FROM address
                     WHERE path = ?1 AND file_id IS NOT NULL
                     ORDER BY seen_at DESC LIMIT 1",
                [url],
                |row| row.get(0),
            )
            .optional(),
            "find an address's file",
        )
        .flatten()
    }

    /// Which file the video at `url` was last identified as, with its stored
    /// fingerprint and the timestamp (`seen_at`) when it was recorded.
    pub fn address_fingerprint(&self, url: &str) -> Option<(FileId, Fingerprint, i64)> {
        let conn = self.conn();
        logged(
            conn.query_row(
                "SELECT a.file_id, f.md5, f.size, a.seen_at
                     FROM address a
                     JOIN file f ON f.id = a.file_id
                     WHERE a.path = ?1
                       AND a.file_id IS NOT NULL
                       AND f.md5 IS NOT NULL
                       AND f.md5 != ''
                       AND f.size IS NOT NULL
                       AND f.size >= 0
                     ORDER BY a.seen_at DESC
                     LIMIT 1",
                [url],
                |row| {
                    let file_id: FileId = row.get(0)?;
                    let md5: String = row.get(1)?;
                    let size: i64 = row.get(2)?;
                    let seen_at: i64 = row.get(3)?;
                    Ok((
                        file_id,
                        Fingerprint {
                            md5,
                            size: size as u64,
                        },
                        seen_at,
                    ))
                },
            )
            .optional(),
            "find an address's fingerprint",
        )
        .flatten()
    }

    /// Where file `file` stopped and how long it is, in seconds.
    pub fn progress(&self, file: FileId) -> Option<(f64, f64)> {
        let conn = self.conn();
        logged(
            conn.query_row(
                "SELECT position, duration FROM progress WHERE file_id = ?1",
                [file],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional(),
            "read progress",
        )
        .flatten()
    }

    pub fn save_progress(&self, file: FileId, position: f64, duration: f64) {
        let conn = self.conn();
        logged(
            conn.execute(
                "INSERT INTO progress (file_id, position, duration, updated_at) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (file_id) DO UPDATE SET
                     position = excluded.position,
                     duration = excluded.duration,
                     updated_at = excluded.updated_at",
                params![file, position, duration, now()],
            ),
            "save progress",
        );
    }

    /// Put the video at `url`, opened directly, at the top of the recent
    /// ones, with where it stopped and its picture.
    pub fn remember(
        &self,
        url: &str,
        title: &str,
        still: Option<&str>,
        position: f64,
        duration: f64,
    ) {
        let conn = self.conn();
        logged(
            (|| {
                conn.execute(
                    "INSERT INTO address (source_id, path, seen_at) VALUES (?1, ?2, ?3)
                     ON CONFLICT (source_id, path) DO UPDATE SET seen_at = excluded.seen_at",
                    params![OPENED, url, now()],
                )?;
                conn.execute(
                    // Later than every other, even within one second.
                    "INSERT INTO recent (source_id, path, title, still, position, duration, played_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, max(?7, (SELECT coalesce(max(played_at), 0) + 1 FROM recent)))
                     ON CONFLICT (source_id, path) DO UPDATE SET
                         title = excluded.title,
                         still = coalesce(excluded.still, still),
                         position = excluded.position,
                         duration = excluded.duration,
                         played_at = excluded.played_at",
                    params![OPENED, url, title, still, position, duration, now()],
                )
            })(),
            "remember a recent video",
        );
    }

    /// The `limit` videos played last, newest first.
    pub fn recents(&self, limit: usize) -> Vec<Recent> {
        let conn = self.conn();
        logged(
            (|| {
                let mut statement = conn.prepare(
                    "SELECT path, title, still, position, duration FROM recent
                     ORDER BY played_at DESC LIMIT ?1",
                )?;
                let rows = statement.query_map([limit as i64], |row| {
                    Ok(Recent {
                        url: row.get(0)?,
                        title: row.get(1)?,
                        still: row.get(2)?,
                        position: row.get(3)?,
                        duration: row.get(4)?,
                    })
                })?;
                rows.collect()
            })(),
            "read recent videos",
        )
        .unwrap_or_default()
    }

    /// Every picture a recent video names.
    pub fn stills(&self) -> Vec<String> {
        let conn = self.conn();
        logged(
            (|| {
                let mut statement =
                    conn.prepare("SELECT still FROM recent WHERE still IS NOT NULL")?;
                let rows = statement.query_map([], |row| row.get(0))?;
                rows.collect()
            })(),
            "read pictures",
        )
        .unwrap_or_default()
    }

    /// A small value the app keeps, such as the signed-in account's name.
    pub fn setting(&self, key: &str) -> Option<String> {
        let conn = self.conn();
        logged(
            conn.query_row("SELECT value FROM setting WHERE key = ?1", [key], |row| {
                row.get(0)
            })
            .optional(),
            "read a setting",
        )
        .flatten()
    }

    /// Read a setting without treating a storage failure as a missing value.
    pub fn try_setting(&self, key: &str) -> crate::catalog::Result<Option<String>> {
        let conn = self.conn();
        Ok(conn
            .query_row("SELECT value FROM setting WHERE key = ?1", [key], |row| {
                row.get(0)
            })
            .optional()?)
    }

    /// Atomically read, transform and replace one setting across connections.
    /// The callback returns the new value and its result; errors leave it intact.
    /// It runs under the write transaction and must not re-enter this database.
    pub fn update_setting<T>(
        &self,
        key: &str,
        update: impl FnOnce(Option<&str>) -> crate::catalog::Result<(Option<String>, T)>,
    ) -> crate::catalog::Result<T> {
        let conn = self.conn();
        let tx = catalog::transaction(&conn)?;
        let old: Option<String> = tx
            .query_row("SELECT value FROM setting WHERE key = ?1", [key], |row| {
                row.get(0)
            })
            .optional()?;
        let (value, result) = update(old.as_deref())?;
        match value {
            Some(value) => tx.execute(
                "INSERT INTO setting (key, value) VALUES (?1, ?2)
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )?,
            None => tx.execute("DELETE FROM setting WHERE key = ?1", [key])?,
        };
        tx.commit()?;
        Ok(result)
    }

    /// Keep `value` as `key`, or forget `key` when `value` is `None`.
    pub fn set_setting(&self, key: &str, value: Option<&str>) {
        let conn = self.conn();
        let result = match value {
            Some(value) => conn.execute(
                "INSERT INTO setting (key, value) VALUES (?1, ?2)
                 ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                params![key, value],
            ),
            None => conn.execute("DELETE FROM setting WHERE key = ?1", [key]),
        };
        logged(result, "save a setting");
    }

    /// Apply multiple setting writes/deletes in a single SQLite transaction.
    pub fn set_settings_batch(&self, pairs: &[(String, Option<String>)]) {
        if pairs.is_empty() {
            return;
        }
        let conn = self.conn();
        logged(
            (|| -> Result<()> {
                let tx = catalog::transaction(&conn).map_err(sql_error)?;
                let mut upsert = tx.prepare(
                    "INSERT INTO setting (key, value) VALUES (?1, ?2)
                     ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                )?;
                let mut delete = tx.prepare("DELETE FROM setting WHERE key = ?1")?;
                for (key, value) in pairs {
                    match value {
                        Some(v) => {
                            upsert.execute(params![key, v])?;
                        }
                        None => {
                            delete.execute([key])?;
                        }
                    }
                }
                drop(upsert);
                drop(delete);
                tx.commit()?;
                Ok(())
            })(),
            "save a batch of settings",
        );
    }

    /// Apply multiple setting writes/deletes in a single SQLite transaction,
    /// skipping keys whose stored value already matches and opening no write
    /// transaction at all when nothing changed. Returns the keys that changed.
    pub fn set_settings_if_changed(&self, pairs: &[(String, Option<String>)]) -> Vec<String> {
        if pairs.is_empty() {
            return Vec::new();
        }
        let conn = self.conn();
        logged(
            (|| -> Result<Vec<String>> {
                let mut latest: Vec<(&str, Option<&str>)> = Vec::with_capacity(pairs.len());
                let mut index: std::collections::HashMap<&str, usize> =
                    std::collections::HashMap::with_capacity(pairs.len());
                for (key, value) in pairs {
                    let k = key.as_str();
                    if let Some(&pos) = index.get(k) {
                        latest[pos].1 = value.as_deref();
                    } else {
                        index.insert(k, latest.len());
                        latest.push((k, value.as_deref()));
                    }
                }
                let mut select = conn.prepare("SELECT value FROM setting WHERE key = ?1")?;
                let mut to_write: Vec<(&str, Option<&str>)> = Vec::new();
                for (key, value) in latest {
                    let current: Option<String> = select
                        .query_row([key], |row| row.get(0))
                        .optional()?;
                    if current.as_deref() != value {
                        to_write.push((key, value));
                    }
                }
                drop(select);
                if to_write.is_empty() {
                    return Ok(Vec::new());
                }
                let tx = catalog::transaction(&conn).map_err(sql_error)?;
                let mut upsert = tx.prepare(
                    "INSERT INTO setting (key, value) VALUES (?1, ?2)
                     ON CONFLICT (key) DO UPDATE SET value = excluded.value",
                )?;
                let mut delete = tx.prepare("DELETE FROM setting WHERE key = ?1")?;
                let mut changed = Vec::with_capacity(to_write.len());
                for (key, value) in to_write {
                    match value {
                        Some(v) => {
                            upsert.execute(params![key, v])?;
                        }
                        None => {
                            delete.execute([key])?;
                        }
                    }
                    changed.push(key.to_string());
                }
                drop(upsert);
                drop(delete);
                tx.commit()?;
                Ok(changed)
            })(),
            "save changed settings",
        )
        .unwrap_or_default()
    }

    /// Keep what the app knows of an anime, by its dandanplay id.
    pub fn remember_anime(&self, anime: &Anime) {
        let conn = self.conn();
        logged(
            conn.execute(
                "INSERT INTO anime (dandanplay_id, title, image, updated_at) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (dandanplay_id) DO UPDATE SET
                     title = excluded.title,
                     image = excluded.image,
                     updated_at = excluded.updated_at",
                params![anime.dandanplay_id, anime.title, anime.image, now()],
            ),
            "remember an anime",
        );
    }

    /// Batch-insert or update multiple anime rows in a single SQLite transaction.
    pub fn remember_animes(&self, animes: &[Anime]) {
        if animes.is_empty() {
            return;
        }
        let conn = self.conn();
        logged(
            (|| -> Result<()> {
                let tx = catalog::transaction(&conn).map_err(sql_error)?;
                let ts = now();
                let mut stmt = tx.prepare(
                    "INSERT INTO anime (dandanplay_id, title, image, updated_at) VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT (dandanplay_id) DO UPDATE SET
                         title = excluded.title,
                         image = excluded.image,
                         updated_at = excluded.updated_at",
                )?;
                for anime in animes {
                    stmt.execute(params![anime.dandanplay_id, anime.title, anime.image, ts])?;
                }
                drop(stmt);
                tx.commit()?;
                Ok(())
            })(),
            "remember a batch of anime",
        );
    }

    /// File `file` is `episode` of `anime`; `manual` when the user said so.
    /// Automatic matching leaves a file the user matched or unlinked alone.
    pub fn link_episode(&self, file: FileId, anime: &Anime, episode: &Episode, manual: bool) {
        let conn = self.conn();
        logged(
            (|| {
                let tx = catalog::transaction(&conn).map_err(sql_error)?;
                self.link(file, anime, episode, manual)?;
                tx.commit()
            })(),
            "link a file to its episode",
        );
    }

    fn link(&self, file: FileId, anime: &Anime, episode: &Episode, manual: bool) -> Result<usize> {
        let conn = self.conn();
        if self.catalog_binding(file).map_err(sql_error)?.is_some() {
            return Ok(0);
        }
        conn.execute(
            "INSERT INTO anime (dandanplay_id, title, image, updated_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (dandanplay_id) DO UPDATE SET
                 title = excluded.title,
                 image = CASE WHEN excluded.image = '' THEN image ELSE excluded.image END,
                 updated_at = excluded.updated_at",
            params![anime.dandanplay_id, anime.title, anime.image, now()],
        )?;
        conn.execute(
            "INSERT INTO episode (anime_id, number, dandanplay_id, title)
             VALUES ((SELECT id FROM anime WHERE dandanplay_id = ?1), ?2, ?3, ?4)
             ON CONFLICT (dandanplay_id) DO UPDATE SET
                 anime_id = excluded.anime_id,
                 number = excluded.number,
                 title = excluded.title",
            params![
                anime.dandanplay_id,
                episode.number,
                episode.dandanplay_id,
                episode.title
            ],
        )?;
        let changed = conn.execute(
            "UPDATE file SET
                 episode_id = (SELECT id FROM episode WHERE dandanplay_id = ?2),
                 matched_by = ?3
             WHERE id = ?1 AND (?3 = 'manual' OR matched_by IS NULL OR matched_by = 'auto')",
            params![
                file,
                episode.dandanplay_id,
                if manual { "manual" } else { "auto" }
            ],
        )?;
        Ok(changed)
    }

    /// Which episode of which anime file `file` is, once it was matched.
    pub fn file_episode(&self, file: FileId) -> Option<(Anime, Episode)> {
        let conn = self.conn();
        logged(
            conn.query_row(
                "SELECT a.dandanplay_id, a.title, a.image, e.dandanplay_id, e.number, e.title
                     FROM file f JOIN episode e ON e.id = f.episode_id JOIN anime a ON a.id = e.anime_id
                     WHERE f.id = ?1",
                [file],
                |row| {
                    Ok((
                        Anime { dandanplay_id: row.get(0)?, title: row.get(1)?, image: row.get(2)? },
                        Episode { dandanplay_id: row.get(3)?, number: row.get(4)?, title: row.get(5)? },
                    ))
                },
            )
            .optional(),
            "read a file's episode",
        )
        .flatten()
    }

    /// The files the user has of anime `dandanplay_id`, one per episode:
    /// the address seen last, with the file's progress.
    pub fn episode_files(&self, dandanplay_id: i64) -> Vec<EpisodeFile> {
        let conn = self.conn();
        let rows = logged(
            (|| {
                let mut statement = conn.prepare(
                    "SELECT e.dandanplay_id, e.number, e.title, ad.path,
                            coalesce(p.position, 0), coalesce(p.duration, 0)
                     FROM episode e
                     JOIN anime a ON a.id = e.anime_id
                     JOIN file f ON f.episode_id = e.id
                     JOIN address ad ON ad.file_id = f.id
                     LEFT JOIN progress p ON p.file_id = f.id
                     WHERE a.dandanplay_id = ?1
                     ORDER BY e.number, ad.seen_at DESC",
                )?;
                let rows = statement.query_map([dandanplay_id], |row| {
                    Ok(EpisodeFile {
                        episode: Episode {
                            dandanplay_id: row.get(0)?,
                            number: row.get(1)?,
                            title: row.get(2)?,
                        },
                        url: row.get(3)?,
                        position: row.get(4)?,
                        duration: row.get(5)?,
                    })
                })?;
                rows.collect::<Result<Vec<_>>>()
            })(),
            "read an anime's files",
        )
        .unwrap_or_default();
        let mut files: Vec<EpisodeFile> = Vec::new();
        for file in rows {
            if files
                .last()
                .is_none_or(|last| last.episode.dandanplay_id != file.episode.dandanplay_id)
            {
                files.push(file);
            }
        }
        files
    }

    /// The anime being watched, the one played last first: the recent
    /// videos that are episodes, one per anime.
    pub fn watching(&self, limit: usize) -> Vec<Watching> {
        let conn = self.conn();
        let rows = logged(
            (|| {
                let mut statement = conn.prepare(
                    "SELECT a.dandanplay_id, a.title, a.image, e.dandanplay_id, e.number, e.title,
                            r.path, r.still, coalesce(p.position, r.position), coalesce(p.duration, r.duration)
                     FROM recent r
                     JOIN address ad ON ad.source_id = r.source_id AND ad.path = r.path
                     JOIN file f ON f.id = ad.file_id
                     JOIN episode e ON e.id = f.episode_id
                     JOIN anime a ON a.id = e.anime_id
                     LEFT JOIN progress p ON p.file_id = f.id
                     ORDER BY r.played_at DESC",
                )?;
                let rows = statement.query_map([], |row| {
                    Ok(Watching {
                        anime: Anime { dandanplay_id: row.get(0)?, title: row.get(1)?, image: row.get(2)? },
                        episode: Episode { dandanplay_id: row.get(3)?, number: row.get(4)?, title: row.get(5)? },
                        url: row.get(6)?,
                        still: row.get(7)?,
                        position: row.get(8)?,
                        duration: row.get(9)?,
                    })
                })?;
                rows.collect::<Result<Vec<_>>>()
            })(),
            "read what is being watched",
        )
        .unwrap_or_default();
        let mut watching: Vec<Watching> = Vec::new();
        for row in rows {
            if watching.len() < limit
                && !watching
                    .iter()
                    .any(|seen| seen.anime.dandanplay_id == row.anime.dandanplay_id)
            {
                watching.push(row);
            }
        }
        watching
    }

    /// The anime the user has files of, in `source` or anywhere, the one
    /// seen last first.
    pub fn shelf(&self, source: Option<i64>) -> Vec<Shelf> {
        let conn = self.conn();
        logged(
            (|| {
                let mut statement = conn.prepare(
                    "SELECT a.dandanplay_id, a.title, a.image,
                            count(DISTINCT e.id),
                            count(DISTINCT CASE WHEN p.duration > 0 AND p.position >= 0.9 * p.duration THEN e.id END),
                            min(ad.seen_at), max(ad.seen_at)
                     FROM anime a
                     JOIN episode e ON e.anime_id = a.id
                     JOIN file f ON f.episode_id = e.id
                     JOIN address ad ON ad.file_id = f.id
                     LEFT JOIN progress p ON p.file_id = f.id
                     WHERE ?1 IS NULL OR ad.source_id = ?1
                     GROUP BY a.id
                     ORDER BY max(ad.seen_at) DESC, a.id DESC",
                )?;
                let rows = statement.query_map([source], |row| {
                    Ok(Shelf {
                        anime: Anime { dandanplay_id: row.get(0)?, title: row.get(1)?, image: row.get(2)? },
                        episodes: row.get(3)?,
                        watched: row.get(4)?,
                        added: row.get(5)?,
                        seen: row.get(6)?,
                    })
                })?;
                rows.collect()
            })(),
            "read the library",
        )
        .unwrap_or_default()
    }

    /// The file with `fingerprint`, added when new.
    pub fn file_id(&self, fingerprint: &Fingerprint) -> Option<FileId> {
        logged(self.file(fingerprint), "find a file")
    }

    /// Add a source of kind `kind` at `location` holding `content`, or find
    /// the one there.
    pub fn add_source(&self, kind: &str, name: &str, location: &str, content: &str) -> Option<i64> {
        let conn = self.conn();
        logged(
            (|| {
                let known = conn
                    .query_row(
                        "SELECT id FROM source WHERE kind = ?1 AND location = ?2",
                        params![kind, location],
                        |row| row.get(0),
                    )
                    .optional()?;
                if let Some(id) = known {
                    return Ok(id);
                }
                conn.execute(
                    "INSERT INTO source (kind, name, location, added_at, content) VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![kind, name, location, now(), content],
                )?;
                Ok(conn.last_insert_rowid())
            })(),
            "add a source",
        )
    }

    /// Source `id` is called `name` and is at `location` from now on.
    pub fn set_source(&self, id: i64, name: &str, location: &str) {
        let conn = self.conn();
        logged(
            conn.execute(
                "UPDATE source SET name = ?2, location = ?3 WHERE id = ?1 AND id != ?4",
                params![id, name, location, OPENED],
            ),
            "change a source",
        );
    }

    /// Source `id` holds `content` from now on.
    pub fn set_source_content(&self, id: i64, content: &str) {
        let conn = self.conn();
        logged(
            conn.execute(
                "UPDATE source SET content = ?2 WHERE id = ?1",
                params![id, content],
            ),
            "change what a source holds",
        );
    }

    /// The fingerprint of file `file`.
    pub fn fingerprint_of(&self, file: FileId) -> Option<Fingerprint> {
        let conn = self.conn();
        logged(
            conn.query_row(
                "SELECT md5, size FROM file WHERE id = ?1 AND md5 IS NOT NULL",
                [file],
                |row| {
                    Ok(Fingerprint {
                        md5: row.get(0)?,
                        size: row.get::<_, i64>(1)? as u64,
                    })
                },
            )
            .optional(),
            "read a fingerprint",
        )
        .flatten()
    }

    /// Forget source `id` and its addresses; the files and what they were
    /// matched to stay, for the same videos elsewhere.
    pub fn remove_source(&self, id: i64) {
        let conn = self.conn();
        logged(
            conn.execute(
                "DELETE FROM source WHERE id = ?1 AND id != ?2",
                params![id, OPENED],
            ),
            "remove a source",
        );
    }

    /// The sources the user added, the first added first.
    pub fn sources(&self) -> Vec<Source> {
        let conn = self.conn();
        logged(
            (|| {
                let mut statement = conn.prepare(
                    "SELECT s.id, s.kind, s.name, s.location, s.content, count(ad.path),
                            count(CASE WHEN ad.path IS NOT NULL AND NOT EXISTS(SELECT 1 FROM file_binding_item bi WHERE bi.file_id=f.id) THEN 1 END)
                     FROM source s
                     LEFT JOIN address ad ON ad.source_id = s.id
                     LEFT JOIN file f ON f.id = ad.file_id
                     WHERE s.id != ?1
                     GROUP BY s.id
                     ORDER BY s.added_at, s.id",
                )?;
                let rows = statement.query_map([OPENED], |row| {
                    Ok(Source {
                        id: row.get(0)?,
                        kind: row.get(1)?,
                        name: row.get(2)?,
                        location: row.get(3)?,
                        content: row.get(4)?,
                        files: row.get(5)?,
                        unmatched: row.get(6)?,
                    })
                })?;
                rows.collect()
            })(),
            "read the sources",
        )
        .unwrap_or_default()
    }

    /// The videos source `source` held when it was last scanned.
    pub fn seen(&self, source: i64) -> Vec<Seen> {
        let conn = self.conn();
        logged(
            (|| {
                let mut statement = conn.prepare(
                    "SELECT ad.path, coalesce(ad.size, -1), coalesce(ad.modified, -1), f.md5, f.size,
                            EXISTS(SELECT 1 FROM file_binding_item bi WHERE bi.file_id=f.id),
                            coalesce(b.decision IN ('manual','blocked'),0),
                            CASE WHEN b.decision='auto' AND EXISTS(
                                SELECT 1 FROM file_binding_item bi JOIN media_node mn ON mn.id=bi.media_id
                                WHERE bi.file_id=f.id AND mn.tmdb_id IS NULL
                            ) THEN 1 ELSE 0 END
                     FROM address ad LEFT JOIN file f ON f.id = ad.file_id
                     LEFT JOIN file_binding b ON b.file_id=f.id
                     WHERE ad.source_id = ?1",
                )?;
                let rows = statement.query_map([source], |row| {
                    let md5: Option<String> = row.get(3)?;
                    let size: Option<i64> = row.get(4)?;
                    Ok(Seen {
                        url: row.get(0)?,
                        size: row.get(1)?,
                        modified: row.get(2)?,
                        fingerprint: md5.zip(size).map(|(md5, size)| Fingerprint { md5, size: size as u64 }),
                        matched: row.get(5)?,
                        decided: row.get(6)?,
                        fallback: row.get(7)?,
                    })
                })?;
                rows.collect()
            })(),
            "read what a source held",
        )
        .unwrap_or_default()
    }

    /// The video at `url` in `source` is `size` bytes, changed at
    /// `modified`, and is the file with `fingerprint` when it could be
    /// read. Returns that file.
    pub fn saw(
        &self,
        source: i64,
        url: &str,
        size: i64,
        modified: i64,
        fingerprint: Option<&Fingerprint>,
    ) -> Option<FileId> {
        let conn = self.conn();
        logged(
            (|| {
                let file = fingerprint.map(|fingerprint| self.file(fingerprint)).transpose()?;
                conn.execute(
                    "INSERT INTO address (source_id, path, file_id, size, modified, seen_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                     ON CONFLICT (source_id, path) DO UPDATE SET
                         file_id = excluded.file_id,
                         size = excluded.size,
                         modified = excluded.modified,
                         seen_at = excluded.seen_at",
                    params![source, url, file, size, modified, now()],
                )?;
                Ok(file)
            })(),
            "note a scanned video",
        )
        .flatten()
    }

    /// Source `source` no longer holds the videos at `urls`.
    pub fn forget(&self, source: i64, urls: &[String]) {
        let conn = self.conn();
        logged(
            (|| {
                let transaction = conn.unchecked_transaction()?;
                for url in urls {
                    transaction.execute(
                        "DELETE FROM address WHERE source_id = ?1 AND path = ?2",
                        params![source, url],
                    )?;
                }
                transaction.commit()
            })(),
            "forget videos gone from a source",
        );
    }

    /// The videos of `source`, or of every source the user added, by
    /// address, with what each was matched to.
    pub fn entries(&self, source: Option<i64>) -> Vec<Entry> {
        let conn = self.conn();
        logged(
            (|| {
                let mut statement = conn.prepare(
                    "SELECT ad.rowid, ad.source_id, ad.path, ad.file_id, a.dandanplay_id, a.title, a.image,
                            e.dandanplay_id, e.number, e.title, coalesce(b.decision IN ('manual','blocked'), 0)
                     FROM address ad
                     LEFT JOIN file f ON f.id = ad.file_id
                     LEFT JOIN file_binding b ON b.file_id=f.id
                     LEFT JOIN episode e ON e.id = f.episode_id
                     LEFT JOIN anime a ON a.id = e.anime_id
                     WHERE ad.source_id != ?1 AND (?2 IS NULL OR ad.source_id = ?2)
                     ORDER BY ad.source_id, ad.path",
                )?;
                let rows = statement.query_map(params![OPENED, source], |row| {
                    let anime: Option<i64> = row.get(4)?;
                    let matched = match anime {
                        Some(dandanplay_id) => Some((
                            Anime { dandanplay_id, title: row.get(5)?, image: row.get(6)? },
                            Episode { dandanplay_id: row.get(7)?, number: row.get::<_, Option<i64>>(8)?.unwrap_or(0), title: row.get(9)? },
                        )),
                        None => None,
                    };
                    Ok(Entry { key: row.get(0)?, source: row.get(1)?, url: row.get(2)?, file: row.get(3)?, matched, manual: row.get(10)? })
                })?;
                rows.collect()
            })(),
            "read a source's videos",
        )
        .unwrap_or_default()
    }

    /// Files `links` are those episodes of `anime`, as the user said, all
    /// of them or, when one cannot be written, none.
    pub fn link_files(&self, anime: &Anime, links: &[(FileId, Episode)]) -> bool {
        let conn = self.conn();
        logged(
            (|| {
                let transaction = catalog::transaction(&conn).map_err(sql_error)?;
                for (file, episode) in links {
                    self.link(*file, anime, episode, true)?;
                }
                transaction.commit()
            })(),
            "match files",
        )
        .is_some()
    }

    /// The user says file `file` is no episode they know; scans leave it so.
    pub fn unlink(&self, file: FileId) {
        let conn = self.conn();
        logged(
            (|| {
                let tx = catalog::transaction(&conn).map_err(sql_error)?;
                tx.execute(
                    "UPDATE file SET episode_id=NULL,matched_by='none' WHERE id=?1",
                    [file],
                )?;
                tx.commit()
            })(),
            "unlink a file",
        );
    }

    pub fn anime(&self, dandanplay_id: i64) -> Option<Anime> {
        let conn = self.conn();
        logged(
            conn.query_row(
                "SELECT dandanplay_id, title, image FROM anime WHERE dandanplay_id = ?1",
                [dandanplay_id],
                |row| {
                    Ok(Anime {
                        dandanplay_id: row.get(0)?,
                        title: row.get(1)?,
                        image: row.get(2)?,
                    })
                },
            )
            .optional(),
            "read an anime",
        )
        .flatten()
    }

    /// What the user marked anime `dandanplay_id` as, and its score.
    pub fn mark(&self, dandanplay_id: i64) -> Mark {
        let conn = self.conn();
        logged(
            conn.query_row(
                "SELECT m.status, m.rating FROM anime_mark m JOIN anime a ON a.id = m.anime_id
                     WHERE a.dandanplay_id = ?1",
                [dandanplay_id],
                |row| {
                    Ok(Mark {
                        status: row.get(0)?,
                        rating: row.get(1)?,
                    })
                },
            )
            .optional(),
            "read an anime's mark",
        )
        .flatten()
        .unwrap_or_default()
    }

    /// Keep `mark` as what the user marked `anime` as.
    pub fn set_mark(&self, anime: &Anime, mark: &Mark) {
        let conn = self.conn();
        logged(
            (|| {
                self.keep_anime(anime)?;
                conn.execute(
                    "INSERT INTO anime_mark (anime_id, status, rating, updated_at)
                     VALUES ((SELECT id FROM anime WHERE dandanplay_id = ?1), ?2, ?3, ?4)
                     ON CONFLICT (anime_id) DO UPDATE SET
                         status = excluded.status,
                         rating = excluded.rating,
                         updated_at = excluded.updated_at",
                    params![anime.dandanplay_id, mark.status, mark.rating, now()],
                )
            })(),
            "save an anime's mark",
        );
    }

    /// The numbers of the episodes of anime `dandanplay_id` marked watched.
    pub fn watched_numbers(&self, dandanplay_id: i64) -> Vec<i64> {
        let conn = self.conn();
        logged(
            (|| {
                let mut statement = conn.prepare(
                    "SELECT DISTINCT e.number FROM watched w
                     JOIN episode e ON e.id = w.episode_id
                     JOIN anime a ON a.id = e.anime_id
                     WHERE a.dandanplay_id = ?1 AND e.number IS NOT NULL
                     ORDER BY e.number",
                )?;
                let rows = statement.query_map([dandanplay_id], |row| row.get(0))?;
                rows.collect()
            })(),
            "read the watched episodes",
        )
        .unwrap_or_default()
    }

    /// Mark `episode` of `anime` watched, or not; `manual` when the user
    /// marked it. An episode without a file gets a row of its own, by its
    /// number, and by its id when it has one.
    pub fn set_watched(&self, anime: &Anime, episode: &Episode, watched: bool, manual: bool) {
        logged(
            self.mark_watched(anime, episode, watched, manual),
            "mark an episode watched",
        );
    }

    fn mark_watched(
        &self,
        anime: &Anime,
        episode: &Episode,
        watched: bool,
        manual: bool,
    ) -> Result<()> {
        let conn = self.conn();
        self.keep_anime(anime)?;
        let anime_row: i64 = conn.query_row(
            "SELECT id FROM anime WHERE dandanplay_id = ?1",
            [anime.dandanplay_id],
            |row| row.get(0),
        )?;
        if !watched {
            conn.execute(
                "DELETE FROM watched WHERE episode_id IN
                     (SELECT id FROM episode WHERE anime_id = ?1 AND number = ?2)",
                params![anime_row, episode.number],
            )?;
            return Ok(());
        }
        let id = (episode.dandanplay_id != 0).then_some(episode.dandanplay_id);
        let find = |conn: &Connection| {
            conn.query_row(
                "SELECT id FROM episode
                 WHERE (anime_id = ?1 AND number = ?2) OR (?3 IS NOT NULL AND dandanplay_id = ?3)
                 ORDER BY dandanplay_id IS NULL, id LIMIT 1",
                params![anime_row, episode.number, id],
                |row| row.get::<_, i64>(0),
            )
            .optional()
        };
        let row = match find(&conn)? {
            Some(row) => row,
            None => {
                conn.execute(
                    "INSERT INTO episode (anime_id, number, dandanplay_id, title) VALUES (?1, ?2, ?3, ?4)",
                    params![anime_row, episode.number, id, episode.title],
                )?;
                conn.last_insert_rowid()
            }
        };
        conn.execute(
            "INSERT INTO watched (episode_id, at, manual) VALUES (?1, ?2, ?3)
             ON CONFLICT (episode_id) DO UPDATE SET manual = max(manual, excluded.manual)",
            params![row, now(), manual],
        )?;
        Ok(())
    }

    /// The anime's row, its picture kept when `anime` has none.
    fn keep_anime(&self, anime: &Anime) -> Result<usize> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO anime (dandanplay_id, title, image, updated_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (dandanplay_id) DO UPDATE SET
                 title = CASE WHEN excluded.title = '' THEN title ELSE excluded.title END,
                 image = CASE WHEN excluded.image = '' THEN image ELSE excluded.image END",
            params![anime.dandanplay_id, anime.title, anime.image, now()],
        )
    }
}

#[cfg(test)]
mod address_fingerprint_tests {
    use super::*;

    #[test]
    fn address_fingerprint_returns_latest_stored_fingerprint_and_ignores_missing() {
        let db = Db::in_memory();
        let url = "file:///Videos/ep01.mkv";
        assert!(db.address_fingerprint(url).is_none());

        // An address without a file fingerprint returns None.
        assert!(db.opened(url, None).is_none());
        assert!(db.address_fingerprint(url).is_none());

        let fp = Fingerprint {
            md5: "0123456789abcdef0123456789abcdef".into(),
            size: 123_456_789,
        };
        let file_id = db.opened(url, Some(&fp)).unwrap();
        let (found_id, found_fp, seen_at) = db.address_fingerprint(url).unwrap();
        assert_eq!(found_id, file_id);
        assert_eq!(found_fp, fp);
        assert!(seen_at > 0);
    }

    #[test]
    fn address_fingerprint_ignores_empty_md5() {
        let db = Db::in_memory();
        let url = "file:///Videos/empty_md5.mkv";
        let fp = Fingerprint {
            md5: String::new(),
            size: 4096,
        };
        db.opened(url, Some(&fp)).unwrap();
        assert!(db.address_fingerprint(url).is_none());
    }
}
