//! Reviews come only from Bangumi. A missing mapping is not a request to
//! substitute another provider's reviews, and stale replies cannot change views.
//! Reading them never grants permission to write an account.
use super::*;
use erika_catalog::{Kind, MediaId, Provider, ProviderLink, Relation};
use erika_dandanplay::reviews::{self as api, Review};
use std::collections::HashSet;

const AUTO_BRIDGE_EVIDENCE: &str = "弹弹/Bangumi 自动桥接，待确认";
const AUTO_BRIDGE_EXACT_EVIDENCE: &str = "弹弹/Bangumi 自动关联";

/// Returns true iff `media` can safely receive a confirmed `Exact` automatic
/// link to `reference` without violating uniqueness or overriding manual choices.
pub(super) fn can_confirm_exact_link(
    db: &erika_store::Db,
    media: &MediaId,
    reference: &erika_catalog::ProviderRef,
) -> bool {
    let Ok(existing) = db.catalog_links(media) else {
        return false;
    };
    if existing.iter().any(|l| {
        l.reference.provider == reference.provider
            && l.reference.kind == reference.kind
            && l.reference.scope == reference.scope
            && ((l.manual && l.reference == *reference)
                || (l.manual && !l.confirmed)
                || (l.confirmed && l.relation == Relation::Exact && l.reference != *reference))
    }) {
        return false;
    }
    let Ok(claimed) = db.catalog_by_ref(reference) else {
        return false;
    };
    claimed.iter().all(|n| &n.id == media)
}

fn is_generic_season_title(title: &str) -> bool {
    let trimmed = title.trim();
    if trimmed.is_empty() {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "specials"
            | "special"
            | "ova"
            | "oad"
            | "ona"
            | "sp"
            | "extra"
            | "extras"
            | "特别篇"
            | "特別篇"
            | "特典"
            | "番外"
            | "番外篇"
    ) {
        return true;
    }
    for prefix in ["season", "series", "part", "cour"] {
        if let Some(rest) = lower.strip_prefix(prefix) {
            let rest = rest.trim();
            if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                return true;
            }
        }
    }
    if let Some(rest) = lower.strip_prefix('s')
        && !rest.is_empty()
        && rest.chars().all(|c| c.is_ascii_digit())
    {
        return true;
    }
    if let Some(rest) = trimmed.strip_prefix('第') {
        let rest = rest.trim();
        for suffix in ["季", "期", "部分", "部", "章", "クール"] {
            if let Some(mid) = rest.strip_suffix(suffix) {
                let mid = mid.trim();
                if !mid.is_empty()
                    && mid.chars().all(|c| {
                        c.is_ascii_digit()
                            || matches!(
                                c,
                                '零' | '〇'
                                    | '一'
                                    | '二'
                                    | '两'
                                    | '三'
                                    | '四'
                                    | '五'
                                    | '六'
                                    | '七'
                                    | '八'
                                    | '九'
                                    | '十'
                                    | '百'
                            )
                    })
                {
                    return true;
                }
            }
        }
    }
    false
}

fn bridge_titles(
    work_node: &erika_catalog::MediaNode,
    season_node: Option<&erika_catalog::MediaNode>,
) -> Vec<String> {
    let mut titles = Vec::new();
    let mut push = |value: &str| {
        let trimmed = value.trim();
        if !trimmed.is_empty() && !titles.iter().any(|t| t == trimmed) {
            titles.push(trimmed.to_string());
        }
    };
    if let Some(season) = season_node
        && !is_generic_season_title(&season.title)
    {
        push(&season.title);
    }
    push(&work_node.original_title);
    push(&work_node.title);
    titles
}

pub(super) struct Finished {
    generation: u64,
    id: String,
    target: Option<MediaId>,
    bridged: Option<erika_dandanplay::catalog::Bridge>,
    bridged_dandanplay: Option<erika_catalog::ProviderRef>,
    subject: Option<i64>,
    result: Result<Vec<Review>, erika_dandanplay::Error>,
    subject_info: Result<erika_dandanplay::bangumi::Subject, erika_dandanplay::Error>,
}
#[derive(Default)]
pub(super) struct Runtime {
    generation: u64,
    in_flight_bridge: Option<MediaId>,
    in_flight_dandanplay_bridge: Option<MediaId>,
    attempted_bridge: HashSet<MediaId>,
    attempted_dandanplay_bridge: HashSet<MediaId>,
}
impl Runtime {
    pub fn cancel(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        if let Some(target) = self.in_flight_bridge.take() {
            self.attempted_bridge.remove(&target);
        }
        if let Some(target) = self.in_flight_dandanplay_bridge.take() {
            self.attempted_dandanplay_bridge.remove(&target);
        }
    }
    pub fn reset_bridge(&mut self) {
        self.in_flight_bridge = None;
        self.in_flight_dandanplay_bridge = None;
        self.attempted_bridge.clear();
        self.attempted_dandanplay_bridge.clear();
    }
}
/// Public reviews, scores and fallback Chinese summaries need no account
/// permission. They come from the confirmed link, or else from the single
/// unconfirmed subject recorded on exactly this media (the season a calendar
/// entry airs as). Writes still require a confirmed link (`sync::subject`); a
/// revoked link is never read.
pub(super) fn reading_provider_subject(
    db: &erika_store::Db,
    media: &MediaId,
    provider: Provider,
) -> Option<i64> {
    let positive = |id: &str| id.parse::<i64>().ok().filter(|id| *id > 0);
    match sync::subject(db, media, provider) {
        Ok(Some(link)) => return positive(&link.reference.id),
        Ok(None) => {}
        Err(_) => return None,
    }
    let links = db.catalog_links(media).ok()?;
    let mut ids: Vec<&str> = links
        .iter()
        .filter(|l| {
            !l.confirmed
                && !l.manual
                && l.reference.provider == provider
                && l.reference.kind == erika_catalog::Kind::Subject
                && l.reference.scope.is_empty()
        })
        .map(|l| l.reference.id.as_str())
        .collect();
    ids.sort_unstable();
    ids.dedup();
    match ids.as_slice() {
        [id] => positive(id),
        _ => None,
    }
}
pub(super) fn reading_subject(db: &erika_store::Db, media: &MediaId) -> Option<i64> {
    reading_provider_subject(db, media, Provider::Bangumi)
}
pub(super) fn cached_rating(db: &erika_store::Db, media: &MediaId) -> f64 {
    reading_subject(db, media)
        .and_then(|subject| db.setting(&format!("bangumi.rating.{subject}")))
        .and_then(|text| text.parse::<f64>().ok())
        .filter(|rating| rating.is_finite() && (0.0..=10.0).contains(rating))
        .unwrap_or(0.0)
}
pub(super) fn cached_season_meta(
    db: &erika_store::Db,
    media: &MediaId,
) -> (Option<String>, Option<String>, Option<String>) {
    let Some(subject) = reading_subject(db, media) else {
        return (None, None, None);
    };
    let clean = |key: String| {
        db.setting(&key).and_then(|v| {
            let trimmed = v.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        })
    };
    (
        clean(format!("bangumi.title_ja.{subject}")),
        clean(format!("bangumi.title_cn.{subject}")),
        clean(format!("bangumi.cover.{subject}"))
            .filter(|u| u.starts_with("https://"))
            .map(|u| erika_catalog::artwork::accelerate_bangumi_image(&u)),
    )
}
pub(super) fn collect_bangumi_subject_settings(
    subject: i64,
    info: &erika_dandanplay::bangumi::Subject,
    out: &mut Vec<(String, Option<String>)>,
) -> bool {
    let mut changed = false;
    if info.rating.is_finite() && (0.0..=10.0).contains(&info.rating) {
        out.push((
            format!("bangumi.rating.{subject}"),
            Some(info.rating.to_string()),
        ));
    }
    if !info.name.trim().is_empty() {
        out.push((
            format!("bangumi.title_ja.{subject}"),
            Some(info.name.trim().to_string()),
        ));
        changed = true;
    }
    if !info.name_cn.trim().is_empty() {
        out.push((
            format!("bangumi.title_cn.{subject}"),
            Some(info.name_cn.trim().to_string()),
        ));
        changed = true;
    }
    if info.image_url.trim().starts_with("https://") {
        out.push((
            format!("bangumi.cover.{subject}"),
            Some(info.image_url.trim().to_string()),
        ));
        changed = true;
    }
    if !info.summary.trim().is_empty() {
        out.push((
            format!("bangumi.summary.{subject}"),
            Some(info.summary.trim().to_string()),
        ));
        changed = true;
    }
    changed
}

