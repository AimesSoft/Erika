//! Plan and persist TMDB → dandanplay bridge links and batch `danmaku_binding`
//! records without ever overwriting existing (or manual) danmaku bindings.
use crate::{Db, FileId};
use erika_catalog::{
    DanmakuBinding, Decision, Kind, MediaId, MediaNode, Provider, ProviderLink, ProviderRef,
    Relation,
};
use std::collections::HashSet;

/// Everything needed to bridge one TMDB season (or movie) to dandanplay.
#[derive(Clone, Debug, PartialEq)]
pub struct BridgeTarget {
    /// Season node ID for TV series, or Movie node ID for movies.
    pub target: MediaId,
    pub work: MediaNode,
    pub season: Option<MediaNode>,
    pub work_ref: ProviderRef,
    pub season_number: Option<u32>,
    pub premiere_date: String,
    pub bangumi_subject: Option<i64>,
    pub existing_dandanplay_id: Option<String>,
}

/// One bound playable file under `target` that currently has no `danmaku_binding`.
#[derive(Clone, Debug, PartialEq)]
pub struct PendingDanmakuFile {
    pub file: FileId,
    pub danmaku_revision: u64,
    pub media: MediaNode,
}

fn read_subject_id(db: &Db, media: &MediaId, provider: Provider) -> Option<String> {
    let links = db.catalog_links(media).ok()?;
    let matching: Vec<_> = links
        .iter()
        .filter(|l| {
            l.reference.provider == provider
                && l.reference.kind == Kind::Subject
                && l.reference.scope.is_empty()
                && !l.reference.id.trim().is_empty()
        })
        .collect();
    if matching.iter().any(|l| l.manual && !l.confirmed) {
        return None;
    }
    let mut confirmed: Vec<&str> = matching
        .iter()
        .filter(|l| l.confirmed && l.relation == Relation::Exact)
        .map(|l| l.reference.id.as_str())
        .collect();
    confirmed.sort_unstable();
    confirmed.dedup();
    if confirmed.len() == 1 {
        return Some(confirmed[0].to_string());
    }
    if confirmed.len() > 1 {
        return None;
    }
    let mut unconfirmed: Vec<&str> = matching
        .iter()
        .filter(|l| !l.confirmed && !l.manual)
        .map(|l| l.reference.id.as_str())
        .collect();
    unconfirmed.sort_unstable();
    unconfirmed.dedup();
    (unconfirmed.len() == 1).then(|| unconfirmed[0].to_string())
}

/// Build a bridge target for `file` if it is bound to a single TMDB episode
/// (excluding Season 0 specials) or TMDB movie and currently has no
/// `danmaku_binding`.
pub fn bridge_target_for_file(db: &Db, file: FileId) -> Option<BridgeTarget> {
    if db.catalog_danmaku(file).ok()?.is_some() {
        return None;
    }
    let binding = db.catalog_binding(file).ok()??;
    if binding.decision == Decision::Blocked || binding.items.len() != 1 {
        return None;
    }
    let media = db.catalog_node(&binding.items[0].media).ok()??;
    if media.is_fallback() {
        return None;
    }
    match media.kind {
        Kind::Episode => {
            if media.season_number == Some(0) {
                return None;
            }
            let season_id = media.parent.as_ref()?;
            bridge_target_for_node(db, season_id)
        }
        Kind::Movie => bridge_target_for_node(db, &media.id),
        _ => None,
    }
}

