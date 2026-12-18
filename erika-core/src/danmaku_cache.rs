//! Two-tier cache (in-memory LRU + disk persistence) for online danmaku
//! payloads already formatted for the playback kernel (`kernel_comments`).
//!
//! Cached entries are returned immediately on replay so previously matched
//! videos open without waiting on the network; entries older than [`TTL_SECS`]
//! are returned with `stale = true` so callers can refresh quietly in the
//! background (stale-while-revalidate).

use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};

#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::atomic::{AtomicU64, Ordering};

/// Maximum number of episodes kept in the process-local LRU cache.
const MEM_CAPACITY: usize = 8;

/// Maximum number of cached `.json` files kept on disk before pruning oldest.
#[cfg(not(target_arch = "wasm32"))]
const MAX_DISK_FILES: usize = 200;

/// Freshness window before triggering a background stale-while-revalidate fetch (6 hours).
pub(crate) const TTL_SECS: u64 = 21_600;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CachedDanmaku {
    pub json: String,
    pub count: usize,
    pub stale: bool,
}

#[derive(Clone, Debug)]
struct MemEntry {
    key: String,
    fetched_at: u64,
    count: usize,
    json: String,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(serde::Serialize, serde::Deserialize)]
struct DiskEntry {
    fetched_at: u64,
    count: i64,
    json: String,
}

static MEM_CACHE: OnceLock<Mutex<VecDeque<MemEntry>>> = OnceLock::new();

fn mem_cache() -> &'static Mutex<VecDeque<MemEntry>> {
    MEM_CACHE.get_or_init(|| Mutex::new(VecDeque::with_capacity(MEM_CAPACITY)))
}

fn now_secs() -> u64 {
    erika_store::now().max(0) as u64
}

/// Stable 64-bit FNV-1a hash (independent of Rust's randomized `DefaultHasher`).
pub(crate) fn fnv1a_64(bytes: &[u8]) -> u64 {
    const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0100_0000_01b3;
    let mut hash = OFFSET_BASIS;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(PRIME);
    }
    hash
}

/// Deterministic cache key without extension: `remote_{hex}` for remote streams
/// or `ep_{id}` for episode IDs.
pub(crate) fn cache_key(episode: i64, remote: Option<&str>) -> String {
    match remote {
        Some(stream) => format!("remote_{:016x}", fnv1a_64(stream.as_bytes())),
        None => format!("ep_{episode}"),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn disk_dir() -> Option<PathBuf> {
    bern::storage::cache_dir().map(|dir| dir.join("danmaku"))
}

fn is_stale(fetched_at: u64, now: u64) -> bool {
    now.saturating_sub(fetched_at) >= TTL_SECS
}

fn mem_get(cache: &mut VecDeque<MemEntry>, key: &str, now: u64) -> Option<CachedDanmaku> {
    let pos = cache.iter().position(|entry| entry.key == key)?;
    let entry = cache.remove(pos)?;
    let result = CachedDanmaku {
        json: entry.json.clone(),
        count: entry.count,
        stale: is_stale(entry.fetched_at, now),
    };
    cache.push_back(entry);
    Some(result)
}

fn mem_put(cache: &mut VecDeque<MemEntry>, entry: MemEntry, capacity: usize) {
    if let Some(pos) = cache.iter().position(|existing| existing.key == entry.key) {
        cache.remove(pos);
    }
    while cache.len() >= capacity {
        cache.pop_front();
    }
    cache.push_back(entry);
}

#[cfg(not(target_arch = "wasm32"))]
fn disk_read(dir: &Path, key: &str) -> Option<DiskEntry> {
    let path = dir.join(format!("{key}.json"));
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

#[cfg(not(target_arch = "wasm32"))]
fn disk_write(dir: &Path, key: &str, entry: &DiskEntry, max_files: usize) {
    static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let Ok(bytes) = serde_json::to_vec(entry) else {
        return;
    };
    let pid = std::process::id();
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!(".{key}.{pid}.{seq}.tmp"));
    let target = dir.join(format!("{key}.json"));
    if std::fs::write(&tmp, bytes).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return;
    }
    if std::fs::rename(&tmp, &target).is_err() {
        // On Windows `rename` fails if destination exists; remove and retry once.
        let _ = std::fs::remove_file(&target);
        if std::fs::rename(&tmp, &target).is_err() {
            let _ = std::fs::remove_file(&tmp);
            return;
        }
    }
    prune_dir(dir, max_files);
}

#[cfg(not(target_arch = "wasm32"))]
fn prune_dir(dir: &Path, max_files: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, std::time::SystemTime)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("json") {
            continue;
        }
        let mtime = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .unwrap_or(std::time::UNIX_EPOCH);
        files.push((path, mtime));
    }
    if files.len() <= max_files {
        return;
    }
    files.sort_by_key(|(_, mtime)| *mtime);
    let remove_count = files.len() - max_files;
    for (path, _) in files.into_iter().take(remove_count) {
        let _ = std::fs::remove_file(path);
    }
}