pub(super) fn save_bangumi_subject(
    db: &erika_store::Db,
    subject: i64,
    info: &erika_dandanplay::bangumi::Subject,
) -> bool {
    let mut pairs = Vec::with_capacity(5);
    collect_bangumi_subject_settings(subject, info, &mut pairs);
    let changed = db.set_settings_if_changed(&pairs);
    changed.iter().any(|k| {
        k.starts_with("bangumi.title_ja.")
            || k.starts_with("bangumi.title_cn.")
            || k.starts_with("bangumi.cover.")
            || k.starts_with("bangumi.summary.")
    })
}
/// Cached provider synopses `(Bangumi, dandanplay)` for `media`. Callers rank
/// Chinese text ahead of untranslated Japanese blurbs copied onto Bangumi.
pub(super) fn cached_summaries(db: &erika_store::Db, media: &MediaId) -> [Option<String>; 2] {
    [
        (Provider::Bangumi, "bangumi.summary"),
        (Provider::Dandanplay, "dandanplay.summary"),
    ]
    .map(|(provider, prefix)| {
        let id = reading_provider_subject(db, media, provider)?;
        let text = db.setting(&format!("{prefix}.{id}"))?;
        let trimmed = text.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    })
}
pub(super) struct BangumiBridgeCandidate {
    pub target: MediaId,
    pub work_ref: erika_catalog::ProviderRef,
    pub work_is_tv: bool,
    pub titles: Vec<String>,
    pub season_number: Option<u32>,
    pub premiere_date: String,
    pub existing_ddp: Option<String>,
}

pub(super) struct DdpBridgeCandidate {
    pub target: MediaId,
    pub work_ref: erika_catalog::ProviderRef,
    pub work_is_tv: bool,
    pub titles: Vec<String>,
    pub premiere_date: String,
}

pub(super) struct PreloadedReviews {
    pub target: MediaId,
    pub needs_root_bangumi_promotion: bool,
    pub subject: Option<i64>,
    pub cached_reviews: Option<Vec<Review>>,
    pub ddp_bridge: Option<DdpBridgeCandidate>,
    pub bangumi_bridge: Option<BangumiBridgeCandidate>,
}

fn can_promote_single_season_root_bangumi(
    db: &erika_store::Db,
    root: &MediaId,
    target: &MediaId,
    target_node: Option<&erika_catalog::MediaNode>,
    regular_seasons: usize,
) -> bool {
    if target == root || regular_seasons > 1 {
        return false;
    }
    let Some(target_node) = target_node else {
        return false;
    };
    if target_node.kind != Kind::Season || !target_node.season_number.is_some_and(|n| n > 0) {
        return false;
    }
    if reading_subject(db, target).is_some() {
        return false;
    }
    let target_links = db.catalog_links(target).unwrap_or_default();
    if target_links.iter().any(|l| {
        l.manual
            && l.reference.provider == Provider::Bangumi
            && l.reference.kind == Kind::Subject
            && l.reference.scope.is_empty()
    }) {
        return false;
    }
    let Some(subject_id) = reading_subject(db, root) else {
        return false;
    };
    let reference = erika_catalog::ProviderRef {
        provider: Provider::Bangumi,
        scope: String::new(),
        kind: Kind::Subject,
        id: subject_id.to_string(),
    };
    let root_links = db.catalog_links(root).unwrap_or_default();
    if root_links
        .iter()
        .find(|l| l.reference == reference)
        .is_some_and(|l| l.relation == Relation::PartOf)
    {
        return false;
    }
    if !can_confirm_exact_link(db, target, &reference) {
        return false;
    }
    let previous = target_links.iter().find(|l| l.reference == reference);
    !previous.is_some_and(|l| l.manual || l.confirmed)
}

