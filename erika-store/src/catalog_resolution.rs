//! Pure recognition-to-edit policy shared by SQLite and the browser session.
use crate::catalog::{CatalogJob, Error, Result};
use erika_catalog::{
    DanmakuBinding, Decision, FileBinding, MediaNode, ProviderLink, Relation,
    client::ErrorCode,
    resolve::{FileResolution, Resolution, danmaku_display, fallback_from_recognition},
};

pub(crate) struct ResolutionEdit {
    pub nodes: Vec<MediaNode>,
    pub bindings: Vec<FileBinding>,
    pub links: Vec<ProviderLink>,
    pub danmaku: Vec<DanmakuBinding>,
}
pub(crate) fn plan(
    job: &mut CatalogJob,
    input_danmaku_revision: u64,
    current_danmaku_revision: u64,
    previous_binding: Option<&FileBinding>,
    previous_danmaku: Option<&DanmakuBinding>,
    report: &FileResolution,
) -> Result<ResolutionEdit> {
    let file = job.file.ok_or_else(|| Error::invalid("识别任务没有文件"))?;
    let mut edit = ResolutionEdit {
        nodes: vec![],
        bindings: vec![],
        links: vec![],
        danmaku: vec![],
    };
    let mut media = None;
    match &report.resolution {
        Ok(Resolution::Bound { result }) => {
            edit.nodes = result.nodes();
            edit.bindings.push(FileBinding {
                file,
                decision: Decision::Auto,
                items: result.items.clone(),
                evidence: result.evidence.clone(),
                revision: job.input_revision,
            });
            if result.items.len() == 1 {
                media = Some(result.items[0].media.clone());
            }
            if let Some(recognized) = &report.recognition {
                // Neither a URL nor a shared title proves the provider's scope
                // or numbering. Keep the evidence without enabling account writes.
                for reference in recognized
                    .work
                    .iter()
                    .chain(recognized.bangumi_subject.iter())
                {
                    edit.links.push(ProviderLink {
                        media: result.work.node.id.clone(),
                        reference: reference.clone(),
                        relation: Relation::Related,
                        coverage: vec![],
                        evidence: "文件识别关联，覆盖范围待确认".into(),
                        confirmed: false,
                        manual: false,
                        revision: 0,
                    });
                }
                if let (Some(media), Some(reference)) = (&media, &recognized.episode) {
                    edit.links.push(ProviderLink {
                        media: media.clone(),
                        reference: reference.clone(),
                        relation: Relation::Related,
                        coverage: vec![],
                        evidence: "文件弹幕候选，分集对应待确认".into(),
                        confirmed: false,
                        manual: false,
                        revision: 0,
                    });
                }
            }
            job.state = "bound".into();
            job.phase = "complete".into();
            job.error.clear();
            job.next_attempt = 0;
        }
        Ok(Resolution::Pending { reason, .. }) => {
            job.state = "pending".into();
            job.phase = "confirmation".into();
            job.error = reason.clone();
            job.next_attempt = 0;
        }
        Err(error) => {
            let transient = matches!(error.code, ErrorCode::Unavailable | ErrorCode::RateLimited);
            job.state = if transient { "retry" } else { "failed" }.into();
            job.phase = "metadata".into();
            job.error = error.message.clone();
            job.next_attempt = if transient {
                crate::now().saturating_add(error.retry_after.unwrap_or(60).clamp(1, 86400) as i64)
            } else {
                0
            };
        }
    }
    // Scheme A fallback: when TMDB cannot bind yet (gateway outage or pending
    // disambiguation) but dandanplay already positively recognized the show
    // and episode, enter the library using deterministic dandanplay nodes so
    // the file never becomes a ghost "unmatched" entry, while keeping the job
    // in `retry` / `pending` for automatic lossless upgrade once TMDB resolves.
    // Never fallback-bind or auto-attach danmaku when filename/directory
    // evidence explicitly conflicts with the recognition.
    let conflict = report.resolution.as_ref().is_ok_and(Resolution::is_conflict);
    if !conflict
        && !matches!(report.resolution, Ok(Resolution::Bound { .. }))
        && let Some(recognized) = &report.recognition
        && let Some(fallback) = fallback_from_recognition(recognized)
    {
        if fallback.items.len() == 1 {
            media = Some(fallback.items[0].media.clone());
        }
        let already_same = previous_binding.is_some_and(|prev| {
            prev.decision == Decision::Auto && prev.items == fallback.items
        });
        edit.nodes = fallback.nodes;
        if !already_same {
            edit.bindings.push(FileBinding {
                file,
                decision: Decision::Auto,
                items: fallback.items,
                evidence: fallback.evidence,
                revision: job.input_revision,
            });
        }
        for reference in recognized
            .work
            .iter()
            .chain(recognized.bangumi_subject.iter())
        {
            edit.links.push(ProviderLink {
                media: fallback.root.id.clone(),
                reference: reference.clone(),
                relation: Relation::Related,
                coverage: vec![],
                evidence: "弹弹play兜底识别关联（待TMDB升级）".into(),
                confirmed: false,
                manual: false,
                revision: 0,
            });
        }
        if let (Some(media), Some(reference)) = (&media, &recognized.episode) {
            edit.links.push(ProviderLink {
                media: media.clone(),
                reference: reference.clone(),
                relation: Relation::Related,
                coverage: vec![],
                evidence: "弹弹play兜底分集关联（待TMDB升级）".into(),
                confirmed: false,
                manual: false,
                revision: 0,
            });
        }
    }
    if !conflict
        && let Some(recognized) = &report.recognition
    {
        if let Some(reference) = &recognized.episode {
            if current_danmaku_revision == input_danmaku_revision
                && !previous_danmaku.is_some_and(|b| b.manual)
            {
                edit.danmaku.push(DanmakuBinding {
                    file,
                    reference: reference.clone(),
                    media,
                    manual: false,
                    fingerprint_verified: false,
                    shift_seconds: recognized.shift_seconds,
                    user_shift_seconds: previous_danmaku.map_or(0., |b| b.user_shift_seconds),
                    revision: input_danmaku_revision,
                    display: danmaku_display(recognized),
                });
            }
        }
    }
    let input =
        serde_json::from_str::<serde_json::Value>(&job.payload).unwrap_or(serde_json::Value::Null);
    let input = input.get("input").cloned().unwrap_or(input);
    job.payload = serde_json::to_string(&serde_json::json!({"input": input, "result": report}))?;
    Ok(edit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erika_catalog::{Kind, ProviderRef, resolve::Recognition};

    fn sample_job() -> CatalogJob {
        CatalogJob {
            id: "job-1".into(),
            file: Some(31),
            input_revision: 0,
            phase: "metadata".into(),
            state: "running".into(),
            payload: serde_json::json!({"input": {"name": "Kusuriya S01E55.mkv"}}).to_string(),
            error: String::new(),
            next_attempt: 0,
        }
    }

    fn sample_recognition() -> Recognition {
        Recognition {
            work: Some(ProviderRef::dandanplay(Kind::Subject, "19308").unwrap()),
            episode: Some(ProviderRef::dandanplay(Kind::Episode, "193080008").unwrap()),
            titles: vec!["学生会也有洞！".into(), "Seitokai ni mo Ana wa Aru!".into()],
            kind: Some(Kind::Tv),
            year: Some(2026),
            season_number: Some(1),
            episode_number: Some(8),
            episode_label: Some("8".into()),
            episode_title: Some("第8话".into()),
            ..Default::default()
        }
    }

    #[test]
    fn conflicting_pending_never_fallback_binds_or_writes_danmaku() {
        for (conflict, reason) in [
            (true, "文件名与识别结果的作品冲突"),
            (true, "文件名与识别结果的集位置冲突"),
            // Legacy serialized payloads without `conflict: true` are still guarded.
            (false, "文件名与识别结果的集位置冲突"),
        ] {
            let mut job = sample_job();
            let rec = sample_recognition();
            let report = FileResolution {
                recognition: Some(rec.clone()),
                recognition_error: None,
                resolution: Ok(Resolution::Pending {
                    candidates: vec![],
                    recognition: Some(rec),
                    reason: reason.into(),
                    conflict,
                }),
            };
            let edit = plan(&mut job, 0, 0, None, None, &report).unwrap();
            assert_eq!(job.state, "pending");
            assert!(
                edit.nodes.is_empty() && edit.bindings.is_empty(),
                "conflict `{reason}` must not fallback-bind into library"
            );
            assert!(
                edit.danmaku.is_empty(),
                "conflict `{reason}` must not auto-bind danmaku"
            );
        }
    }

    #[test]
    fn non_conflicting_pending_keeps_scheme_a_fallback_and_danmaku() {
        let mut job = sample_job();
        let rec = sample_recognition();
        let report = FileResolution {
            recognition: Some(rec.clone()),
            recognition_error: None,
            resolution: Ok(Resolution::Pending {
                candidates: vec![],
                recognition: Some(rec),
                reason: "作品不唯一或缺少年份等证据，请选择作品".into(),
                conflict: false,
            }),
        };
        let edit = plan(&mut job, 0, 0, None, None, &report).unwrap();
        assert_eq!(job.state, "pending");
        assert_eq!(edit.bindings.len(), 1);
        assert_eq!(edit.danmaku.len(), 1);
    }
}
