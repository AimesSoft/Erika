//! Commit recognition plus the job's terminal state in one transaction.
use super::{
    Db,
    catalog::{apply, binding, decode, json, node, revision, sql_revision, transaction},
};
use crate::catalog::{CatalogJob, Error, Result};
use erika_catalog::{
    DanmakuBinding, Decision, MediaId, Provider,
    resolve::{FileResolution, Resolution},
};
use rusqlite::{Connection, OptionalExtension, params};

impl Db {
    pub fn catalog_job(&self, id: &str) -> Result<Option<CatalogJob>> {
        let conn = self.conn();
        conn.query_row("SELECT data FROM catalog_job WHERE id=?1", [id], |r| {
                r.get::<_, String>(0)
            })
            .optional()?
            .map(decode)
            .transpose()
    }
    /// File revisions invalidate the whole result; danmaku revisions invalidate
    /// only that independently editable choice. No partial result is committed.
    pub fn catalog_finish_resolution(
        &self,
        job_id: &str,
        input_danmaku_revision: u64,
        report: &FileResolution,
    ) -> Result<CatalogJob> {
        let conn = self.conn();
        let tx = transaction(&conn)?;
        let mut job = self
            .catalog_job(job_id)?
            .filter(|j| j.state == "running")
            .ok_or_else(|| Error::conflict("识别任务已失效"))?;
        let file = job.file.ok_or_else(|| Error::invalid("识别任务没有文件"))?;
        let source = crate::plugin_sources::job_source(&job)?;
        let stale_source = if let Some(expected) = source {
            expected.file != file
                || self.plugin_source_item(&expected.url)?.as_ref() != Some(&expected)
        } else {
            false
        };
        let previous_binding = binding(&tx, file)?;
        if stale_source
            || revision(&tx, file)? != job.input_revision
            || previous_binding
                .as_ref()
                .is_some_and(|b| b.decision != Decision::Auto)
        {
            job.state = "stale".into();
            job.error = "文件绑定已改变，未应用过期结果".into();
        } else {
            let old_fallback = if matches!(report.resolution, Ok(Resolution::Bound { .. })) {
                previous_binding.as_ref().and_then(|prev| {
                    let old_nodes: Vec<_> = prev
                        .items
                        .iter()
                        .filter_map(|item| node(&tx, &item.media).ok().flatten())
                        .filter(|n| n.is_fallback())
                        .collect();
                    if old_nodes.is_empty() {
                        None
                    } else {
                        Some((prev.revision, old_nodes))
                    }
                })
            } else {
                None
            };
            let mut edit = crate::catalog_resolution::plan(
                &mut job,
                input_danmaku_revision,
                self.catalog_danmaku_revision(file)?,
                previous_binding.as_ref(),
                self.catalog_danmaku(file)?.as_ref(),
                report,
            )?;
            let wrote_binding = !edit.bindings.is_empty();
            let identities = super::catalog::identities(&tx, &edit.nodes)?;
            let mut links = Vec::new();
            for link in edit.links.drain(..) {
                if !self
                    .catalog_links(&identities.resolve(&link.media))?
                    .iter()
                    .any(|l| l.reference == link.reference)
                {
                    links.push(link);
                }
            }
            apply(&tx, &edit.nodes, &links, &edit.bindings, &edit.danmaku)?;
            if wrote_binding && job.state != "bound" {
                // Keep job.input_revision aligned with the newly committed
                // fallback binding so retry/pending backoff is respected.
                job.input_revision = revision(&tx, file)?;
            }
            if let Some(rec) = &report.recognition
                && let Some(url) = rec
                    .image_url
                    .as_deref()
                    .map(str::trim)
                    .filter(|u| u.starts_with("http://") || u.starts_with("https://"))
            {
                if let Some(work) = rec
                    .work
                    .as_ref()
                    .filter(|r| r.provider == Provider::Dandanplay && !r.id.trim().is_empty())
                {
                    tx.execute(
                        "INSERT INTO setting(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                        params![format!("dandanplay.cover.{}", work.id.trim()), url],
                    )?;
                }
                if let Some(bgm) = rec
                    .bangumi_subject
                    .as_ref()
                    .filter(|r| r.provider == Provider::Bangumi && !r.id.trim().is_empty())
                {
                    tx.execute(
                        "INSERT OR IGNORE INTO setting(key,value) VALUES(?1,?2)",
                        params![format!("bangumi.cover.{}", bgm.id.trim()), url],
                    )?;
                }
            }
            if let Some((old_rev, old_nodes)) = old_fallback
                && let Ok(Resolution::Bound { result }) = &report.resolution
            {
                let new_rev = revision(&tx, file)?;
                let new_root = identities.resolve(&result.work.node.id);
                let new_items: Vec<MediaId> = result
                    .items
                    .iter()
                    .map(|item| identities.resolve(&item.media))
                    .collect();
                upgrade_from_fallback(
                    &tx,
                    file,
                    old_rev,
                    new_rev,
                    &old_nodes,
                    &new_root,
                    &new_items,
                )?;
            }
        }
        tx.execute(
            "UPDATE catalog_job SET state=?2,next_attempt=?3,data=?4 WHERE id=?1",
            params![job.id, job.state, job.next_attempt, json(&job)?],
        )?;
        tx.commit()?;
        Ok(job)
    }
}