pub(super) fn preload_opened_reviews(
    db: &erika_store::Db,
    work_node: &erika_catalog::MediaNode,
    selected_node: Option<&erika_catalog::MediaNode>,
    regular_seasons: usize,
    account_media: &MediaId,
    dandanplay_signed_in: bool,
) -> PreloadedReviews {
    let needs_root_bangumi_promotion = can_promote_single_season_root_bangumi(
        db,
        &work_node.id,
        account_media,
        selected_node,
        regular_seasons,
    );
    let subject = reading_subject(db, account_media).or_else(|| {
        if regular_seasons <= 1 && work_node.id != *account_media {
            reading_subject(db, &work_node.id)
        } else {
            None
        }
    });
    if let Some(subject_id) = subject {
        let cached_reviews = db
            .setting(&format!("bangumi.reviews.{subject_id}"))
            .and_then(|text| serde_json::from_str::<Vec<Review>>(&text).ok());
        let ddp_bridge = if dandanplay_signed_in {
            work_node.reference.clone().and_then(|work_ref| {
                let existing_links = db.catalog_links(account_media).unwrap_or_default();
                if existing_links.iter().any(|l| {
                    l.manual && !l.confirmed && l.reference.provider == Provider::Dandanplay
                }) {
                    return None;
                }
                if sync::read_subject(db, account_media, Provider::Dandanplay)
                    .ok()
                    .flatten()
                    .is_some()
                {
                    return None;
                }
                let season_node = (*account_media != work_node.id)
                    .then_some(selected_node)
                    .flatten();
                let premiere_date = season_node
                    .map(|s| s.date.clone())
                    .filter(|d| !d.is_empty())
                    .unwrap_or_else(|| work_node.date.clone());
                let titles = bridge_titles(work_node, season_node);
                Some(DdpBridgeCandidate {
                    target: account_media.clone(),
                    work_ref,
                    work_is_tv: work_node.kind == Kind::Tv,
                    titles,
                    premiere_date,
                })
            })
        } else {
            None
        };
        return PreloadedReviews {
            target: account_media.clone(),
            needs_root_bangumi_promotion,
            subject: Some(subject_id),
            cached_reviews,
            ddp_bridge,
            bangumi_bridge: None,
        };
    }

    let bangumi_bridge = work_node.reference.clone().and_then(|work_ref| {
        let existing_links = db.catalog_links(account_media).unwrap_or_default();
        if existing_links
            .iter()
            .any(|l| l.manual && !l.confirmed && l.reference.provider == Provider::Bangumi)
        {
            return None;
        }
        let season_node = (*account_media != work_node.id)
            .then_some(selected_node)
            .flatten();
        let premiere_date = season_node
            .map(|s| s.date.clone())
            .filter(|d| !d.is_empty())
            .unwrap_or_else(|| work_node.date.clone());
        let season_number = season_node.and_then(|s| s.season_number);
        let existing_ddp = reading_provider_subject(db, account_media, Provider::Dandanplay)
            .or_else(|| {
                (regular_seasons <= 1
                    && season_number.unwrap_or(1) <= 1
                    && *account_media != work_node.id)
                    .then(|| reading_provider_subject(db, &work_node.id, Provider::Dandanplay))
                    .flatten()
            })
            .map(|id| id.to_string());
        if premiere_date.is_empty() && existing_ddp.is_none() {
            return None;
        }
        let titles = bridge_titles(work_node, season_node);
        Some(BangumiBridgeCandidate {
            target: account_media.clone(),
            work_ref,
            work_is_tv: work_node.kind == Kind::Tv,
            titles,
            season_number,
            premiere_date,
            existing_ddp,
        })
    });

    PreloadedReviews {
        target: account_media.clone(),
        needs_root_bangumi_promotion,
        subject: None,
        cached_reviews: None,
        ddp_bridge: None,
        bangumi_bridge,
    }
}

impl AnimeEngine {
    pub(super) fn review_subject(&self) -> Option<i64> {
        let media = self.account_media().ok()?;
        if let Some(id) = reading_subject(&self.db, &media) {
            return Some(id);
        }
        // Single-season works recognized from local files store their
        // unconfirmed Bangumi link on the root work node.
        let regular_seasons = self.state.seasons.iter().filter(|s| s.number > 0).count();
        if regular_seasons <= 1
            && let Ok(root) = MediaId::parse(&self.state.opened)
            && root != media
        {
            return reading_subject(&self.db, &root);
        }
        None
    }
    /// For single-season shows whose Bangumi subject was recorded on the root
    /// work node (e.g. by local file recognition), promote that link onto S01
    /// when S01 itself has no Bangumi link and no manual decision or conflict.
    fn promote_single_season_root_bangumi(&mut self) {
        let Ok(target) = self.account_media() else {
            return;
        };
        let Ok(root) = MediaId::parse(&self.state.opened) else {
            return;
        };
        if target == root {
            return;
        }
        let Ok(Some(target_node)) = self.db.catalog_node(&target) else {
            return;
        };
        if target_node.kind != Kind::Season || !target_node.season_number.is_some_and(|n| n > 0) {
            return;
        }
        let state_regular = self.state.seasons.iter().filter(|s| s.number > 0).count();
        let db_regular = self
            .db
            .catalog_children(&root)
            .unwrap_or_default()
            .into_iter()
            .filter(|n| n.kind == Kind::Season && n.season_number.is_some_and(|s| s > 0))
            .count();
        if state_regular > 1 || db_regular > 1 {
            return;
        }
        if reading_subject(&self.db, &target).is_some() {
            return;
        }
        let target_links = self.db.catalog_links(&target).unwrap_or_default();
        if target_links.iter().any(|l| {
            l.manual
                && l.reference.provider == Provider::Bangumi
                && l.reference.kind == Kind::Subject
                && l.reference.scope.is_empty()
        }) {
            return;
        }
        let Some(subject_id) = reading_subject(&self.db, &root) else {
            return;
        };
        let reference = erika_catalog::ProviderRef {
            provider: Provider::Bangumi,
            scope: String::new(),
            kind: Kind::Subject,
            id: subject_id.to_string(),
        };
        let root_links = self.db.catalog_links(&root).unwrap_or_default();
        if root_links
            .iter()
            .find(|l| l.reference == reference)
            .is_some_and(|l| l.relation == Relation::PartOf)
        {
            return;
        }
        if !can_confirm_exact_link(&self.db, &target, &reference) {
            return;
        }
        let previous = target_links.iter().find(|l| l.reference == reference);
        if previous.is_some_and(|l| l.manual || l.confirmed) {
            return;
        }
        let link = ProviderLink {
            media: target,
            reference,
            relation: Relation::Exact,
            coverage: Vec::new(),
            evidence: AUTO_BRIDGE_EXACT_EVIDENCE.into(),
            confirmed: true,
            manual: false,
            revision: previous.map_or(0, |l| l.revision),
        };
        if self.db.catalog_apply(&[], &[link], &[], &[]).is_ok() {
            self.catalog_written = true;
            self.show_account_marks();
            if self.syncs.opened.is_some() {
                self.sync_opened_refresh();
            }
        }
    }
    fn spawn_subject_reviews(
        &mut self,
        subject: i64,
        ddp_bridge_plan: Option<(MediaId, erika_catalog::ProviderRef, Vec<String>, String)>,
    ) {
        let target = ddp_bridge_plan
            .as_ref()
            .map(|(target, _, _, _)| target.clone());
        self.state.comments_loading = true;
        let generation = self.reviews.generation;
        let id = self.state.opened.clone();
        let session = self.current_task_session();
        let inbox = self.inbox.clone();
        let wake = bern::wake::waker();
        erika_catalog::client::spawn(async move {
            let result = api::bangumi(subject).await;
            let subject_info = erika_dandanplay::bangumi::subject(subject).await;
            let bridged_dandanplay =
                if let Some((_, work_ref, titles, premiere_date)) = ddp_bridge_plan {
                    erika_dandanplay::catalog::bridge_dandanplay(
                        &work_ref,
                        &titles,
                        &premiere_date,
                        Some(subject),
                    )
                    .await
                } else {
                    None
                };
            inbox
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(Done::Reviews(
                    session,
                    Finished {
                        generation,
                        id,
                        target,
                        bridged: None,
                        bridged_dandanplay,
                        subject: Some(subject),
                        result,
                        subject_info,
                    },
                ));
            if let Some(wake) = wake {
                wake.wake();
            }
        });
    }