/// Look up cached danmaku for `(episode, remote)`, checking memory first and
/// falling back to the persistent disk cache on non-WASM targets.
pub(crate) fn get(episode: i64, remote: Option<&str>) -> Option<CachedDanmaku> {
    let key = cache_key(episode, remote);
    let now = now_secs();
    {
        let mut cache = mem_cache()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(hit) = mem_get(&mut cache, &key, now) {
            return Some(hit);
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(dir) = disk_dir()
        && let Some(disk) = disk_read(&dir, &key)
    {
        let count = disk.count.max(0) as usize;
        let stale = is_stale(disk.fetched_at, now);
        let result = CachedDanmaku {
            json: disk.json.clone(),
            count,
            stale,
        };
        let mut cache = mem_cache()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        mem_put(
            &mut cache,
            MemEntry {
                key,
                fetched_at: disk.fetched_at,
                count,
                json: disk.json,
            },
            MEM_CAPACITY,
        );
        return Some(result);
    }
    None
}

/// Store fetched danmaku in both the in-memory LRU cache and (on non-WASM)
/// the persistent disk cache.
pub(crate) fn put(episode: i64, remote: Option<&str>, json: &str, count: usize) {
    let key = cache_key(episode, remote);
    let fetched_at = now_secs();
    {
        let mut cache = mem_cache()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        mem_put(
            &mut cache,
            MemEntry {
                key: key.clone(),
                fetched_at,
                count,
                json: json.to_string(),
            },
            MEM_CAPACITY,
        );
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(dir) = disk_dir() {
        let entry = DiskEntry {
            fetched_at,
            count: count as i64,
            json: json.to_string(),
        };
        disk_write(&dir, &key, &entry, MAX_DISK_FILES);
    }
}

#[cfg(test)]
pub(crate) fn put_with_timestamp_for_test(
    episode: i64,
    remote: Option<&str>,
    json: &str,
    count: usize,
    fetched_at: u64,
) {
    let key = cache_key(episode, remote);
    let mut cache = mem_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    mem_put(
        &mut cache,
        MemEntry {
            key,
            fetched_at,
            count,
            json: json.to_string(),
        },
        MEM_CAPACITY,
    );
}

#[cfg(test)]
pub(crate) fn remove_for_test(episode: i64, remote: Option<&str>) {
    let key = cache_key(episode, remote);
    let mut cache = mem_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    cache.retain(|entry| entry.key != key);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_key_distinguishes_episode_and_remote_with_stable_fnv1a() {
        assert_eq!(cache_key(12345, None), "ep_12345");
        assert_eq!(cache_key(-99, None), "ep_-99");
        let stream = "http://127.0.0.1:8080/api/v1/stream/id/abc";
        let key1 = cache_key(12345, Some(stream));
        let key2 = cache_key(99999, Some(stream));
        assert_eq!(key1, key2);
        assert!(key1.starts_with("remote_"));
        assert_eq!(key1.len(), "remote_".len() + 16);
        assert_ne!(
            key1,
            cache_key(12345, Some("http://127.0.0.1:8080/api/v1/stream/id/def"))
        );
    }

    #[test]
    fn memory_lru_evicts_least_recently_used_and_tracks_ttl() {
        let mut cache = VecDeque::new();
        for i in 0..8 {
            mem_put(
                &mut cache,
                MemEntry {
                    key: format!("ep_{i}"),
                    fetched_at: 1_000,
                    count: i,
                    json: format!("[{i}]"),
                },
                MEM_CAPACITY,
            );
        }
        // Touch ep_0 so ep_1 becomes the oldest entry.
        let hit0 = mem_get(&mut cache, "ep_0", 1_000 + TTL_SECS - 1).unwrap();
        assert!(!hit0.stale);
        assert_eq!(hit0.count, 0);

        // Insert a 9th entry; ep_1 must be evicted while ep_0 remains.
        mem_put(
            &mut cache,
            MemEntry {
                key: "ep_8".into(),
                fetched_at: 1_000,
                count: 8,
                json: "[8]".into(),
            },
            MEM_CAPACITY,
        );
        assert!(mem_get(&mut cache, "ep_1", 1_000).is_none());
        let stale0 = mem_get(&mut cache, "ep_0", 1_000 + TTL_SECS).unwrap();
        assert!(stale0.stale);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn disk_cache_writes_atomically_reads_back_and_prunes_oldest() {
        let unique = format!(
            "erika-danmaku-cache-test-{}-{}",
            std::process::id(),
            fnv1a_64(b"disk_cache_test")
        );
        let dir = std::env::temp_dir().join(unique);
        let _ = std::fs::remove_dir_all(&dir);

        let entry = DiskEntry {
            fetched_at: 5_000,
            count: 37,
            json: r#"[{"time":1.2,"content":"hi"}]"#.into(),
        };
        disk_write(&dir, "ep_77", &entry, 3);
        let loaded = disk_read(&dir, "ep_77").unwrap();
        assert_eq!(loaded.fetched_at, 5_000);
        assert_eq!(loaded.count, 37);
        assert_eq!(loaded.json, entry.json);

        // No leftover `.tmp` files after atomic rename.
        let has_tmp = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .any(|e| e.path().extension().and_then(|s| s.to_str()) == Some("tmp"));
        assert!(!has_tmp);

        // Writing beyond max_files prunes the directory down to the limit.
        for i in 0..5 {
            let e = DiskEntry {
                fetched_at: 5_000 + i,
                count: i as i64,
                json: format!("[{i}]"),
            };
            disk_write(&dir, &format!("ep_prune_{i}"), &e, 3);
        }
        let json_count = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("json"))
            .count();
        assert_eq!(json_count, 3);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
