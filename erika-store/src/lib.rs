//! What Erika keeps on the device, in one SQLite database in the app's data
//! folder (`bern::storage::data_dir`), as design/index.html's storage plan
//! lays it out:
//!
//! - an **address** is where a video is: a source and a path in it;
//! - a **file** is which video it is: the MD5 of its first 16 MiB and its
//!   size, so the same video in two places, or moved, is one file;
//! - an **episode** of an **anime** is what the video is, linked from the
//!   file, with the ids of the services that know it.
//!
//! Playback progress and the danmaku offset belong to the file (versions of
//! one episode differ in timing); "watched" belongs to the episode. Copies
//! of what services return, which can be fetched again, go to the cache
//! folder instead, and secrets to the system's credential store.
//!
//! Every engine opens its own connection; the shell and the modules share
//! the file. An engine without a host (tests) gets a database in memory of
//! its own, and the browser keeps nothing beyond the session.

#[cfg(not(target_arch = "wasm32"))]
mod sqlite;
#[cfg(not(target_arch = "wasm32"))]
pub use sqlite::Db;

#[cfg(any(target_arch = "wasm32", test))]
#[cfg_attr(test, allow(dead_code))]
mod session;
#[cfg(target_arch = "wasm32")]
pub use session::Db;

pub mod account_sync;
#[cfg(test)]
mod account_sync_contract;
pub mod catalog;
pub mod catalog_context;
pub mod catalog_danmaku;
mod catalog_identity;
pub mod catalog_images;
mod catalog_mark;
#[cfg(test)]
mod catalog_mark_contract;
mod catalog_requests;
mod catalog_resolution;
mod catalog_snapshot;
mod catalog_watch;
pub mod plugin_sources;
#[cfg(test)]
mod plugin_sources_contract;
pub mod portable;

/// A file's identity: the MD5 of its first 16 MiB, in hex, and its size in
/// bytes. dandanplay matches a video by these two.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fingerprint {
    pub md5: String,
    pub size: u64,
}

/// How much of a file its fingerprint reads.
pub const FINGERPRINT_BYTES: u64 = 16 << 20;

/// MD5 of 0 bytes.
pub const EMPTY_MD5: &str = "d41d8cd98f00b204e9800998ecf8427e";

/// MD5 of [`FINGERPRINT_BYTES`] (16 MiB) of all-zero bytes, commonly produced
/// by sparse/preallocated torrent files or zeroed/corrupted media.
pub const ZERO_FINGERPRINT_MD5: &str = "2c7ab85a893283e98c931e9511add182";

impl Fingerprint {
    /// True when this fingerprint represents an empty or all-zero 16 MiB head,
    /// which is heavily polluted in public hash databases and must never be
    /// trusted as a real media identity.
    pub fn is_degenerate(&self) -> bool {
        self.size == 0
            || self.md5.eq_ignore_ascii_case(EMPTY_MD5)
            || self.md5.eq_ignore_ascii_case(ZERO_FINGERPRINT_MD5)
    }
}

/// The fingerprint of a file of `size` bytes, read from its start.
///
/// Rejects empty files and files whose first 16 MiB contain only zero bytes
/// (e.g. preallocated/sparse downloads or corrupted zeroed files) so they are
/// never persisted as a poisoned identity and will be re-read once real data
/// is written.
pub fn fingerprint(file: impl std::io::Read, size: u64) -> std::io::Result<Fingerprint> {
    use md5::{Digest, Md5};
    use std::io::Read;
    if size == 0 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "cannot fingerprint an empty file",
        ));
    }
    let mut hasher = Md5::new();
    let mut head = file.take(FINGERPRINT_BYTES);
    let mut buffer = vec![0; 1 << 20];
    let mut total_read = 0u64;
    let mut any_nonzero = false;
    loop {
        let read = head.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        total_read += read as u64;
        if !any_nonzero && buffer[..read].iter().any(|&byte| byte != 0) {
            any_nonzero = true;
        }
        hasher.update(&buffer[..read]);
    }
    if total_read == 0 || !any_nonzero {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "file header contains only zero bytes",
        ));
    }
    let md5 = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Ok(Fingerprint { md5, size })
}

/// The identity of a file row.
pub type FileId = i64;