    fn spawn_bangumi_bridge(
        &mut self,
        target: MediaId,
        work_ref: erika_catalog::ProviderRef,
        titles: Vec<String>,
        season_number: Option<u32>,
        premiere_date: String,
        existing_ddp: Option<String>,
    ) {
        self.state.comments_loading = true;
        let generation = self.reviews.generation;
        let id = self.state.opened.clone();
        let session = self.current_task_session();
        let inbox = self.inbox.clone();
        let wake = bern::wake::waker();
        erika_catalog::client::spawn(async move {
            let bridged = erika_dandanplay::catalog::bridge_bangumi(
                &work_ref,
                &titles,
                season_number,
                &premiere_date,
                existing_ddp.as_deref(),
            )
            .await;
            let Some(bridge) = bridged else {
                inbox
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push(Done::Reviews(
                        session,
                        Finished {
                            generation,
                            id,
                            target: Some(target),
                            bridged: None,
                            bridged_dandanplay: None,
                            subject: None,
                            result: Ok(Vec::new()),
                            subject_info: Err(erika_dandanplay::Error {
                                message: String::new(),
                                sign_in: false,
                            }),
                        },
                    ));
                if let Some(wake) = wake {
                    wake.wake();
                }
                return;
            };
            let subject: i64 = bridge.bangumi.id.parse().unwrap_or(0);
            let result = api::bangumi(subject).await;
            let subject_info = erika_dandanplay::bangumi::subject(subject).await;
            inbox
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(Done::Reviews(
                    session,
                    Finished {
                        generation,
                        id,
                        target: Some(target),
                        bridged: Some(bridge),
                        bridged_dandanplay: None,
                        subject: Some(subject),
                        result,
                        subject_info,
                    },
                ));
            if let Some(wake) = wake {
                wake.wake();
            }
        });
    }

    pub(super) fn load_reviews_preloaded(&mut self, preloaded: PreloadedReviews) {
        if preloaded.needs_root_bangumi_promotion {
            self.load_reviews();
            return;
        }
        let current_target = Some(preloaded.target.clone());
        let subject = preloaded.subject;
        if subject.is_none()
            && self.state.comments_loading
            && self.reviews.in_flight_bridge == current_target
        {
            return;
        }
        self.reviews.cancel();
        self.state.comments.clear();
        self.state.has_comments = false;
        self.state.comments_loading = false;
        self.state.comments_source = "Bangumi".into();
        self.state.comments_error.clear();
        if let Some(subject) = subject {
            if let Some(rows) = &preloaded.cached_reviews {
                self.show_reviews(rows);
            }
            if !self.metadata.network_enabled() {
                return;
            }
            let ddp_bridge_plan = if self.accounts.dandanplay {
                preloaded.ddp_bridge.and_then(|cand| {
                    if (cand.work_is_tv
                        && self.state.seasons.is_empty()
                        && self.state.details_loading)
                        || self
                            .reviews
                            .attempted_dandanplay_bridge
                            .contains(&cand.target)
                    {
                        return None;
                    }
                    self.reviews
                        .attempted_dandanplay_bridge
                        .insert(cand.target.clone());
                    self.reviews.in_flight_dandanplay_bridge = Some(cand.target.clone());
                    Some((cand.target, cand.work_ref, cand.titles, cand.premiere_date))
                })
            } else {
                None
            };
            self.spawn_subject_reviews(subject, ddp_bridge_plan);
            return;
        }
        if !self.metadata.network_enabled() {
            return;
        }
        let Some(cand) = preloaded.bangumi_bridge else {
            return;
        };
        if (cand.work_is_tv && self.state.seasons.is_empty() && self.state.details_loading)
            || self.reviews.attempted_bridge.contains(&cand.target)
        {
            return;
        }
        self.reviews.attempted_bridge.insert(cand.target.clone());
        self.reviews.in_flight_bridge = Some(cand.target.clone());
        self.spawn_bangumi_bridge(
            cand.target,
            cand.work_ref,
            cand.titles,
            cand.season_number,
            cand.premiere_date,
            cand.existing_ddp,
        );
    }

