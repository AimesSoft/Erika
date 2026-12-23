use std::{
    any::TypeId,
    collections::HashMap,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

use crate::{
    api::TorrentIdOrHash,
    bitv::{BitV, MmapBitV},
    bitv_factory::BitVFactory,
    session::TorrentId,
    storage::filesystem::FilesystemStorageFactory,
    torrent_state::ManagedTorrentHandle,
    type_aliases::BF,
};
use anyhow::{bail, Context};
use async_trait::async_trait;
use futures::{stream::BoxStream, StreamExt};
use itertools::Itertools;
use librqbit_core::Id20;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tracing::{debug, trace, warn};

use super::{SerializedTorrent, SessionPersistenceStore};

#[derive(Serialize, Deserialize, Default)]
struct SerializedSessionDatabase {
    torrents: HashMap<usize, SerializedTorrent>,
}

pub struct JsonSessionPersistenceStore {
    output_folder: PathBuf,
    db_filename: PathBuf,
    db_content: tokio::sync::RwLock<SerializedSessionDatabase>,
    next_id: AtomicUsize,
}

impl std::fmt::Debug for JsonSessionPersistenceStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "JSON database: {:?}", self.output_folder)
    }
}

impl JsonSessionPersistenceStore {
    pub async fn new(output_folder: PathBuf) -> anyhow::Result<Self> {
        let db_filename = output_folder.join("session.json");
        tokio::fs::create_dir_all(&output_folder)
            .await
            .with_context(|| {
                format!(
                    "couldn't create directory {:?} for session storage",
                    output_folder
                )
            })?;

        let db: SerializedSessionDatabase = match tokio::fs::File::open(&db_filename).await {
            Ok(f) => {
                let mut buf = Vec::new();
                let mut rdr = tokio::io::BufReader::new(f);
                rdr.read_to_end(&mut buf).await?;

                serde_json::from_reader(&buf[..]).context("error deserializing session database")?
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Default::default(),
            Err(e) => {
                return Err(e).context(format!("error opening session file {:?}", db_filename))
            }
        };

        let initial_next_id = db
            .torrents
            .keys()
            .copied()
            .max()
            .map(|max| max.saturating_add(1))
            .unwrap_or(0);

        Ok(Self {
            db_filename,
            output_folder,
            db_content: tokio::sync::RwLock::new(db),
            next_id: AtomicUsize::new(initial_next_id),
        })
    }

    async fn to_hash(&self, id: TorrentIdOrHash) -> anyhow::Result<Id20> {
        match id {
            TorrentIdOrHash::Id(id) => self
                .db_content
                .read()
                .await
                .torrents
                .get(&id)
                .map(|v| *v.info_hash())
                .context("not found"),
            TorrentIdOrHash::Hash(h) => Ok(h),
        }
    }

    async fn flush(&self) -> anyhow::Result<()> {
        // we don't need the write lock technically, but we need to stop concurrent modifications
        let db_content = self.db_content.write().await;
        let tmp_filename = format!("{}.tmp", self.db_filename.to_str().unwrap());
        let mut tmp = tokio::fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(&tmp_filename)
            .await
            .with_context(|| format!("error opening {:?}", tmp_filename))?;
        trace!(?tmp_filename, "opened temp file");

        let mut buf = Vec::new();
        serde_json::to_writer(&mut buf, &*db_content).context("error serializing")?;

        trace!(?tmp_filename, "serialized DB as JSON");
        tmp.write_all(&buf)
            .await
            .with_context(|| format!("error writing {tmp_filename:?}"))?;
        trace!(?tmp_filename, "wrote to temp file");

        tokio::fs::rename(&tmp_filename, &self.db_filename)
            .await
            .context("error renaming persistence file")?;
        trace!(filename=?self.db_filename, "wrote persistence");
        Ok(())
    }

    fn torrent_bytes_filename(&self, info_hash: &Id20) -> PathBuf {
        self.output_folder.join(format!("{:?}.torrent", info_hash))
    }

    fn bitv_filename(&self, info_hash: &Id20) -> PathBuf {
        self.output_folder.join(format!("{:?}.bitv", info_hash))
    }

    async fn update_db(
        &self,
        id: TorrentId,
        torrent: &ManagedTorrentHandle,
        write_torrent_file: bool,
    ) -> anyhow::Result<()> {
        if !torrent
            .shared
            .storage_factory
            .is_type_id(TypeId::of::<FilesystemStorageFactory>())
        {
            bail!("storages other than FilesystemStorageFactory are not supported");
        }

        let st = SerializedTorrent {
            trackers: torrent
                .shared()
                .trackers
                .iter()
                .map(|u| u.to_string())
                .collect(),
            info_hash: torrent.info_hash(),
            // we don't serialize this here, but to a file instead.
            torrent_bytes: Default::default(),
            only_files: torrent.only_files().clone(),
            is_paused: torrent.is_paused(),
            output_folder: torrent.shared().options.output_folder.clone(),
        };

        let torrent_bytes = torrent
            .metadata
            .load()
            .as_ref()
            .map(|i| i.torrent_bytes.clone())
            .unwrap_or_default();

        if write_torrent_file && !torrent_bytes.is_empty() {
            let torrent_bytes_file = self.torrent_bytes_filename(&torrent.info_hash());
            match tokio::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&torrent_bytes_file)
                .await
            {
                Ok(mut f) => {
                    if let Err(e) = f.write_all(&torrent_bytes).await {
                        warn!(error=?e, file=?torrent_bytes_file, "error writing torrent bytes")
                    }
                }
                Err(e) => {
                    warn!(error=?e, file=?torrent_bytes_file, "error opening torrent bytes file")
                }
            }
        }

        self.next_id
            .fetch_max(id.saturating_add(1), Ordering::Relaxed);
        self.db_content.write().await.torrents.insert(id, st);
        self.flush().await?;

        Ok(())
    }
}

