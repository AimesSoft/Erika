//! Session recognition jobs retain the native CAS/lease policy. Network reads
//! run outside the store; applying their result is one rollback-capable edit.
use super::*;
use crate::catalog::CatalogJob;
use erika_catalog::resolve::FileResolution;
fn state_valid(state: &str) -> bool {
    matches!(
        state,
        "queued"
            | "running"
            | "retry"
            | "pending"
            | "bound"
            | "completed"
            | "failed"
            | "cancelled"
            | "stale"
    )
}
impl super::Catalog {
    pub(in crate::session) fn source_status(
        &self,
        item: crate::plugin_sources::StoredItem,
    ) -> Result<crate::plugin_sources::status::Status> {
        crate::plugin_sources::status::project(
            item.clone(),
            self.revision(item.file),
            self.bindings.get(&item.file).cloned(),
            self.jobs
                .iter()
                .rev()
                .find(|(j, _)| j.file == Some(item.file))
                .cloned(),
            crate::now(),
        )
    }
}
impl Db {
    pub fn catalog_job_enqueue(&self, job: &CatalogJob) -> Result<()> {
        MediaId::parse(&job.id)?;
        if job.state != "queued"
            || job.payload.len() > 1024 * 1024
            || job.phase.len() > 128
            || job.error.len() > 8192
            || job.next_attempt < 0
        {
            return Err(Error::invalid("识别任务格式不正确"));
        }
        self.edit(|s| {
            if s.catalog.jobs.iter().any(|(j, _)| j.id == job.id) {
                return Err(Error::conflict("识别任务已存在"));
            }
            if let Some(file) = job.file {
                s.require_file(file)?;
                if s.catalog.revision(file) != job.input_revision {
                    return Err(Error::conflict("任务所用文件版本已改变"));
                }
                let at = crate::now();
                for (previous, lease) in &mut s.catalog.jobs {
                    if previous.file != Some(file)
                        || !matches!(previous.state.as_str(), "queued" | "running" | "retry")
                    {
                        continue;
                    }
                    if previous.input_revision == job.input_revision
                        && (previous.state == "queued"
                            || (previous.state == "running" && *lease >= at)
                            || (previous.state == "retry" && previous.next_attempt > at))
                    {
                        return Err(Error::conflict("此文件已有识别任务"));
                    }
                    previous.state = "stale".into();
                    previous.error = "识别执行已被新任务替代".into();
                    *lease = 0;
                }
            }
            s.catalog.jobs.push((job.clone(), 0));
            Ok(())
        })
    }
    pub fn catalog_job(&self, id: &str) -> Result<Option<CatalogJob>> {
        Ok(self.read(|s| {
            s.catalog
                .jobs
                .iter()
                .find(|(j, _)| j.id == id)
                .map(|(j, _)| j.clone())
        }))
    }
    pub fn catalog_file_job(&self, file: i64, at: i64) -> Result<Option<CatalogJob>> {
        self.edit(|s| {
            let Some((j, lease)) = s
                .catalog
                .jobs
                .iter_mut()
                .rev()
                .find(|(j, _)| j.file == Some(file))
            else {
                return Ok(None);
            };
            if j.state == "running" && *lease < at {
                j.state = "stale".into();
                j.error = "识别执行已过期，可重新创建任务".into();
            }
            Ok(Some(j.clone()))
        })
    }
    pub fn catalog_jobs(&self, state: Option<&str>) -> Result<Vec<CatalogJob>> {
        if state.is_some_and(|s| !state_valid(s)) {
            return Err(Error::invalid("未知任务状态"));
        }
        Ok(self.read(|s| {
            let mut rows: Vec<_> = s
                .catalog
                .jobs
                .iter()
                .filter(|(j, _)| state.is_none_or(|s| j.state == s))
                .map(|(j, _)| j.clone())
                .collect();
            rows.sort_by(|a, b| {
                a.next_attempt
                    .cmp(&b.next_attempt)
                    .then_with(|| a.id.cmp(&b.id))
            });
            rows.truncate(1000);
            rows
        }))
    }
    pub fn catalog_job_transition(
        &self,
        id: &str,
        expected: &str,
        state: &str,
        phase: &str,
        error: &str,
        next_attempt: i64,
    ) -> Result<CatalogJob> {
        if !matches!(
            (expected, state),
            ("queued" | "retry", "running" | "cancelled")
                | (
                    "running",
                    "retry" | "pending" | "failed" | "cancelled" | "stale"
                )
                | ("pending", "queued" | "cancelled")
                | ("failed", "queued")
        ) || phase.len() > 128
            || error.len() > 8192
            || next_attempt < 0
        {
            return Err(Error::invalid("识别任务状态转换不正确"));
        }
        self.edit(|s| {
            let index = s
                .catalog
                .jobs
                .iter()
                .position(|(j, _)| j.id == id && j.state == expected)
                .ok_or_else(|| Error::conflict("任务已被其他执行者修改"))?;
            let mut j = s.catalog.jobs[index].0.clone();
            if state == "running" && j.next_attempt > crate::now() {
                return Err(Error::conflict("任务尚未到重试时间"));
            }
            j.state = state.into();
            j.phase = phase.into();
            j.error = error.into();
            j.next_attempt = next_attempt;
            if j.file
                .is_some_and(|f| s.catalog.revision(f) != j.input_revision)
            {
                j.state = "stale".into();
                j.error = "文件绑定已改变".into();
            } else if j.file.is_some()
                && matches!(j.state.as_str(), "queued" | "running")
                && s.catalog.jobs.iter().any(|(other, lease)| {
                    other.id != j.id
                        && other.file == j.file
                        && (other.state == "queued"
                            || (other.state == "running" && *lease >= crate::now()))
                })
            {
                return Err(Error::conflict("此文件已有识别任务"));
            }
            let lease = if j.state == "running" {
                crate::now().saturating_add(300)
            } else {
                0
            };
            s.catalog.jobs[index] = (j.clone(), lease);
            Ok(j)
        })
    }
    pub fn catalog_finish_resolution(
        &self,
        id: &str,
        dm_revision: u64,
        report: &FileResolution,
    ) -> Result<CatalogJob> {
        self.edit(|s| {
            let index = s
                .catalog
                .jobs
                .iter()
                .position(|(j, _)| j.id == id && j.state == "running")
                .ok_or_else(|| Error::conflict("识别任务已失效"))?;
            let mut j = s.catalog.jobs[index].0.clone();
            let file = j.file.ok_or_else(|| Error::invalid("识别任务没有文件"))?;
            let source = crate::plugin_sources::job_source(&j)?;
            let stale_source = source.is_some_and(|expected| {
                expected.file != file || s.plugin_item(&expected.url).as_ref() != Some(&expected)
            });
            let previous_binding = s.catalog.bindings.get(&file).cloned();
            if stale_source
                || s.catalog.revision(file) != j.input_revision
                || previous_binding
                    .as_ref()
                    .is_some_and(|b| b.decision != Decision::Auto)
            {
                j.state = "stale".into();
                j.error = "文件绑定已改变，未应用过期结果".into();
            } else {
                let old_fallback = if matches!(
                    report.resolution,
                    Ok(erika_catalog::resolve::Resolution::Bound { .. })
                ) {
                    previous_binding.as_ref().and_then(|prev| {
                        let old_nodes: Vec<_> = prev
                            .items
                            .iter()
                            .filter_map(|item| s.catalog.nodes.get(&item.media).cloned())
                            .filter(|n| n.is_fallback())
                            .collect();
                        (!old_nodes.is_empty()).then_some((prev.revision, old_nodes))
                    })
                } else {
                    None
                };
                let mut edit = crate::catalog_resolution::plan(
                    &mut j,
                    dm_revision,
                    s.catalog.danmaku_revision(file),
                    previous_binding.as_ref(),
                    s.catalog.danmaku.get(&file),
                    report,
                )?;
                let wrote_binding = !edit.bindings.is_empty();
                let identities = s.catalog.identities(&edit.nodes)?;
                edit.links.retain(|l| {
                    !s.catalog.links.iter().any(|old| {
                        old.media == identities.resolve(&l.media) && old.reference == l.reference
                    })
                });
                s.apply(&edit.nodes, &edit.links, &edit.bindings, &edit.danmaku)?;
                if wrote_binding && j.state != "bound" {
                    j.input_revision = s.catalog.revision(file);
                }
                if let Some((old_rev, old_nodes)) = old_fallback
                    && let Ok(erika_catalog::resolve::Resolution::Bound { result }) =
                        &report.resolution
                {
                    let new_rev = s.catalog.revision(file);
                    let new_root = identities.resolve(&result.work.node.id);
                    let new_items: Vec<_> = result
                        .items
                        .iter()
                        .map(|item| identities.resolve(&item.media))
                        .collect();
                    if let Some(pb) = s.catalog.played.get_mut(&file)
                        && pb.0 == old_rev
                    {
                        pb.0 = new_rev;
                    }
                    if old_nodes.len() == 1 && new_items.len() == 1 {
                        let old_media = &old_nodes[0].id;
                        let new_media = &new_items[0];
                        if old_media != new_media
                            && !s.catalog.watched.contains_key(new_media)
                            && let Some(mut w) = s.catalog.watched.get(old_media).cloned()
                        {
                            w.media = new_media.clone();
                            s.catalog.watched.insert(new_media.clone(), w);
                        }
                        if let Some(dm) = s.catalog.danmaku.get_mut(&file)
                            && dm.media.as_ref() == Some(old_media)
                        {
                            dm.media = Some(new_media.clone());
                        }
                    }
                    for old in &old_nodes {
                        if &old.root != &new_root {
                            let marks: Vec<_> = s
                                .catalog
                                .marks
                                .iter()
                                .filter(|m| m.media == old.root)
                                .cloned()
                                .collect();
                            for mut m in marks {
                                m.media = new_root.clone();
                                if !s
                                    .catalog
                                    .marks
                                    .iter()
                                    .any(|e| e.media == m.media && e.reference == m.reference)
                                {
                                    s.catalog.marks.push(m);
                                }
                            }
                        }
                    }
                    let mut candidates = Vec::new();
                    for old in &old_nodes {
                        candidates.push(old.id.clone());
                        if let Some(parent) = &old.parent {
                            candidates.push(parent.clone());
                        }
                        candidates.push(old.root.clone());
                    }
                    for id in candidates {
                        if s.catalog
                            .nodes
                            .get(&id)
                            .is_some_and(erika_catalog::MediaNode::is_fallback)
                        {
                            let referenced = s
                                .catalog
                                .bindings
                                .values()
                                .any(|b| b.items.iter().any(|i| i.media == id))
                                || s.catalog
                                    .nodes
                                    .values()
                                    .any(|n| n.parent.as_ref() == Some(&id))
                                || s.catalog.watch.values().any(|w| w.media == id)
                                || s.catalog
                                    .danmaku
                                    .values()
                                    .any(|d| d.media.as_ref() == Some(&id));
                            if !referenced {
                                s.catalog.links.retain(|l| l.media != id);
                                s.catalog.marks.retain(|m| m.media != id);
                                s.catalog.watched.remove(&id);
                                s.catalog.nodes.remove(&id);
                            }
                        }
                    }
                }
            }
            s.catalog.jobs[index] = (j.clone(), 0);
            Ok(j)
        })
    }
}