/// Build a bridge target for a TMDB `Season` (regular season only) or `Movie`
/// node, honoring manual dandanplay revocations.
pub fn bridge_target_for_node(db: &Db, target: &MediaId) -> Option<BridgeTarget> {
    let node = db.catalog_node(target).ok()??;
    if node.is_fallback() {
        return None;
    }
    let (work, season) = match node.kind {
        Kind::Season => {
            if node.season_number == Some(0) {
                return None;
            }
            let work = db.catalog_node(&node.root).ok()??;
            if work.kind != Kind::Tv || work.is_fallback() {
                return None;
            }
            (work, Some(node))
        }
        Kind::Movie => (node, None),
        _ => return None,
    };
    let work_ref = work
        .reference
        .clone()
        .filter(|r| r.provider == Provider::Tmdb && r.kind.work())?;
    let target_links = db.catalog_links(target).unwrap_or_default();
    if target_links.iter().any(|l| {
        l.manual
            && !l.confirmed
            && l.reference.provider == Provider::Dandanplay
            && l.reference.kind == Kind::Subject
            && l.reference.scope.is_empty()
    }) {
        return None;
    }
    let season_number = season.as_ref().and_then(|s| s.season_number);
    let regular_seasons = if work.kind == Kind::Tv {
        db.catalog_children(&work.id)
            .unwrap_or_default()
            .into_iter()
            .filter(|n| n.kind == Kind::Season && n.season_number.is_some_and(|s| s > 0))
            .count()
    } else {
        0
    };
    let allow_root_fallback =
        *target != work.id && regular_seasons <= 1 && season_number.unwrap_or(1) <= 1;
    let existing_dandanplay_id = read_subject_id(db, target, Provider::Dandanplay)
        .or_else(|| allow_root_fallback.then(|| read_subject_id(db, &work.id, Provider::Dandanplay)).flatten());
    let bangumi_subject = read_subject_id(db, target, Provider::Bangumi)
        .or_else(|| allow_root_fallback.then(|| read_subject_id(db, &work.id, Provider::Bangumi)).flatten())
        .and_then(|id| id.parse::<i64>().ok())
        .filter(|&id| id > 0);
    let premiere_date = season
        .as_ref()
        .map(|s| s.date.as_str())
        .filter(|d| !d.is_empty())
        .unwrap_or(work.date.as_str())
        .to_string();
    Some(BridgeTarget {
        target: target.clone(),
        work,
        season,
        work_ref,
        season_number,
        premiere_date,
        bangumi_subject,
        existing_dandanplay_id,
    })
}

/// Collect every single-item TMDB-bound file under `target` that still lacks a
/// `danmaku_binding` (plus `extra_file` if it belongs to `target` without a
/// library address row).
pub fn pending_danmaku_files(
    db: &Db,
    target: &MediaId,
    extra_file: Option<FileId>,
) -> Vec<PendingDanmakuFile> {
    let mut seen_files = HashSet::new();
    let mut out = Vec::new();
    let mut consider = |file: FileId, media_id: &MediaId| {
        if !seen_files.insert(file) {
            return;
        }
        if db.catalog_danmaku(file).ok().flatten().is_some() {
            return;
        }
        let Some(binding) = db.catalog_binding(file).ok().flatten() else {
            return;
        };
        if binding.decision == Decision::Blocked
            || binding.items.len() != 1
            || binding.items[0].media != *media_id
        {
            return;
        }
        let Some(media) = db.catalog_node(media_id).ok().flatten() else {
            return;
        };
        if media.is_fallback() {
            return;
        }
        let belongs = match media.kind {
            Kind::Episode => {
                media.season_number != Some(0) && media.parent.as_ref() == Some(target)
            }
            Kind::Movie => media.id == *target,
            _ => false,
        };
        if !belongs {
            return;
        }
        let Ok(danmaku_revision) = db.catalog_danmaku_revision(file) else {
            return;
        };
        out.push(PendingDanmakuFile {
            file,
            danmaku_revision,
            media,
        });
    };

    for mf in db.catalog_files(target).unwrap_or_default() {
        consider(mf.file, &mf.media);
    }
    if let Some(file) = extra_file
        && let Ok(Some(binding)) = db.catalog_binding(file)
        && binding.items.len() == 1
    {
        consider(file, &binding.items[0].media);
    }
    out
}

/// Persist an automatic TMDB → dandanplay `ProviderLink` on `target` unless
/// it already exists or conflicts with a manual/confirmed link.
pub fn persist_dandanplay_link(db: &Db, target: &MediaId, reference: &ProviderRef) -> bool {
    if reference.provider != Provider::Dandanplay
        || reference.kind != Kind::Subject
        || !reference.scope.is_empty()
        || reference.validate().is_err()
    {
        return false;
    }
    let existing = db.catalog_links(target).unwrap_or_default();
    if existing.iter().any(|l| l.reference == *reference) {
        return false;
    }
    if existing.iter().any(|l| {
        l.reference.provider == Provider::Dandanplay
            && l.reference.kind == Kind::Subject
            && l.reference.scope.is_empty()
            && (l.manual || (l.confirmed && l.relation == Relation::Exact))
    }) {
        return false;
    }
    let can_confirm = db
        .catalog_by_ref(reference)
        .is_ok_and(|claimed| claimed.iter().all(|n| n.id == *target));
    let link = ProviderLink {
        media: target.clone(),
        reference: reference.clone(),
        relation: Relation::Exact,
        coverage: Vec::new(),
        evidence: "弹弹play 自动关联".into(),
        confirmed: can_confirm,
        manual: false,
        revision: 0,
    };
    db.catalog_link(&link).is_ok()
}