#[async_trait::async_trait]
impl BitVFactory for JsonSessionPersistenceStore {
    async fn load(&self, id: TorrentIdOrHash) -> anyhow::Result<Option<Box<dyn BitV>>> {
        let h = self.to_hash(id).await?;
        let filename = self.bitv_filename(&h);
        let f = match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&filename)
        {
            Ok(f) => f,
            Err(e) => match e.kind() {
                std::io::ErrorKind::NotFound => return Ok(None),
                _ => return Err(e).with_context(|| format!("error opening {filename:?}")),
            },
        };
        Ok(Some(MmapBitV::new(f)?.into_dyn()))
    }

    async fn clear(&self, id: TorrentIdOrHash) -> anyhow::Result<()> {
        let h = self.to_hash(id).await?;
        let filename = self.bitv_filename(&h);
        tokio::fs::remove_file(&filename)
            .await
            .with_context(|| format!("error removing {filename:?}"))
    }

    async fn store_initial_check(
        &self,
        id: TorrentIdOrHash,
        b: BF,
    ) -> anyhow::Result<Box<dyn BitV>> {
        let h = self.to_hash(id).await?;
        let filename = self.bitv_filename(&h);
        let tmp_filename = format!("{}.tmp", filename.to_str().context("bug")?);
        let mut dst = tokio::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(&tmp_filename)
            .await
            .with_context(|| format!("error opening {filename:?}"))?;
        tokio::io::copy(&mut b.as_raw_slice(), &mut dst)
            .await
            .context("error writing bitslice to {filename:?}")?;
        tokio::fs::rename(&tmp_filename, &filename)
            .await
            .with_context(|| format!("error renaming {tmp_filename:?} to {filename:?}"))?;
        let f = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&filename)
            .with_context(|| format!("error opening {filename:?}"))?;
        trace!(?filename, "stored initial check bitfield");
        Ok(MmapBitV::new(f)
            .with_context(|| format!("error constructing MmapBitV from file {filename:?}"))?
            .into_dyn())
    }
}

#[async_trait]
impl SessionPersistenceStore for JsonSessionPersistenceStore {
    async fn next_id(&self) -> anyhow::Result<TorrentId> {
        Ok(self.next_id.fetch_add(1, Ordering::Relaxed))
    }