    pub(super) fn load_reviews(&mut self) {
        self.promote_single_season_root_bangumi();
        let current_target = self.account_media().ok();
        let subject = self.review_subject();
        // If an auto-bridge for this exact target is already in flight and no
        // Bangumi subject has appeared yet (e.g. a concurrent TMDB metadata
        // refresh just finished), let the in-flight bridge finish instead of
        // cancelling it and stranding the target.
        if subject.is_none()
            && self.state.comments_loading
            && current_target.is_some()
            && self.reviews.in_flight_bridge == current_target
        {
            return;
        }
        self.reviews.cancel();
        self.state.comments.clear();
        self.state.has_comments = false;
        self.state.comments_loading = false;
        self.state.comments_source = "Bangumi".into();
        self.state.comments_error.clear();
        if let Some(subject) = subject {
            if let Some(rows) = self
                .db
                .setting(&format!("bangumi.reviews.{subject}"))
                .and_then(|text| serde_json::from_str::<Vec<Review>>(&text).ok())
            {
                self.show_reviews(&rows);
            }
            if !self.metadata.network_enabled() {
                return;
            }
            let ddp_bridge_plan = if self.accounts.dandanplay {
                self.dandanplay_bridge_plan(subject)
            } else {
                None
            };
            self.spawn_subject_reviews(subject, ddp_bridge_plan);
            return;
        }
        // No stored Bangumi link yet: automatically bridge via dandanplay /
        // Bangumi unless the user explicitly dismissed Bangumi on this target.
        if !self.metadata.network_enabled() {
            return;
        }
        let Ok(target) = self.account_media() else {
            return;
        };
        let Ok(Some(work_node)) = MediaId::parse(&self.state.opened)
            .ok()
            .map(|root| self.db.catalog_node(&root))
            .transpose()
            .map(Option::flatten)
        else {
            return;
        };
        let Some(work_ref) = work_node
            .reference
            .clone()
            .filter(|r| r.provider == Provider::Tmdb)
        else {
            return;
        };
        // Wait for a search summary's real season nodes before bridging so the
        // link lands on the selected season rather than the bare work stub.
        if work_node.kind == Kind::Tv && self.state.seasons.is_empty() && self.state.details_loading
        {
            return;
        }
        let existing_links = self.db.catalog_links(&target).unwrap_or_default();
        if existing_links
            .iter()
            .any(|l| l.manual && !l.confirmed && l.reference.provider == Provider::Bangumi)
            || self.reviews.attempted_bridge.contains(&target)
        {
            return;
        }
        let season_node = (target != work_node.id)
            .then(|| self.db.catalog_node(&target).ok().flatten())
            .flatten();
        let premiere_date = season_node
            .as_ref()
            .map(|s| s.date.clone())
            .filter(|d| !d.is_empty())
            .unwrap_or_else(|| work_node.date.clone());
        let season_number = season_node.as_ref().and_then(|s| s.season_number);
        let regular_seasons = self.state.seasons.iter().filter(|s| s.number > 0).count();
        let existing_ddp =
            self.existing_bridge_dandanplay(&target, &work_node.id, regular_seasons, season_number);
        if premiere_date.is_empty() && existing_ddp.is_none() {
            return;
        }
        self.reviews.attempted_bridge.insert(target.clone());
        self.reviews.in_flight_bridge = Some(target.clone());
        let titles = bridge_titles(&work_node, season_node.as_ref());
        self.spawn_bangumi_bridge(
            target,
            work_ref,
            titles,
            season_number,
            premiere_date,
            existing_ddp,
        );
    }
    fn show_reviews(&mut self, rows: &[Review]) {
        self.state.has_comments = !rows.is_empty();
        self.state.comments = rows
            .iter()
            .map(|r| anime::Review {
                id: r.id.clone(),
                author: r.author.clone(),
                avatar: MediaSource::new(erika_catalog::artwork::accelerate_bangumi_image(
                    &r.avatar,
                )),
                text: r.text.clone(),
                rating: r.rating,
                updated: r
                    .updated
                    .parse::<i64>()
                    .ok()
                    .filter(|v| *v > 0)
                    .map(|unix| {
                        let date = clock::date_of((unix + Clock::now().offset).div_euclid(86400));
                        format!("{:04}-{:02}-{:02}", date.year, date.month, date.day)
                    })
                    .unwrap_or_else(|| r.updated.get(..10).unwrap_or(&r.updated).into()),
            })
            .collect();
    }
    /// For single-season shows, fall back to the root work's dandanplay link
    /// recorded by file recognition. Multi-season shows never inherit the root
    /// link onto Season 1 because the root often carries whichever later season
    /// had a local file recognized.
    fn existing_bridge_dandanplay(
        &self,
        target: &MediaId,
        root: &MediaId,
        regular_seasons: usize,
        season_number: Option<u32>,
    ) -> Option<String> {
        reading_provider_subject(&self.db, target, Provider::Dandanplay)
            .or_else(|| {
                (regular_seasons <= 1 && season_number.unwrap_or(1) <= 1 && target != root)
                    .then(|| reading_provider_subject(&self.db, root, Provider::Dandanplay))
                    .flatten()
            })
            .map(|id| id.to_string())
    }
    fn dandanplay_bridge_plan(
        &mut self,
        _subject: i64,
    ) -> Option<(MediaId, erika_catalog::ProviderRef, Vec<String>, String)> {
        let target = self.account_media().ok()?;
        let work_node = MediaId::parse(&self.state.opened)
            .ok()
            .and_then(|root| self.db.catalog_node(&root).ok().flatten())?;
        let work_ref = work_node
            .reference
            .clone()
            .filter(|r| r.provider == Provider::Tmdb)?;
        if work_node.kind == Kind::Tv && self.state.seasons.is_empty() && self.state.details_loading
        {
            return None;
        }
        if self.reviews.attempted_dandanplay_bridge.contains(&target) {
            return None;
        }
        let existing_links = self.db.catalog_links(&target).unwrap_or_default();
        if existing_links
            .iter()
            .any(|l| l.manual && !l.confirmed && l.reference.provider == Provider::Dandanplay)
        {
            return None;
        }
        if sync::read_subject(&self.db, &target, Provider::Dandanplay)
            .ok()
            .flatten()
            .is_some()
        {
            return None;
        }
        let season_node = (target != work_node.id)
            .then(|| self.db.catalog_node(&target).ok().flatten())
            .flatten();
        let premiere_date = season_node
            .as_ref()
            .map(|s| s.date.clone())
            .filter(|d| !d.is_empty())
            .unwrap_or_else(|| work_node.date.clone());
        self.reviews
            .attempted_dandanplay_bridge
            .insert(target.clone());
        self.reviews.in_flight_dandanplay_bridge = Some(target.clone());
        let titles = bridge_titles(&work_node, season_node.as_ref());
        Some((target, work_ref, titles, premiere_date))
    }
    pub(super) fn take_reviews(&mut self, result: Finished) {
        if result.generation != self.reviews.generation || result.id != self.state.opened {
            return;
        }
        if let Some(target) = &result.target {
            if self.reviews.in_flight_bridge.as_ref() == Some(target) {
                self.reviews.in_flight_bridge = None;
            }
            if self.reviews.in_flight_dandanplay_bridge.as_ref() == Some(target) {
                self.reviews.in_flight_dandanplay_bridge = None;
            }
        }
        let mut bridged_saved = false;
        if let Some(target) = &result.target
            && self.account_media().ok().as_ref() == Some(target)
        {
            let existing = self.db.catalog_links(target).unwrap_or_default();
            let target_is_specific = self
                .db
                .catalog_node(target)
                .ok()
                .flatten()
                .is_some_and(|n| match n.kind {
                    Kind::Movie | Kind::Season => true,
                    Kind::Tv => {
                        self.db
                            .catalog_children(&n.id)
                            .unwrap_or_default()
                            .into_iter()
                            .filter(|c| {
                                c.kind == Kind::Season && c.season_number.is_some_and(|s| s > 0)
                            })
                            .count()
                            <= 1
                    }
                    _ => false,
                });
            let mut links = Vec::new();
            let mut refs = Vec::new();
            if let Some(bridge) = &result.bridged {
                refs.push(&bridge.bangumi);
                if let Some(ddp) = &bridge.dandanplay {
                    refs.push(ddp);
                }
            }
            if let Some(ddp) = &result.bridged_dandanplay {
                refs.push(ddp);
            }
            for reference in refs {
                let previous = existing.iter().find(|l| &l.reference == reference);
                if previous.is_some_and(|l| l.manual || l.confirmed) {
                    continue;
                }
                let exact_ok = target_is_specific
                    && reference.provider == Provider::Bangumi
                    && can_confirm_exact_link(&self.db, target, reference)
                    && !links.iter().any(|l: &ProviderLink| {
                        l.confirmed
                            && l.relation == Relation::Exact
                            && l.reference.provider == reference.provider
                            && l.reference.kind == reference.kind
                            && l.reference.scope == reference.scope
                    });
                links.push(ProviderLink {
                    media: target.clone(),
                    reference: reference.clone(),
                    relation: if exact_ok {
                        Relation::Exact
                    } else {
                        Relation::Related
                    },
                    coverage: Vec::new(),
                    evidence: if exact_ok {
                        AUTO_BRIDGE_EXACT_EVIDENCE.into()
                    } else {
                        AUTO_BRIDGE_EVIDENCE.into()
                    },
                    confirmed: exact_ok,
                    manual: false,
                    revision: previous.map_or(0, |l| l.revision),
                });
            }
            if !links.is_empty() && self.db.catalog_apply(&[], &links, &[], &[]).is_ok() {
                self.catalog_written = true;
                bridged_saved = true;
            }
            if let Some(bridge) = &result.bridged
                && !bridge.summary.trim().is_empty()
                && let Some(ddp) = &bridge.dandanplay
            {
                self.db.set_setting(
                    &format!("dandanplay.summary.{}", ddp.id),
                    Some(bridge.summary.trim()),
                );
                self.refresh_opened_summary();
            }
        }
        if bridged_saved {
            self.show_account_marks();
            self.sync_opened_refresh();
            if self.state.review_open
                && self.state.can_review
                && !self.state.review_loading
                && self.state.review_text.is_empty()
            {
                self.state.review_error.clear();
                self.state.review_loading = true;
                if let Err(error) = self.sync_intent(Intent::ReadReview) {
                    self.state.review_loading = false;
                    self.state.review_error = error.message;
                }
            }
        }
        let Some(subject) = result.subject else {
            self.state.comments_loading = false;
            return;
        };
        if self.review_subject() != Some(subject) {
            return;
        }
        self.state.comments_loading = false;
        let mut setting_pairs: Vec<(String, Option<String>)> = Vec::with_capacity(6);
        match result.result {
            Ok(rows) => {
                if let Ok(text) = serde_json::to_string(&rows) {
                    setting_pairs.push((format!("bangumi.reviews.{subject}"), Some(text)));
                }
                self.show_reviews(&rows);
                self.state.comments_error.clear();
            }
            Err(e) => self.state.comments_error = e.message,
        }
        let mut has_subject_info = false;
        match result.subject_info {
            Ok(info) => {
                has_subject_info = true;
                if info.rating.is_finite() && (0.0..=10.0).contains(&info.rating) {
                    self.state.show.rating = info.rating;
                }
                collect_bangumi_subject_settings(subject, &info, &mut setting_pairs);
            }
            Err(error) if !error.message.is_empty() && self.state.comments_error.is_empty() => {
                self.state.comments_error = format!("评分读取失败：{}", error.message)
            }
            _ => {}
        }
        let changed_keys = self.db.set_settings_if_changed(&setting_pairs);
        if has_subject_info && !changed_keys.is_empty() {
            let rating_key = format!("bangumi.rating.{subject}");
            let summary_key = format!("bangumi.summary.{subject}");
            let title_ja_key = format!("bangumi.title_ja.{subject}");
            let title_cn_key = format!("bangumi.title_cn.{subject}");
            let cover_key = format!("bangumi.cover.{subject}");
            let rating_changed = changed_keys.iter().any(|k| k == &rating_key);
            let summary_changed = changed_keys.iter().any(|k| k == &summary_key);
            let meta_changed = changed_keys
                .iter()
                .any(|k| k == &title_ja_key || k == &title_cn_key || k == &cover_key);
            if rating_changed || summary_changed {
                self.invalidate_detail_cache();
            }
            if summary_changed && !meta_changed {
                self.refresh_opened_summary();
            }
            if meta_changed {
                self.catalog_written = true;
                self.show_opened();
                if let Ok(work_id) = MediaId::parse(&self.state.opened) {
                    self.defer_or_refresh_calendar_for_work(&work_id);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erika_catalog::{ProviderLink, ProviderRef, tmdb};
    fn engine() -> AnimeEngine {
        let mut engine = crate::tests::engine();
        let movie = tmdb::parse_work(Kind::Movie, 7, &serde_json::json!({"id":7,"title":"Movie"}))
            .unwrap()
            .node;
        engine.db.catalog_save_nodes(&[movie.clone()]).unwrap();
        engine.state.opened = movie.id.0.clone();
        engine
            .db
            .catalog_link(&ProviderLink {
                media: movie.id,
                reference: ProviderRef {
                    provider: Provider::Bangumi,
                    scope: String::new(),
                    kind: Kind::Subject,
                    id: "123".into(),
                },
                relation: Relation::Exact,
                coverage: Vec::new(),
                evidence: "test".into(),
                confirmed: true,
                manual: true,
                revision: 0,
            })
            .unwrap();
        engine
    }
    fn row() -> Vec<Review> {
        vec![Review {
            id: "1".into(),
            author: "读者".into(),
            avatar: String::new(),
            text: "评论".into(),
            rating: 8,
            updated: "2026-10-24".into(),
        }]
    }
    fn done(e: &AnimeEngine) -> Finished {
        Finished {
            generation: e.reviews.generation,
            id: e.state.opened.clone(),
            target: None,
            bridged: None,
            bridged_dandanplay: None,
            subject: Some(123),
            result: Ok(row()),
            subject_info: Ok(erika_dandanplay::bangumi::Subject {
                rating: 8.5,
                ..Default::default()
            }),
        }
    }
    #[test]
    fn empty_success_and_failure_never_substitute_other_review_providers() {
        let mut e = engine();
        e.show_reviews(&row());
        let mut result = done(&e);
        result.result = Err(erika_dandanplay::Error {
            message: "offline".into(),
            sign_in: false,
        });
        e.take_reviews(result);
        assert_eq!(e.state.comments[0].text, "评论");
        assert!(!e.state.comments_loading);
        let mut result = done(&e);
        result.result = Ok(Vec::new());
        e.take_reviews(result);
        assert!(e.state.comments.is_empty());
    }
    #[test]
    fn public_rating_is_bangumi_only_and_never_the_users_score() {
        let mut e = engine();
        assert!(!e.accounts.signed_in());
        e.show_opened();
        e.take_reviews(done(&e));
        assert_eq!(e.state.show.rating, 8.5);
        assert_eq!(e.state.my_score, Score::Unrated);
        e.show_opened();
        assert_eq!(e.state.show.rating, 8.5);
        let mut invalid = done(&e);
        invalid.subject_info = Ok(erika_dandanplay::bangumi::Subject {
            rating: f64::NAN,
            ..Default::default()
        });
        e.take_reviews(invalid);
        assert_eq!(e.state.show.rating, 8.5);
        let mut link =
            e.db.catalog_links(&MediaId(e.state.opened.clone()))
                .unwrap()
                .remove(0);
        link.confirmed = false;
        e.db.catalog_link(&link).unwrap();
        e.show_opened();
        assert_eq!(e.state.show.rating, 0.0);
    }

    #[test]
    fn changed_account_selection_or_mapping_invalidates_old_reviews() {
        let mut e = engine();
        let old = done(&e);
        e.reviews.cancel();
        e.take_reviews(old);
        assert!(e.state.comments.is_empty());
        let old = done(&e);
        e.state.opened = MediaId::new().0;
        e.take_reviews(old);
        assert!(e.state.comments.is_empty());
        let mut e = engine();
        let old = done(&e);
        let mut link =
            e.db.catalog_links(&MediaId(e.state.opened.clone()))
                .unwrap()
                .remove(0);
        link.confirmed = false;
        e.db.catalog_link(&link).unwrap();
        e.take_reviews(old);
        assert!(e.state.comments.is_empty());
    }

    #[test]
    fn multi_season_season1_does_not_inherit_root_dandanplay_link() {
        let e = crate::tests::engine();
        let multi = tmdb::parse_work(
            Kind::Tv,
            99,
            &serde_json::json!({
                "id": 99,
                "name": "Re:Zero",
                "seasons": [
                    {"id": 991, "season_number": 1, "name": "第 1 季"},
                    {"id": 992, "season_number": 2, "name": "第 2 季"}
                ]
            }),
        )
        .unwrap();
        let s1 = tmdb::parse_season(
            &multi,
            1,
            &serde_json::json!({
                "id": 991,
                "season_number": 1,
                "name": "第 1 季",
                "episodes": [{"id": 99101, "season_number": 1, "episode_number": 1, "name": "E1"}]
            }),
        )
        .unwrap();
        let s2 = tmdb::parse_season(
            &multi,
            2,
            &serde_json::json!({
                "id": 992,
                "season_number": 2,
                "name": "第 2 季",
                "episodes": [{"id": 99201, "season_number": 2, "episode_number": 1, "name": "E1"}]
            }),
        )
        .unwrap();
        let mut nodes = vec![multi.node.clone(), s1.node.clone(), s2.node.clone()];
        nodes.extend(s1.episodes.clone());
        nodes.extend(s2.episodes.clone());
        e.db.catalog_save_nodes(&nodes).unwrap();
        e.db.catalog_link(&ProviderLink {
            media: multi.node.id.clone(),
            reference: ProviderRef {
                provider: Provider::Dandanplay,
                scope: String::new(),
                kind: Kind::Subject,
                id: "19242".into(),
            },
            relation: Relation::Related,
            coverage: Vec::new(),
            evidence: "file recognition".into(),
            confirmed: false,
            manual: false,
            revision: 0,
        })
        .unwrap();

        // Multi-season show: Season 1 must NOT inherit the root work's dandanplay link.
        assert_eq!(
            e.existing_bridge_dandanplay(&s1.node.id, &multi.node.id, 2, Some(1)),
            None
        );
        // Single-season show: Season 1 still inherits the root work's dandanplay link.
        assert_eq!(
            e.existing_bridge_dandanplay(&s1.node.id, &multi.node.id, 1, Some(1)),
            Some("19242".into())
        );
    }

    #[test]
    fn metadata_refresh_does_not_cancel_inflight_auto_bridge() {
        use erika_anime_protocol::anime::Commands;
        let mut e = crate::tests::engine();
        let (work, _special, regular) = crate::tests::series(&e, 2);
        e.open(work.node.id.0.clone()).unwrap();
        assert_eq!(e.state.selected_season, regular.node.id.0);

        // Simulate an auto-bridge already in flight for Season 1.
        e.reviews.attempted_bridge.insert(regular.node.id.clone());
        e.reviews.in_flight_bridge = Some(regular.node.id.clone());
        e.state.comments_loading = true;
        let gen_before = e.reviews.generation;

        // A concurrent TMDB metadata refresh calls load_reviews(): must NOT cancel.
        e.load_reviews();
        assert_eq!(e.reviews.generation, gen_before);
        assert_eq!(e.reviews.in_flight_bridge.as_ref(), Some(&regular.node.id));
        assert!(e.state.comments_loading);

        // Truly navigating away cancels it and clears attempted_bridge so returning retries.
        e.reviews.cancel();
        assert_ne!(e.reviews.generation, gen_before);
        assert!(e.reviews.in_flight_bridge.is_none());
        assert!(!e.reviews.attempted_bridge.contains(&regular.node.id));
    }

    #[test]
    fn bridge_titles_prioritize_specific_season_title_and_skip_generic_names() {
        let work = tmdb::parse_work(
            Kind::Tv,
            46195,
            &serde_json::json!({
                "id": 46195,
                "name": "物语系列",
                "original_name": "物語シリーズ",
                "seasons": [
                    {"id": 1, "season_number": 1, "name": "化物语"},
                    {"id": 2, "season_number": 2, "name": "第 2 季"}
                ]
            }),
        )
        .unwrap();
        assert_eq!(
            bridge_titles(&work.node, Some(&work.seasons[0])),
            vec!["化物语", "物語シリーズ", "物语系列"]
        );
        assert_eq!(
            bridge_titles(&work.node, Some(&work.seasons[1])),
            vec!["物語シリーズ", "物语系列"]
        );
        for generic in [
            "第 1 季",
            "第一季",
            "第2期",
            "Season 2",
            "S01",
            "Specials",
            "特别篇",
            "OVA",
        ] {
            assert!(
                is_generic_season_title(generic),
                "expected generic: {generic}"
            );
        }
        for specific in ["化物语", "伪物语", "游郭篇", "第08MS小队"] {
            assert!(
                !is_generic_season_title(specific),
                "expected specific: {specific}"
            );
        }
    }

    #[test]
    fn auto_bridge_confirms_exact_bangumi_unless_conflicting_or_revoked() {
        use erika_anime_protocol::anime::Commands;
        let mut e = crate::tests::engine();
        let (work, special, regular) = crate::tests::series(&e, 2);
        e.open(work.node.id.0.clone()).unwrap();
        let bgm_ref = ProviderRef {
            provider: Provider::Bangumi,
            scope: String::new(),
            kind: Kind::Subject,
            id: "1671".into(),
        };
        let ddp_ref = ProviderRef {
            provider: Provider::Dandanplay,
            scope: String::new(),
            kind: Kind::Subject,
            id: "555".into(),
        };
        e.take_reviews(Finished {
            generation: e.reviews.generation,
            id: e.state.opened.clone(),
            target: Some(regular.node.id.clone()),
            bridged: Some(erika_dandanplay::catalog::Bridge {
                bangumi: bgm_ref.clone(),
                dandanplay: Some(ddp_ref),
                summary: String::new(),
            }),
            bridged_dandanplay: None,
            subject: Some(1671),
            result: Ok(Vec::new()),
            subject_info: Ok(erika_dandanplay::bangumi::Subject::default()),
        });
        let bgm_link = sync::subject(&e.db, &regular.node.id, Provider::Bangumi)
            .unwrap()
            .unwrap();
        assert_eq!(bgm_link.reference, bgm_ref);
        assert!(bgm_link.confirmed && !bgm_link.manual && bgm_link.relation == Relation::Exact);
        // Dandanplay remains an unconfirmed candidate.
        assert_eq!(
            sync::subject(&e.db, &regular.node.id, Provider::Dandanplay),
            Ok(None)
        );

        // If another season tries to auto-bridge to the same Bangumi subject,
        // conflict detection downgrades it to unconfirmed Related instead of stealing Exact.
        e.select_season(special.node.id.0.clone()).unwrap();
        e.take_reviews(Finished {
            generation: e.reviews.generation,
            id: e.state.opened.clone(),
            target: Some(special.node.id.clone()),
            bridged: Some(erika_dandanplay::catalog::Bridge {
                bangumi: bgm_ref.clone(),
                dandanplay: None,
                summary: String::new(),
            }),
            bridged_dandanplay: None,
            subject: Some(1671),
            result: Ok(Vec::new()),
            subject_info: Ok(erika_dandanplay::bangumi::Subject::default()),
        });
        assert_eq!(
            sync::subject(&e.db, &special.node.id, Provider::Bangumi),
            Ok(None)
        );
        let special_links = e.db.catalog_links(&special.node.id).unwrap();
        assert_eq!(special_links.len(), 1);
        assert!(!special_links[0].confirmed && special_links[0].relation == Relation::Related);
    }

    #[test]
    fn single_season_root_bangumi_link_promotes_to_s01_unless_revoked() {
        use erika_anime_protocol::anime::Commands;
        let mut e = crate::tests::engine();
        let (work, _special, regular) = crate::tests::series(&e, 2);
        e.db.catalog_link(&ProviderLink {
            media: work.node.id.clone(),
            reference: ProviderRef {
                provider: Provider::Bangumi,
                scope: String::new(),
                kind: Kind::Subject,
                id: "6001".into(),
            },
            relation: Relation::Related,
            coverage: Vec::new(),
            evidence: "file recognition".into(),
            confirmed: false,
            manual: false,
            revision: 0,
        })
        .unwrap();
        e.open(work.node.id.0.clone()).unwrap();
        let promoted = sync::subject(&e.db, &regular.node.id, Provider::Bangumi)
            .unwrap()
            .unwrap();
        assert_eq!(promoted.reference.id, "6001");
        assert!(promoted.confirmed && !promoted.manual && promoted.relation == Relation::Exact);

        // Once manually revoked on S01, reopening must NOT promote it again.
        let mut revoked = promoted;
        revoked.confirmed = false;
        revoked.manual = true;
        e.db.catalog_link(&revoked).unwrap();
        e.load_reviews();
        assert_eq!(
            sync::subject(&e.db, &regular.node.id, Provider::Bangumi),
            Ok(None)
        );
    }

    #[test]
    fn unchanged_reviews_skip_catalog_write_and_preserve_calendar_projection() {
        use erika_anime_protocol::anime::Commands;

        let mut engine = crate::tests::engine();
        let (work, _, regular) = crate::tests::series(&engine, 2);
        engine
            .db
            .catalog_link(&ProviderLink {
                media: regular.node.id.clone(),
                reference: ProviderRef {
                    provider: Provider::Bangumi,
                    scope: String::new(),
                    kind: Kind::Subject,
                    id: "555605".into(),
                },
                relation: Relation::Exact,
                coverage: Vec::new(),
                evidence: "test".into(),
                confirmed: true,
                manual: true,
                revision: 0,
            })
            .unwrap();
        engine.open(work.node.id.0.clone()).unwrap();
        engine.calendar_projection = Some(std::collections::HashMap::from([(
            "source:999".to_string(),
            ("sentinel".to_string(), "Keep".to_string(), String::new()),
        )]));

        let review_rows = vec![Review {
            id: "1".into(),
            author: "读者".into(),
            avatar: String::new(),
            text: "很好看".into(),
            rating: 9,
            updated: "2026-10-24".into(),
        }];
        let subject_info = erika_dandanplay::bangumi::Subject {
            id: 555605,
            name: "テスト".into(),
            name_cn: "测试番剧".into(),
            image_url: "https://lain.bgm.tv/pic/cover/l/test.jpg".into(),
            rating: 8.4,
            summary: "Bangumi 中文简介".into(),
            ..Default::default()
        };

        let make_done = |review_gen: u64, opened: &str| Finished {
            generation: review_gen,
            id: opened.to_string(),
            target: None,
            bridged: None,
            bridged_dandanplay: None,
            subject: Some(555605),
            result: Ok(review_rows.clone()),
            subject_info: Ok(subject_info.clone()),
        };

        // First arrival writes settings and marks catalog_written because title/cover
        // are new, while preserving unrelated entries in `calendar_projection`.
        engine.catalog_written = false;
        engine.take_reviews(make_done(engine.reviews.generation, &engine.state.opened));
        assert!(engine.catalog_written);
        assert!(
            engine
                .calendar_projection
                .as_ref()
                .unwrap()
                .contains_key("source:999")
        );
        assert_eq!(engine.state.show.rating, 8.4);

        // Second identical arrival must be a no-op for `catalog_written`,
        // `detail_cache_version`, and `calendar_projection`.
        engine.catalog_written = false;
        let cache_ver_before = engine.detail_cache_version;
        engine.take_reviews(make_done(engine.reviews.generation, &engine.state.opened));
        assert!(!engine.catalog_written);
        assert_eq!(engine.detail_cache_version, cache_ver_before);
        assert!(
            engine
                .calendar_projection
                .as_ref()
                .unwrap()
                .contains_key("source:999")
        );
    }
}