/// A video played lately, newest first in [`Db::recents`].
#[derive(Clone, Debug, PartialEq)]
pub struct Recent {
    /// What plays it again: a `file:` or `http(s):` URL.
    pub url: String,
    pub title: String,
    /// A picture of it, a file in the cache folder, when one was taken.
    pub still: Option<String>,
    /// Where it stopped and how long it is, in seconds.
    pub position: f64,
    pub duration: f64,
}

/// One entry in the detailed watch history (bound canonical works as well as
/// unbound local files and network streams), newest first in [`Db::watch_history`].
#[derive(Clone, Debug, PartialEq)]
pub struct WatchHistoryEntry {
    pub url: String,
    /// Canonical work title when bound to a work, otherwise the recorded recent title.
    pub title: String,
    pub still: Option<String>,
    pub position: f64,
    pub duration: f64,
    pub played_at: i64,
    /// Set only when bound to a canonical work (`node.kind.work()`).
    pub work_id: Option<erika_catalog::MediaId>,
    pub episode_id: Option<erika_catalog::MediaId>,
    pub season: Option<i64>,
    pub episode: Option<i64>,
    pub backdrop: Option<String>,
    pub poster: Option<String>,
}

/// An anime as the app last saw it, by its dandanplay id.
#[derive(Clone, Debug, PartialEq)]
pub struct Anime {
    pub dandanplay_id: i64,
    pub title: String,
    /// Its poster, an `https:` URL.
    pub image: String,
}

/// What the user marked an anime as, in the anime module's words, and the
/// score they gave it, 1 to 10 or 0.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mark {
    pub status: Option<String>,
    pub rating: i64,
}

/// An episode, by its dandanplay id, and its number within its anime.
#[derive(Clone, Debug, PartialEq)]
pub struct Episode {
    pub dandanplay_id: i64,
    pub number: i64,
    pub title: String,
}

/// A file the user has of an episode: where it was seen last and where it
/// stopped.
#[derive(Clone, Debug, PartialEq)]
pub struct EpisodeFile {
    pub episode: Episode,
    pub url: String,
    pub position: f64,
    pub duration: f64,
}

/// An anime being watched: the episode played last, from where.
#[derive(Clone, Debug, PartialEq)]
pub struct Watching {
    pub anime: Anime,
    pub episode: Episode,
    pub url: String,
    pub still: Option<String>,
    pub position: f64,
    pub duration: f64,
}

/// An anime the user has files of: how many of its episodes, how many of
/// them watched to the end, and when one was first and last seen.
#[derive(Clone, Debug, PartialEq)]
pub struct Shelf {
    pub anime: Anime,
    pub episodes: i64,
    pub watched: i64,
    pub added: i64,
    pub seen: i64,
}

/// A place the library scans, a folder on this device, with how many
/// videos the last scan found there and how many of them are not matched.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    pub id: i64,
    /// What it is: `folder`.
    pub kind: String,
    pub name: String,
    /// Where it is: a `file:` URL.
    pub location: String,
    /// What it holds: `anime`, `series` or `movie`.
    pub content: String,
    pub files: i64,
    pub unmatched: i64,
}

/// A video a source holds, as the last scan left it: its address, how big
/// it was and when it was changed then, which file it is, and whether the
/// file is matched or the user decided what it is (matched it by hand or
/// unlinked it), which scans leave alone.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub url: String,
    pub size: i64,
    pub modified: i64,
    pub fingerprint: Option<Fingerprint>,
    pub matched: bool,
    pub decided: bool,
    /// True when the file currently holds an automatic non-TMDB fallback
    /// binding (e.g. dandanplay) that should still upgrade once TMDB resolves.
    pub fallback: bool,
}

/// A video in a source and what it was matched to, for browsing the source.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// Which address it is, for as long as the address stays.
    pub key: i64,
    pub source: i64,
    pub url: String,
    pub file: Option<FileId>,
    pub matched: Option<(Anime, Episode)>,
    /// Whether the user matched it by hand.
    pub manual: bool,
}

/// The current time in seconds since 1970.
pub fn now() -> i64 {
    bern::date::now().unix
}

#[cfg(test)]
mod catalog_context_contract;
#[cfg(test)]
mod catalog_contract;
#[cfg(test)]
mod catalog_linked_watch_contract;
#[cfg(test)]
mod catalog_request_contract;
#[cfg(test)]
mod catalog_sync_contract;
#[cfg(test)]
mod settings_contract;
#[cfg(test)]
mod tests;