    async fn delete(&self, id: TorrentId) -> anyhow::Result<()> {
        debug!(?id, "attempting to delete");
        // BIG NOTE: DO NOT inline this variable. Otherwise Rust doesn't drop the lock and it deadlocks
        // when calling flush - because let bindings prolong the duration.
        let removed = self.db_content.write().await.torrents.remove(&id);
        if let Some(t) = removed {
            debug!(?id, "deleted from in-memory db, flushing");
            self.flush().await?;
            for tf in [
                self.torrent_bytes_filename(&t.info_hash),
                self.bitv_filename(&t.info_hash),
            ] {
                if let Err(e) = tokio::fs::remove_file(&tf).await {
                    warn!(error=?e, filename=?tf, "error removing");
                } else {
                    debug!(filename=?tf, "removed");
                }
            }
        } else {
            bail!("error deleting: didn't find torrent id={id}")
        }

        Ok(())
    }

    async fn get(&self, id: TorrentId) -> anyhow::Result<SerializedTorrent> {
        let mut st = self
            .db_content
            .read()
            .await
            .torrents
            .get(&id)
            .cloned()
            .context("no torrent found")?;
        let mut buf = Vec::new();
        let torrent_bytes_filename = self.torrent_bytes_filename(&st.info_hash);
        let mut torrent_bytes_file = match tokio::fs::File::open(&torrent_bytes_filename).await {
            Ok(f) => f,
            Err(e) => {
                warn!(error=?e, filename=?torrent_bytes_filename, "error opening torrent bytes file");
                return Ok(st);
            }
        };
        if let Err(e) = torrent_bytes_file.read_to_end(&mut buf).await {
            warn!(error=?e, filename=?torrent_bytes_filename, "error reading torrent bytes file");
        } else {
            st.torrent_bytes = buf.into();
        }
        return Ok(st);
    }