fn upgrade_from_fallback(
    tx: &Connection,
    file: i64,
    old_rev: u64,
    new_rev: u64,
    old_nodes: &[erika_catalog::MediaNode],
    new_root: &MediaId,
    new_items: &[MediaId],
) -> Result<()> {
    // 1. Preserve accumulated playback intervals across the automatic upgrade.
    tx.execute(
        "UPDATE media_playback SET binding_revision=?1 WHERE file_id=?2 AND binding_revision=?3",
        params![sql_revision(new_rev)?, file, sql_revision(old_rev)?],
    )?;
    // 2. Carry single-episode watched status & root marks onto the TMDB nodes.
    if old_nodes.len() == 1 && new_items.len() == 1 {
        let old_media = &old_nodes[0].id;
        let new_media = &new_items[0];
        if old_media != new_media {
            tx.execute(
                "INSERT OR IGNORE INTO media_watched(media_id,watched,manual,updated_at,revision)
                 SELECT ?1,watched,manual,updated_at,revision FROM media_watched WHERE media_id=?2",
                params![new_media.0, old_media.0],
            )?;
        }
        // Re-point manual (or untouched) danmaku_binding.media to the upgraded
        // canonical node before removing any orphaned fallback node.
        if let Some(mut dm) = tx
            .query_row(
                "SELECT data FROM danmaku_binding WHERE file_id=?1",
                [file],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .map(decode::<DanmakuBinding>)
            .transpose()?
            && dm.media.as_ref() == Some(old_media)
        {
            dm.media = Some(new_media.clone());
            tx.execute(
                "UPDATE danmaku_binding SET data=?2 WHERE file_id=?1",
                params![file, json(&dm)?],
            )?;
        }
    }
    let mut old_roots = std::collections::HashSet::new();
    let mut old_parents = std::collections::HashSet::new();
    let mut old_leaves = std::collections::HashSet::new();
    for old in old_nodes {
        old_leaves.insert(old.id.clone());
        if let Some(parent) = &old.parent {
            old_parents.insert(parent.clone());
        }
        old_roots.insert(old.root.clone());
    }
    for old_root in &old_roots {
        if old_root != new_root {
            tx.execute(
                "INSERT OR IGNORE INTO media_mark(media_id,reference,data)
                 SELECT ?1,reference,data FROM media_mark WHERE media_id=?2",
                params![new_root.0, old_root.0],
            )?;
        }
    }
    // 3. Remove now-orphaned fallback nodes bottom-up (Episode -> Season -> Root).
    for id in old_leaves
        .into_iter()
        .chain(old_parents.into_iter())
        .chain(old_roots.into_iter())
    {
        prune_orphan_fallback_node(tx, &id)?;
    }
    Ok(())
}

fn prune_orphan_fallback_node(tx: &Connection, id: &MediaId) -> Result<()> {
    let Some(existing) = node(tx, id)? else {
        return Ok(());
    };
    if !existing.is_fallback() {
        return Ok(());
    }
    let referenced: i64 = tx.query_row(
        "SELECT
            EXISTS(SELECT 1 FROM file_binding_item WHERE media_id=?1)
            OR EXISTS(SELECT 1 FROM media_node WHERE parent_id=?1)
            OR EXISTS(SELECT 1 FROM account_watch_sync WHERE media_id=?1)
            OR EXISTS(SELECT 1 FROM danmaku_binding WHERE json_extract(data,'$.media')=?1)",
        [&id.0],
        |r| r.get(0),
    )?;
    if referenced != 0 {
        return Ok(());
    }
    tx.execute("DELETE FROM media_artwork WHERE media_id=?1", [&id.0])?;
    tx.execute("DELETE FROM provider_link WHERE media_id=?1", [&id.0])?;
    tx.execute("DELETE FROM media_mark WHERE media_id=?1", [&id.0])?;
    tx.execute("DELETE FROM media_watched WHERE media_id=?1", [&id.0])?;
    tx.execute("DELETE FROM media_node WHERE id=?1", [&id.0])?;
    Ok(())
}