/// Persist the bridged dandanplay `ProviderLink` and batch-write
/// `DanmakuBinding` for every bound file under `target` that currently has
/// none. Existing (including manual) bindings are never overwritten.
pub fn apply_danmaku_batch(
    db: &Db,
    target: &MediaId,
    reference: &ProviderRef,
    extra_file: Option<FileId>,
    build: impl Fn(FileId, u64, &MediaNode) -> Option<DanmakuBinding>,
) -> usize {
    persist_dandanplay_link(db, target, reference);
    let pending = pending_danmaku_files(db, target, extra_file);
    let mut written = 0;
    for item in pending {
        let Some(binding) = build(item.file, item.danmaku_revision, &item.media) else {
            continue;
        };
        if db.catalog_danmaku(item.file).ok().flatten().is_some() {
            continue;
        }
        if db.catalog_set_danmaku(&binding).is_ok() {
            written += 1;
        }
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Fingerprint;
    use erika_catalog::{BindingItem, FileBinding, artwork::Artwork};

    fn node(
        kind: Kind,
        ref_id: &str,
        parent: Option<MediaId>,
        root: Option<MediaId>,
        season: Option<u32>,
        episode: Option<u32>,
        title: &str,
        date: &str,
    ) -> MediaNode {
        let reference = ProviderRef::tmdb(kind, ref_id.parse().unwrap()).unwrap();
        let id = MediaId::for_ref(&reference);
        MediaNode {
            root: root.unwrap_or_else(|| id.clone()),
            id,
            kind,
            parent,
            season_number: season,
            episode_number: episode,
            original_label: String::new(),
            title: title.into(),
            original_title: String::new(),
            overview: String::new(),
            date: date.into(),
            original_language: "ja".into(),
            runtime_minutes: None,
            reference: Some(reference),
            artwork: Artwork::default(),
            revision: 0,
        }
    }

    #[test]
    fn batch_bridge_persists_provider_link_binds_missing_files_and_preserves_manual() {
        let db = Db::in_memory();
        let source = db
            .add_source("folder", "anime", "file:///fma", "anime")
            .unwrap();
        let work = node(
            Kind::Tv,
            "37863",
            None,
            None,
            None,
            None,
            "钢之炼金术师",
            "2003-10-04",
        );
        let s1 = node(
            Kind::Season,
            "378631",
            Some(work.id.clone()),
            Some(work.id.clone()),
            Some(1),
            None,
            "第 1 季",
            "2003-10-04",
        );
        let s0 = node(
            Kind::Season,
            "378630",
            Some(work.id.clone()),
            Some(work.id.clone()),
            Some(0),
            None,
            "特别篇",
            "",
        );
        let ep1 = node(
            Kind::Episode,
            "3786301",
            Some(s1.id.clone()),
            Some(work.id.clone()),
            Some(1),
            Some(1),
            "挑战太阳的人",
            "2003-10-04",
        );
        let ep2 = node(
            Kind::Episode,
            "3786302",
            Some(s1.id.clone()),
            Some(work.id.clone()),
            Some(1),
            Some(2),
            "禁忌的身体",
            "2003-10-11",
        );
        let ep15 = node(
            Kind::Episode,
            "3786315",
            Some(s1.id.clone()),
            Some(work.id.clone()),
            Some(1),
            Some(15),
            "伊修巴尔大屠杀",
            "2004-01-17",
        );
        let sp1 = node(
            Kind::Episode,
            "3786399",
            Some(s0.id.clone()),
            Some(work.id.clone()),
            Some(0),
            Some(1),
            "SP",
            "",
        );
        db.catalog_save_nodes(&[
            work.clone(),
            s1.clone(),
            s0.clone(),
            ep1.clone(),
            ep2.clone(),
            ep15.clone(),
            sp1.clone(),
        ])
        .unwrap();

        let add_file = |name: &str, md5: &str, media: &MediaNode| -> FileId {
            db.saw(
                source,
                &format!("file:///fma/{name}"),
                100,
                1,
                Some(&Fingerprint {
                    md5: md5.into(),
                    size: 100,
                }),
            )
            .unwrap();
            let file = db
                .file_id(&Fingerprint {
                    md5: md5.into(),
                    size: 100,
                })
                .unwrap();
            db.catalog_apply(
                &[],
                &[],
                &[FileBinding {
                    file,
                    revision: 0,
                    decision: Decision::Manual,
                    items: vec![BindingItem {
                        media: media.id.clone(),
                        start_seconds: None,
                        end_seconds: None,
                    }],
                    evidence: "test".into(),
                }],
                &[],
            )
            .unwrap();
            file
        };
        let f1 = add_file("01.mkv", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", &ep1);
        let f2 = add_file("02.mkv", "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", &ep2);
        let f15 = add_file("15.mkv", "cccccccccccccccccccccccccccccccc", &ep15);
        let fsp = add_file("sp.mkv", "dddddddddddddddddddddddddddddddd", &sp1);

        // Give f2 a manual danmaku binding that must NEVER be overwritten.
        let manual_f2 = db
            .catalog_set_danmaku(&DanmakuBinding {
                file: f2,
                reference: ProviderRef {
                    provider: Provider::Dandanplay,
                    scope: String::new(),
                    kind: Kind::Episode,
                    id: "99999999".into(),
                },
                media: Some(ep2.id.clone()),
                manual: true,
                fingerprint_verified: false,
                shift_seconds: 0.0,
                user_shift_seconds: 1.5,
                revision: 0,
                display: None,
            })
            .unwrap();

        // Root Bangumi link is visible to single-season S01 target.
        db.catalog_link(&ProviderLink {
            media: work.id.clone(),
            reference: ProviderRef {
                provider: Provider::Bangumi,
                scope: String::new(),
                kind: Kind::Subject,
                id: "315".into(),
            },
            relation: Relation::Exact,
            coverage: Vec::new(),
            evidence: "test".into(),
            confirmed: false,
            manual: false,
            revision: 0,
        })
        .unwrap();

        let target = bridge_target_for_file(&db, f15).expect("S01 target");
        assert_eq!(target.target, s1.id);
        assert_eq!(target.bangumi_subject, Some(315));
        assert!(bridge_target_for_file(&db, f2).is_none());
        assert!(bridge_target_for_file(&db, fsp).is_none());

        let ddp_ref = ProviderRef {
            provider: Provider::Dandanplay,
            scope: String::new(),
            kind: Kind::Subject,
            id: "136".into(),
        };
        let written = apply_danmaku_batch(&db, &s1.id, &ddp_ref, None, |file, rev, media| {
            let ep_num = media.episode_number?;
            Some(DanmakuBinding {
                file,
                reference: ProviderRef {
                    provider: Provider::Dandanplay,
                    scope: String::new(),
                    kind: Kind::Episode,
                    id: format!("136{ep_num:04}"),
                },
                media: Some(media.id.clone()),
                manual: false,
                fingerprint_verified: false,
                shift_seconds: 0.0,
                user_shift_seconds: 0.0,
                revision: rev,
                display: None,
            })
        });
        assert_eq!(written, 2);
        assert_eq!(
            db.catalog_danmaku(f1).unwrap().unwrap().reference.id,
            "1360001"
        );
        assert_eq!(
            db.catalog_danmaku(f15).unwrap().unwrap().reference.id,
            "1360015"
        );
        // Manual binding preserved untouched.
        assert_eq!(db.catalog_danmaku(f2).unwrap().unwrap(), manual_f2);
        // Season 0 special not bound.
        assert!(db.catalog_danmaku(fsp).unwrap().is_none());
        // ProviderLink persisted on S01 for future reuse.
        let reloaded = bridge_target_for_node(&db, &s1.id).unwrap();
        assert_eq!(reloaded.existing_dandanplay_id.as_deref(), Some("136"));
    }
}