    async fn stream_all(
        &self,
    ) -> anyhow::Result<BoxStream<'_, anyhow::Result<(TorrentId, SerializedTorrent)>>> {
        let all_ids = self
            .db_content
            .read()
            .await
            .torrents
            .keys()
            .copied()
            .collect_vec();
        Ok(futures::stream::iter(all_ids)
            .then(move |id| async move { self.get(id).await.map(move |st| (id, st)) })
            .boxed())
    }

    async fn store(&self, id: TorrentId, torrent: &ManagedTorrentHandle) -> anyhow::Result<()> {
        self.update_db(id, torrent, true).await
    }

    async fn update_metadata(
        &self,
        id: TorrentId,
        torrent: &ManagedTorrentHandle,
    ) -> anyhow::Result<()> {
        self.update_db(id, torrent, false).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AddTorrent, AddTorrentOptions, AddTorrentResponse, Session, SessionOptions};
    use std::collections::HashSet;
    use std::sync::Arc;

    fn one_file_torrent_bytes(name: &str, seed: u8) -> Vec<u8> {
        let piece = 16_384u64;
        let length = 16_384u64;
        let mut info = Vec::new();
        info.extend_from_slice(
            format!(
                "d6:lengthi{length}e4:name{}:{name}12:piece lengthi{piece}e6:pieces20:",
                name.len(),
            )
            .as_bytes(),
        );
        info.extend(std::iter::repeat_n(seed, 20));
        info.push(b'e');
        let mut torrent = b"d8:announce22:http://127.0.0.1:1/ann4:info".to_vec();
        torrent.extend(info);
        torrent.push(b'e');
        torrent
    }

    #[tokio::test]
    async fn next_id_is_atomic_and_monotonic_across_concurrent_calls() {
        let dir = tempfile::tempdir().unwrap();
        let store = Arc::new(
            JsonSessionPersistenceStore::new(dir.path().to_path_buf())
                .await
                .unwrap(),
        );

        let mut handles = Vec::new();
        for _ in 0..32 {
            let store = Arc::clone(&store);
            handles.push(tokio::spawn(async move { store.next_id().await.unwrap() }));
        }
        let mut ids = Vec::with_capacity(32);
        for handle in handles {
            ids.push(handle.await.unwrap());
        }
        let unique: HashSet<TorrentId> = ids.iter().copied().collect();
        assert_eq!(unique.len(), 32);
        assert_eq!(*unique.iter().min().unwrap(), 0);
        assert_eq!(*unique.iter().max().unwrap(), 31);
    }

    #[tokio::test]
    async fn next_id_starts_after_max_persisted_id() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = SerializedSessionDatabase::default();
        db.torrents.insert(
            0,
            SerializedTorrent {
                info_hash: Id20::new([1u8; 20]),
                torrent_bytes: Default::default(),
                trackers: Default::default(),
                output_folder: dir.path().to_path_buf(),
                only_files: None,
                is_paused: true,
            },
        );
        db.torrents.insert(
            5,
            SerializedTorrent {
                info_hash: Id20::new([2u8; 20]),
                torrent_bytes: Default::default(),
                trackers: Default::default(),
                output_folder: dir.path().to_path_buf(),
                only_files: None,
                is_paused: true,
            },
        );
        std::fs::write(
            dir.path().join("session.json"),
            serde_json::to_vec(&db).unwrap(),
        )
        .unwrap();

        let store = JsonSessionPersistenceStore::new(dir.path().to_path_buf())
            .await
            .unwrap();
        assert_eq!(store.next_id().await.unwrap(), 6);
        assert_eq!(store.next_id().await.unwrap(), 7);
    }

    #[tokio::test]
    async fn concurrent_session_adds_with_json_persistence_never_collide() {
        let dir = tempfile::tempdir().unwrap();
        let downloads = dir.path().join("downloads");
        let persistence_dir = dir.path().join("persistence");
        std::fs::create_dir_all(&downloads).unwrap();

        let session = Session::new_with_opts(
            downloads.clone(),
            SessionOptions {
                disable_dht: true,
                persistence: Some(crate::SessionPersistenceConfig::Json {
                    folder: Some(persistence_dir.clone()),
                }),
                ..Default::default()
            },
        )
        .await
        .unwrap();

        let torrents: Vec<Vec<u8>> = (0..12u8)
            .map(|idx| one_file_torrent_bytes(&format!("episode-{idx:02}.mkv"), idx + 1))
            .collect();

        let mut tasks = Vec::new();
        for (idx, bytes) in torrents.iter().cloned().enumerate() {
            let session = Arc::clone(&session);
            let out = downloads.join(format!("show-{idx:02}"));
            tasks.push(tokio::spawn(async move {
                session
                    .add_torrent(
                        AddTorrent::from_bytes(bytes),
                        Some(AddTorrentOptions {
                            paused: true,
                            overwrite: true,
                            output_folder: Some(out.to_string_lossy().into_owned()),
                            ..Default::default()
                        }),
                    )
                    .await
                    .unwrap()
            }));
        }

        let mut added_ids = HashSet::new();
        for task in tasks {
            match task.await.unwrap() {
                AddTorrentResponse::Added(id, _) => {
                    assert!(added_ids.insert(id), "duplicate id {id} assigned");
                }
                AddTorrentResponse::AlreadyManaged(id, _) => {
                    panic!("distinct torrent was erroneously reported as AlreadyManaged({id})");
                }
                AddTorrentResponse::ListOnly(_) => panic!("unexpected ListOnly response"),
            }
        }
        assert_eq!(added_ids.len(), torrents.len());

        // Re-adding an already-managed torrent still returns AlreadyManaged with its original ID.
        let dup = session
            .add_torrent(
                AddTorrent::from_bytes(torrents[0].clone()),
                Some(AddTorrentOptions {
                    paused: true,
                    overwrite: true,
                    output_folder: Some(downloads.join("show-00").to_string_lossy().into_owned()),
                    ..Default::default()
                }),
            )
            .await
            .unwrap();
        assert!(matches!(dup, AddTorrentResponse::AlreadyManaged(_, _)));

        // Persisted session.json holds all 12 distinct torrents.
        let persisted: SerializedSessionDatabase = serde_json::from_slice(
            &std::fs::read(persistence_dir.join("session.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(persisted.torrents.len(), torrents.len());

        session.stop().await;
    }
}
