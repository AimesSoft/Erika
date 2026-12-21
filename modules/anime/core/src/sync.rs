//! Account operations use canonical media and explicit, versioned mappings.
//! Read and write are separate phases: the engine revalidates the captured
//! identity, account and local intent between them. Remote replies never replace
//! a newer local choice. Episode delivery lives in the durable watch outbox.
mod match_episodes;
mod network;
mod subject;
#[cfg(test)]
mod tests;
mod watch;

use crate::{AnimeEngine, Done, content, marks::Level};
use bern::CommandError;
use erika_anime_protocol::anime::{Score, SyncTargets};
use erika_catalog::{Kind, MediaId, MediaNode, Provider, ProviderLink, Relation};
use erika_dandanplay::{auth::Session, bangumi::site};
use erika_store::{
    Db,
    account_sync::{AccountClaim, Delivery, SubjectSync},
    catalog::{MarkEdit, MediaMark, WatchSync},
};
use std::collections::{HashMap, HashSet, VecDeque};

pub(crate) const REVIEW_LIMIT: usize = 200;
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Intent {
    Read,
    ReadReview,
    Status(Level),
    Rate(i64),
    Review(String),
    Watch(WatchSync),
    Subject(SubjectSync),
}
impl Intent {
    fn field(&self) -> u8 {
        match self {
            Self::Read => 0,
            Self::ReadReview => 1,
            Self::Status(_) => 2,
            Self::Rate(_) => 3,
            Self::Review(_) => 4,
            Self::Watch(_) => 5,
            Self::Subject(_) => 6,
        }
    }
    fn writes(&self) -> bool {
        !matches!(self, Self::Read | Self::ReadReview)
    }
    fn delivery(&self) -> Option<Delivery> {
        match self {
            Self::Watch(task) => Some(Delivery::Watch(task.clone())),
            Self::Subject(task) => Some(Delivery::Subject(task.clone())),
            _ => None,
        }
    }
    fn only_bangumi(&self) -> bool {
        matches!(self, Self::Rate(_) | Self::Review(_) | Self::ReadReview)
    }
}
#[derive(Clone)]
struct Job {
    id: u64,
    media: MediaId,
    session: Session,
    subject: ProviderLink,
    intent: Intent,
    view: u64,
    review: u64,
    session_id: Option<String>,
    claim: Option<AccountClaim>,
    mark: Option<MediaMark>,
    /// Exact episode links and local revisions at the start of this read.
    episodes: Vec<(ProviderLink, Option<erika_catalog::Watched>)>,
    /// Set only on freshly preloaded `Intent::Read` jobs from `load_opened_async`
    /// so `pump_accounts` can skip redundant `read_link_current` SQLite checks
    /// when `detail_cache_version` has not changed; cleared before dispatch.
    prevalidated_version: Option<u64>,
}
impl Job {
    fn key(&self) -> (MediaId, Provider, u8) {
        (
            self.media.clone(),
            self.subject.reference.provider,
            self.intent.field(),
        )
    }
}
#[derive(Clone, Debug)]
enum Remote {
    Dandanplay(erika_dandanplay::catalog::Details),
    Bangumi(site::Collection),
}
impl Remote {
    fn level(&self) -> Option<Level> {
        match self {
            Self::Bangumi(c) => c.interest.map(Level::of_interest),
            Self::Dandanplay(d) => match d.favorite_status.as_deref() {
                Some("finished") => Some(Level::Watched),
                Some("abandoned") => Some(Level::Dropped),
                Some("favorited") => Some(Level::Want),
                _ => None,
            },
        }
    }
    fn rating(&self) -> i64 {
        match self {
            Self::Bangumi(c) => c.rating,
            _ => 0,
        }
    }
    fn watched(&self, target: &erika_catalog::ProviderRef) -> Option<bool> {
        match (self, target.provider, target.kind) {
            (Self::Bangumi(c), Provider::Bangumi, Kind::Subject) => {
                Some(c.interest == Some(site::Interest::Collect))
            }
            (Self::Bangumi(c), Provider::Bangumi, Kind::Episode) => {
                let mut matches = c.episodes.iter().filter(|e| e.id.to_string() == target.id);
                let value = matches.next()?.watched;
                matches.next().is_none().then_some(value)
            }
            (Self::Dandanplay(d), Provider::Dandanplay, Kind::Episode) => {
                let mut matches = d
                    .episodes
                    .iter()
                    .filter(|e| e.episode_id.to_string() == target.id);
                let value = matches
                    .next()?
                    .last_watched
                    .as_ref()
                    .is_some_and(|s| !s.trim().is_empty());
                matches.next().is_none().then_some(value)
            }
            _ => None,
        }
    }
    fn satisfies(&self, intent: &Intent) -> bool {
        match intent {
            Intent::Read | Intent::ReadReview => true,
            Intent::Status(level) => match self {
                Self::Bangumi(c) => c.interest == Some(level.interest()),
                Self::Dandanplay(d) => {
                    d.favorite_status.as_deref() == Some(network::follow(*level))
                }
            },
            Intent::Rate(points) => matches!(self, Self::Bangumi(c) if c.rating == *points),
            Intent::Review(text) => {
                matches!(self, Self::Bangumi(c) if c.comment.trim() == text.trim())
            }
            Intent::Watch(w) => self.watched(&w.target) == Some(w.watched),
            Intent::Subject(task) => {
                let mark = &task.mark;
                let status = mark.status.as_deref().and_then(Level::parse);
                match self {
                    Self::Bangumi(c) => {
                        status.is_none_or(|s| c.interest == Some(s.interest()))
                            && mark.rating.is_none_or(|n| c.rating == n)
                            && mark
                                .review
                                .as_ref()
                                .is_none_or(|s| c.comment.trim() == s.trim())
                    }
                    Self::Dandanplay(d) => status
                        .is_some_and(|s| d.favorite_status.as_deref() == Some(network::follow(s))),
                }
            }
        }
    }
}
pub(crate) struct Synced {
    pub(crate) id: u64,
    written: bool,
    result: Result<Remote, String>,
}
struct Observation {
    job: Job,
    remote: Remote,
}
pub(crate) struct ObservedSnapshot {
    pub scope: MediaId,
    pub provider: Provider,
    pub media: MediaId,
    pub subject: ProviderLink,
    pub intent: Intent,
    remote: Remote,
    pub recovering: bool,
}
pub(crate) struct OpenedAccountData {
    pub media: MediaId,
    pub local_mark: Option<MediaMark>,
    pub rating: f64,
    pub observed_level: Option<Level>,
    pub observed_rating: Option<i64>,
    pub bangumi_subject: Result<Option<ProviderLink>, String>,
    pub dandanplay_subject: Result<Option<ProviderLink>, String>,
}
pub(crate) struct OpenedSyncTarget {
    pub media: MediaId,
    pub local_mark: Result<Option<MediaMark>, String>,
    pub subjects: Vec<(
        Provider,
        Result<
            Option<(
                ProviderLink,
                Vec<(ProviderLink, Option<erika_catalog::Watched>)>,
            )>,
            String,
        >,
    )>,
}
pub(crate) struct OpenedSyncData {
    pub targets: Vec<OpenedSyncTarget>,
}
#[derive(Default)]
pub(crate) struct Syncs {
    running: Option<Job>,
    waiting: VecDeque<Job>,
    next: u64,
    versions: HashMap<(MediaId, Provider, u8), u64>,
    observed: HashMap<(MediaId, Provider), Observation>,
    observed_generation: u64,
    pub opened: Option<MediaId>,
    pub(crate) opened_targets: Vec<MediaId>,
    pub(crate) view: u64,
    pub(crate) review: u64,
    watch_attempted: HashSet<(String, u64)>,
    subject_attempted: HashSet<(String, u64)>,
    watch_timer: bool,
    #[cfg(test)]
    sessions: [Option<Session>; 2],
    #[cfg(test)]
    dispatched: Vec<(Job, Option<Remote>)>,
}
impl Syncs {
    pub fn change_view(&mut self, state: &mut erika_anime_protocol::anime::State) {
        state.view_generation = MediaId::new().0;
        self.view += 1;
        self.review += 1;
        self.opened = None;
        self.opened_targets.clear();
    }
    pub fn change_review(&mut self) {
        self.review += 1;
    }
    pub fn busy(&self, media: &MediaId) -> bool {
        self.running.as_ref().is_some_and(|j| &j.media == media)
            || self.waiting.iter().any(|j| &j.media == media)
    }
    pub(crate) fn running_session_for(&self, id: u64) -> Option<String> {
        self.running
            .as_ref()
            .filter(|j| j.id == id)
            .and_then(|j| j.session_id.clone())
    }
    pub(crate) fn has_observed(&self) -> bool {
        !self.observed.is_empty()
    }
    pub(crate) fn observed_generation(&self) -> u64 {
        self.observed_generation
    }
    fn record_observed(&mut self, key: (MediaId, Provider), obs: Observation) {
        self.observed.insert(key, obs);
        self.observed_generation = self.observed_generation.wrapping_add(1);
    }
    fn clear_observed(&mut self) {
        if !self.observed.is_empty() {
            self.observed.clear();
            self.observed_generation = self.observed_generation.wrapping_add(1);
        }
    }
}

/// A season never silently falls back to the series' account subject. A series
/// subject may cover several seasons, which is not permission to rate one of them.
pub(super) fn subject(
    db: &Db,
    media: &MediaId,
    provider: Provider,
) -> Result<Option<ProviderLink>, String> {
    let links = db.catalog_links(media).map_err(|e| e.message)?;
    let candidates: Vec<_> = links
        .into_iter()
        .filter(|l| {
            l.confirmed
                && l.relation == Relation::Exact
                && l.reference.provider == provider
                && l.reference.kind == Kind::Subject
                && l.reference.scope.is_empty()
        })
        .collect();
    if candidates.len() > 1 {
        return Err("关联了多个账户条目，请先确认对应关系".into());
    }
    let link = candidates.into_iter().next();
    if link.as_ref().is_some_and(|l| !link_current(db, l)) {
        return Err("账号条目对应多个媒体，请先确认对应关系".into());
    }
    Ok(link)
}
fn link_current(db: &Db, link: &ProviderLink) -> bool {
    db.catalog_links(&link.media).is_ok_and(|links| {
        let candidates: Vec<_> = links
            .iter()
            .filter(|l| {
                l.confirmed
                    && l.relation == Relation::Exact
                    && l.reference.provider == link.reference.provider
                    && l.reference.kind == link.reference.kind
                    && l.reference.scope == link.reference.scope
            })
            .collect();
        candidates.as_slice() == [link]
    }) && db
        .catalog_by_ref(&link.reference)
        .is_ok_and(|nodes| nodes.len() == 1 && nodes[0].id == link.media)
}

fn read_subject_direct(
    db: &Db,
    media: &MediaId,
    provider: Provider,
) -> Result<Option<ProviderLink>, String> {
    if let Some(link) = subject(db, media, provider)? {
        return Ok(Some(link));
    }
    let links = db.catalog_links(media).map_err(|e| e.message)?;
    // Respect an explicit user revocation/dismissal on this media.
    if links.iter().any(|l| {
        l.manual
            && !l.confirmed
            && l.reference.provider == provider
            && l.reference.kind == Kind::Subject
            && l.reference.scope.is_empty()
    }) {
        return Ok(None);
    }
    let mut candidates: Vec<ProviderLink> = links
        .into_iter()
        .filter(|l| {
            !l.confirmed
                && !l.manual
                && l.reference.provider == provider
                && l.reference.kind == Kind::Subject
                && l.reference.scope.is_empty()
        })
        .collect();
    candidates.sort_by(|a, b| a.reference.id.cmp(&b.reference.id));
    candidates.dedup_by(|a, b| a.reference.id == b.reference.id);
    Ok((candidates.len() == 1).then(|| candidates.pop().unwrap()))
}

/// Read-only subject lookup for viewing remote watched progress. Prefers a
/// confirmed exact subject link, then falls back to a unique unconfirmed
/// automatic link on this media (or on the root work for single-season shows).
/// Writes never use this helper.
pub(super) fn read_subject(
    db: &Db,
    media: &MediaId,
    provider: Provider,
) -> Result<Option<ProviderLink>, String> {
    if let Some(link) = read_subject_direct(db, media, provider)? {
        return Ok(Some(link));
    }
    let links = db.catalog_links(media).map_err(|e| e.message)?;
    if links.iter().any(|l| {
        l.manual
            && !l.confirmed
            && l.reference.provider == provider
            && l.reference.kind == Kind::Subject
            && l.reference.scope.is_empty()
    }) {
        return Ok(None);
    }
    let Ok(Some(node)) = db.catalog_node(media) else {
        return Ok(None);
    };
    if node.kind == Kind::Season && node.season_number.is_some_and(|n| n > 0) && node.root != *media
    {
        let regular_seasons = db
            .catalog_children(&node.root)
            .unwrap_or_default()
            .into_iter()
            .filter(|n| n.kind == Kind::Season && n.season_number.is_some_and(|s| s > 0))
            .count();
        if regular_seasons <= 1 {
            return read_subject_direct(db, &node.root, provider);
        }
    }
    Ok(None)
}

fn read_link_current(db: &Db, media: &MediaId, link: &ProviderLink) -> bool {
    if link.confirmed && link.relation == Relation::Exact {
        link_current(db, link)
    } else {
        read_subject(db, media, link.reference.provider)
            .ok()
            .flatten()
            .as_ref()
            == Some(link)
    }
}

fn snapshot_current_on_db(db: &Db, snap: &ObservedSnapshot) -> bool {
    (snap.recovering
        || if matches!(snap.intent, Intent::Read) {
            read_link_current(db, &snap.media, &snap.subject)
        } else {
            link_current(db, &snap.subject)
        })
        && match &snap.intent {
            Intent::Status(level) => db.catalog_marks(&snap.media).is_ok_and(|marks| {
                marks
                    .iter()
                    .any(|m| m.reference.is_none() && m.status.as_deref() == Some(level.key()))
            }),
            Intent::Rate(points) => db.catalog_marks(&snap.media).is_ok_and(|marks| {
                marks
                    .iter()
                    .any(|m| m.reference.is_none() && m.rating == Some(*points))
            }),
            _ => true,
        }
}

pub(crate) fn remote_watched_on_db(
    db: &Db,
    root: &MediaNode,
    season_children: &[MediaNode],
    season: &str,
    merged: bool,
    observed: &[ObservedSnapshot],
) -> HashSet<MediaId> {
    if observed.is_empty() {
        return HashSet::new();
    }
    let mut scopes = Vec::new();
    if merged {
        let mut seasons: Vec<_> = season_children
            .iter()
            .filter(|n| n.kind == Kind::Season && n.season_number.is_some_and(|s| s > 0))
            .collect();
        seasons.sort_by_key(|n| n.season_number);
        scopes.extend(seasons.into_iter().map(|n| n.id.clone()));
        if scopes.is_empty() {
            scopes.push(root.id.clone());
        }
    } else if !season.is_empty() {
        scopes.push(MediaId(season.to_string()));
    } else {
        scopes.push(root.id.clone());
    }

    let mut watched = HashSet::new();
    for scope in scopes {
        for provider in [Provider::Bangumi, Provider::Dandanplay] {
            let Some(snap) = observed
                .iter()
                .find(|s| s.scope == scope && s.provider == provider)
            else {
                continue;
            };
            if !snapshot_current_on_db(db, snap) {
                continue;
            }
            watched.extend(match_episodes::watched_in_scope(
                db,
                &scope,
                &snap.subject,
                &snap.remote,
            ));
        }
    }
    watched
}

pub(crate) fn preload_opened_sync(
    db: &Db,
    season_children: &[MediaNode],
    account_media: &MediaId,
    account_local_mark: Option<MediaMark>,
    account_rating: f64,
    merge_seasons: bool,
    accounts: crate::catalog::Accounts,
    observed: &[ObservedSnapshot],
) -> (OpenedAccountData, OpenedSyncData) {
    let mut observed_level = None;
    let mut observed_rating = None;
    for provider in [Provider::Bangumi, Provider::Dandanplay] {
        let Some(snap) = observed
            .iter()
            .find(|s| s.scope == *account_media && s.provider == provider)
        else {
            continue;
        };
        if snap.subject.confirmed
            && snap.subject.relation == Relation::Exact
            && snapshot_current_on_db(db, snap)
        {
            if observed_level.is_none() {
                observed_level = snap.remote.level();
            }
            if observed_rating.is_none() {
                let r = snap.remote.rating();
                if r > 0 {
                    observed_rating = Some(r);
                }
            }
        }
    }

    let bangumi_subject = if accounts.bangumi {
        subject(db, account_media, Provider::Bangumi)
    } else {
        Ok(None)
    };
    let dandanplay_subject = if accounts.dandanplay {
        subject(db, account_media, Provider::Dandanplay)
    } else {
        Ok(None)
    };

    let account = OpenedAccountData {
        media: account_media.clone(),
        local_mark: account_local_mark.clone(),
        rating: account_rating,
        observed_level,
        observed_rating,
        bangumi_subject,
        dandanplay_subject,
    };

    let read_targets: Vec<MediaId> = if merge_seasons {
        let mut seasons: Vec<_> = season_children
            .iter()
            .filter(|n| n.kind == Kind::Season && n.season_number.is_some_and(|s| s > 0))
            .collect();
        seasons.sort_by_key(|n| n.season_number);
        if !seasons.is_empty() {
            seasons.into_iter().map(|n| n.id.clone()).collect()
        } else {
            vec![account_media.clone()]
        }
    } else {
        vec![account_media.clone()]
    };

    let mut targets = Vec::with_capacity(read_targets.len());
    for media in read_targets {
        let local_mark = if media == *account_media {
            Ok(account_local_mark.clone())
        } else if accounts.signed_in() {
            db.catalog_marks(&media)
                .map(|marks| marks.into_iter().find(|m| m.reference.is_none()))
                .map_err(|e| e.message)
        } else {
            Ok(None)
        };
        let mut subjects = Vec::new();
        for provider in [Provider::Bangumi, Provider::Dandanplay] {
            let signed_in = match provider {
                Provider::Bangumi => accounts.bangumi,
                Provider::Dandanplay => accounts.dandanplay,
                _ => false,
            };
            if !signed_in {
                continue;
            }
            let entry = match read_subject(db, &media, provider) {
                Ok(Some(link)) => {
                    let episodes = if link.confirmed && link.relation == Relation::Exact {
                        watch::exact_episode_links_on_db(db, &media, provider)
                    } else {
                        Vec::new()
                    };
                    Ok(Some((link, episodes)))
                }
                Ok(None) => Ok(None),
                Err(error) => Err(error),
            };
            subjects.push((provider, entry));
        }
        targets.push(OpenedSyncTarget {
            media,
            local_mark,
            subjects,
        });
    }

    (account, OpenedSyncData { targets })
}

impl AnimeEngine {
    pub(super) fn account_media(&self) -> Result<MediaId, CommandError> {
        let id = if self.state.selected_season.is_empty() {
            &self.state.opened
        } else {
            &self.state.selected_season
        };
        let id =
            MediaId::parse(id).map_err(|_| CommandError::new("unknown_show", "请先打开作品"))?;
        self.db
            .catalog_node(&id)
            .map_err(content::command)?
            .map(|n| n.id)
            .ok_or_else(|| CommandError::new("unknown_show", "作品已不存在"))
    }
    fn account_session(&self, provider: Provider) -> Option<Session> {
        let index = match provider {
            Provider::Dandanplay if self.accounts.dandanplay => 0,
            Provider::Bangumi if self.accounts.bangumi => 1,
            _ => return None,
        };
        #[cfg(test)]
        {
            self.syncs.sessions[index]
                .clone()
                .filter(Session::is_current)
        }
        #[cfg(not(test))]
        {
            if index == 0 {
                erika_dandanplay::account_session()
            } else {
                site::account_session()
            }
        }
    }
    fn subject_targets(
        &self,
        media: &MediaId,
        intent: &Intent,
    ) -> Result<Vec<(Session, ProviderLink)>, String> {
        let mut targets = Vec::new();
        for provider in [Provider::Bangumi, Provider::Dandanplay] {
            if intent.only_bangumi() && provider != Provider::Bangumi {
                continue;
            }
            if let Some(session) = self.account_session(provider)
                && let Some(link) = subject(&self.db, media, provider)?
            {
                targets.push((session, link));
            }
        }
        Ok(targets)
    }
    fn read_subject_targets(
        &self,
        media: &MediaId,
    ) -> Result<Vec<(Session, ProviderLink)>, String> {
        let mut targets = Vec::new();
        for provider in [Provider::Bangumi, Provider::Dandanplay] {
            if let Some(session) = self.account_session(provider)
                && let Some(link) = read_subject(&self.db, media, provider)?
            {
                targets.push((session, link));
            }
        }
        Ok(targets)
    }
    pub(crate) fn targets(&self, media: &MediaId) -> SyncTargets {
        let targets = self
            .subject_targets(media, &Intent::Read)
            .unwrap_or_default();
        let has = |p| targets.iter().any(|(_, l)| l.reference.provider == p);
        match (has(Provider::Dandanplay), has(Provider::Bangumi)) {
            (true, true) => SyncTargets::Both,
            (true, false) => SyncTargets::Dandanplay,
            (false, true) => SyncTargets::Bangumi,
            _ => SyncTargets::Local,
        }
    }
    /// Keep explicit local choices immediately. A remote response only updates
    /// an account observation, never this row (including same-second changes).
    pub(crate) fn sync_intent(&mut self, intent: Intent) -> Result<(), CommandError> {
        let media = self.account_media()?;
        if matches!(intent, Intent::ReadReview) {
            let local = self
                .db
                .catalog_marks(&media)
                .map_err(content::command)?
                .into_iter()
                .find(|m| m.reference.is_none());
            if let Some(text) = local.and_then(|m| m.review) {
                self.state.review_text = text;
                self.state.review_loading = false;
                return Ok(());
            }
        }
        let targets = if matches!(intent, Intent::Read) {
            self.read_subject_targets(&media)
        } else {
            self.subject_targets(&media, &intent)
        }
        .map_err(|e| CommandError::new("mapping_required", e))?;
        if intent.only_bangumi() && targets.is_empty() {
            if !self.accounts.bangumi || self.account_session(Provider::Bangumi).is_none() {
                return Err(CommandError::new(
                    "bangumi_required",
                    "请先登录 Bangumi 账号",
                ));
            }
            return Err(CommandError::new(
                "bangumi_mapping_required",
                "当前作品或季尚未关联 Bangumi 条目；请先关联 Bangumi 条目，或使用 erika.bangumi_search 与 erika.bangumi_update_collection 直接操作 Bangumi",
            ));
        }
        let edit = match &intent {
            Intent::Status(level) => Some(MarkEdit::Status(level.key().into())),
            Intent::Rate(points) => Some(MarkEdit::Rating(*points)),
            Intent::Review(text) => Some(MarkEdit::Review(text.clone())),
            _ => None,
        };
        self.state.sync_note.clear();
        if let Some(edit) = edit {
            let mark = self
                .db
                .catalog_edit_mark(&media, &edit)
                .map_err(content::command)?;
            // Queue the entire latest local choice, not a stale per-engine row.
            // A later field edit then includes every earlier local field.
            for (session, link) in targets {
                self.db
                    .catalog_subject_enqueue(session.account(), &mark, &link)
                    .map_err(content::command)?;
            }
            self.queue_subjects();
        } else {
            for (session, link) in targets {
                self.queue_account(media.clone(), session, link, intent.clone());
            }
        }
        self.pump_accounts();
        self.show_opened();
        Ok(())
    }
    fn queue_account(
        &mut self,
        media: MediaId,
        session: Session,
        subject: ProviderLink,
        intent: Intent,
    ) {
        self.syncs.next += 1;
        let episodes = if matches!(intent, Intent::Read)
            && subject.confirmed
            && subject.relation == Relation::Exact
        {
            self.exact_episode_links(&media, subject.reference.provider)
        } else {
            Vec::new()
        };
        let mark = match self.db.catalog_marks(&media) {
            Ok(marks) => marks.into_iter().find(|m| m.reference.is_none()),
            Err(error) => {
                self.state.sync_note = error.message;
                return;
            }
        };
        let job = Job {
            id: self.syncs.next,
            media,
            session,
            subject,
            intent,
            view: self.syncs.view,
            review: self.syncs.review,
            session_id: self.current_task_session(),
            claim: None,
            mark,
            episodes,
            prevalidated_version: None,
        };
        if job.intent.delivery().is_none() {
            self.syncs.versions.insert(job.key(), job.id);
            self.syncs.waiting.retain(|j| j.key() != job.key());
        }
        self.syncs.waiting.push_back(job);
    }
    pub(crate) fn snapshot_observed(&self) -> Vec<ObservedSnapshot> {
        let mut out = Vec::new();
        for ((scope, provider), obs) in &self.syncs.observed {
            if !obs.job.session.is_current() {
                continue;
            }
            if !self
                .account_session(obs.job.subject.reference.provider)
                .is_some_and(|s| s.account() == obs.job.session.account())
            {
                continue;
            }
            if obs.job.intent.delivery().is_none()
                && self.syncs.versions.get(&obs.job.key()) != Some(&obs.job.id)
            {
                continue;
            }
            out.push(ObservedSnapshot {
                scope: scope.clone(),
                provider: *provider,
                media: obs.job.media.clone(),
                subject: obs.job.subject.clone(),
                intent: obs.job.intent.clone(),
                remote: obs.remote.clone(),
                recovering: obs.job.intent.delivery().is_some_and(|t| t.recovering()),
            });
        }
        out
    }
    fn account_job_current(&self, job: &Job) -> bool {
        let skip_read_link_check = matches!(job.intent, Intent::Read)
            && job.prevalidated_version == Some(self.detail_cache_version);
        job.session.is_current()
            && self
                .account_session(job.subject.reference.provider)
                .is_some_and(|s| s.account() == job.session.account())
            && (skip_read_link_check
                || job.intent.delivery().is_some_and(|t| t.recovering())
                || if matches!(job.intent, Intent::Read) {
                    read_link_current(&self.db, &job.media, &job.subject)
                } else {
                    link_current(&self.db, &job.subject)
                })
            && match &job.intent {
                Intent::Status(level) => self.db.catalog_marks(&job.media).is_ok_and(|marks| {
                    marks
                        .iter()
                        .any(|m| m.reference.is_none() && m.status.as_deref() == Some(level.key()))
                }),
                Intent::Rate(points) => self.db.catalog_marks(&job.media).is_ok_and(|marks| {
                    marks
                        .iter()
                        .any(|m| m.reference.is_none() && m.rating == Some(*points))
                }),
                _ => true,
            }
            && (job.intent.delivery().is_some()
                || self.syncs.versions.get(&job.key()) == Some(&job.id))
    }
    fn job_visible(&self, job: &Job) -> bool {
        job.session_id.as_deref() == self.active_session.as_deref()
            && job.view == self.syncs.view
            && self.account_media().is_ok_and(|id| id == job.media)
    }
    fn dispatch_account(&mut self, job: Job, remote: Option<Remote>) {
        self.syncs.running = Some(job.clone());
        #[cfg(test)]
        self.syncs.dispatched.push((job, remote));
        #[cfg(not(test))]
        {
            let deliver = crate::receiver(&self.inbox);
            erika_catalog::client::spawn(async move {
                let written = remote.is_some();
                let result = match remote {
                    Some(remote) => network::write(&job, remote).await,
                    None => network::read(&job).await,
                };
                deliver(Done::Synced(Synced {
                    id: job.id,
                    written,
                    result,
                }));
            });
        }
    }
    fn pump_accounts(&mut self) {
        self.pump_accounts_with_media(None);
    }
    fn pump_accounts_with_media(&mut self, known_media: Option<&MediaId>) {
        while self.syncs.running.is_none()
            && let Some(mut job) = self.syncs.waiting.pop_front()
        {
            if !self.account_job_current(&job) {
                self.cancel_account_job(&job);
                continue;
            }
            job.prevalidated_version = None;
            if let Some(task) = job.intent.delivery() {
                match self
                    .db
                    .catalog_account_claim(job.session.account(), &job.subject, &task)
                {
                    Ok(claim) => job.claim = Some(claim),
                    Err(error) => {
                        if error.code != "busy" {
                            self.account_error(&job, error.message);
                        }
                        self.arm_watch_retry();
                        continue;
                    }
                }
            }
            self.dispatch_account(job, None);
        }
        self.state.syncing = match known_media {
            Some(id) => self.syncs.busy(id),
            None => self.account_media().is_ok_and(|id| self.syncs.busy(&id)),
        };
    }
    pub(crate) fn take_synced(&mut self, reply: Synced) {
        let Some(job) = self
            .syncs
            .running
            .as_ref()
            .filter(|j| j.id == reply.id)
            .cloned()
        else {
            return;
        };
        self.syncs.running = None;
        if let Some(claim) = &job.claim
            && !self.db.catalog_account_holds(claim).unwrap_or(false)
        {
            self.arm_watch_retry();
            self.pump_accounts();
            return;
        }
        let current = self.account_job_current(&job);
        if matches!(job.intent, Intent::Subject(_)) {
            self.take_subject(job, reply, current);
            self.pump_accounts();
            return;
        }
        if matches!(job.intent, Intent::Watch(_)) {
            let claim = job.claim.clone();
            self.take_watch(job, reply, current);
            // take_watch retains the claim only when it dispatches the write.
            if self.syncs.running.is_none()
                && let Some(claim) = claim
            {
                let uncertain = self
                    .db
                    .catalog_watch_queue(&claim.account)
                    .map_or(true, |tasks| {
                        tasks.iter().any(|t| {
                            t.operation == claim.operation
                                && matches!(t.state.as_str(), "sending" | "unknown")
                        })
                    });
                let _ = self.db.catalog_account_release(&claim, uncertain);
            }
            self.pump_accounts();
            return;
        }
        if !current {
            self.cancel_account_job(&job);
            self.pump_accounts();
            return;
        }
        match reply.result {
            Ok(remote)
                if !reply.written && job.intent.writes() && !remote.satisfies(&job.intent) =>
            {
                self.dispatch_account(job, Some(remote));
            }
            result => {
                match result {
                    Ok(remote) => {
                        if matches!(job.intent, Intent::Read)
                            && job.subject.confirmed
                            && job.subject.relation == Relation::Exact
                        {
                            self.import_account_watches(&job, &remote);
                        }
                        if self.job_visible(&job) {
                            if job.review == self.syncs.review && self.state.review_open {
                                match &job.intent {
                                    Intent::ReadReview => {
                                        match self.db.catalog_marks(&job.media) {
                                            Ok(marks) => {
                                                let local = marks
                                                    .into_iter()
                                                    .find(|m| m.reference.is_none());
                                                if let Some(text) =
                                                    local.as_ref().and_then(|m| m.review.as_ref())
                                                {
                                                    self.state.review_text = text.clone();
                                                } else if local == job.mark
                                                    && let Remote::Bangumi(c) = &remote
                                                {
                                                    self.state.review_text = c.comment.clone();
                                                }
                                            }
                                            Err(error) => self.account_error(&job, error.message),
                                        }
                                        self.state.review_loading = false;
                                    }
                                    Intent::Review(_) => {
                                        self.state.review_saving = false;
                                        self.state.review_open = false;
                                        self.state.review_error.clear();
                                    }
                                    _ => {}
                                }
                            }
                        }
                        self.syncs.record_observed(
                            (job.media.clone(), job.subject.reference.provider),
                            Observation { job, remote },
                        );
                    }
                    Err(error) => self.account_error(&job, error),
                }
                self.show_opened();
                self.defer_or_refresh_watching();
                self.pump_accounts();
            }
        }
    }
    fn account_error(&mut self, job: &Job, error: String) {
        if !self.job_visible(job) {
            return;
        }
        if matches!(job.intent, Intent::Read) && !job.subject.confirmed && !error.contains("登录")
        {
            return;
        }
        self.state.sync_note = error.clone();
        if job.review == self.syncs.review
            && (matches!(job.intent, Intent::Review(_) | Intent::ReadReview)
                || matches!(&job.intent, Intent::Subject(t) if t.mark.review.is_some() && self.state.review_saving))
        {
            self.state.review_loading = false;
            self.state.review_saving = false;
            self.state.review_error = error;
        }
    }
    fn cancel_account_job(&mut self, job: &Job) {
        if job.intent.delivery().is_none() && self.syncs.versions.get(&job.key()) != Some(&job.id) {
            return;
        }
        self.account_error(job, "账号、关联或本地操作已改变；旧请求没有继续发送".into());
    }
    fn apply_account_marks_values(
        &mut self,
        media: &MediaId,
        local: Option<MediaMark>,
        remote_level: Option<Level>,
        remote_rating: Option<i64>,
        rating_score: f64,
        sync_targets: SyncTargets,
        can_rate: bool,
    ) {
        let status = local
            .as_ref()
            .and_then(|m| m.status.as_deref())
            .and_then(Level::parse)
            .or(remote_level);
        let rating = local.as_ref().and_then(|m| m.rating).or(remote_rating);
        self.state.show.status = status
            .map(|level| Level::status(Some(level)))
            .unwrap_or_else(|| {
                let eps = if !self.all_episodes.is_empty() {
                    &self.all_episodes
                } else {
                    &self.state.episodes
                };
                let seen = eps.iter().filter(|e| e.watched).count();
                Level::status(if seen == 0 {
                    None
                } else if seen == eps.len() {
                    Some(Level::Watched)
                } else {
                    Some(Level::Watching)
                })
            });
        self.state.show.rating = rating_score;
        self.state.my_score = rating.map_or(Score::Unrated, crate::marks::score);
        self.state.sync_targets = sync_targets;
        self.state.syncing = self.syncs.busy(media);
        self.state.bangumi_signed_in = self.accounts.bangumi;
        self.state.can_rate = can_rate;
        self.state.can_review = self.state.can_rate;
        self.state.fine_scores = true;
    }
    pub(crate) fn show_account_marks_preloaded(&mut self, data: &OpenedAccountData) {
        let has_bangumi_session = self.account_session(Provider::Bangumi).is_some();
        let has_ddp_session = self.account_session(Provider::Dandanplay).is_some();
        let bangumi_target = if has_bangumi_session {
            &data.bangumi_subject
        } else {
            &Ok(None)
        };
        let ddp_target = if has_ddp_session {
            &data.dandanplay_subject
        } else {
            &Ok(None)
        };
        let sync_targets = match (ddp_target, bangumi_target) {
            (Ok(ddp), Ok(bgm)) => match (ddp.is_some(), bgm.is_some()) {
                (true, true) => SyncTargets::Both,
                (true, false) => SyncTargets::Dandanplay,
                (false, true) => SyncTargets::Bangumi,
                _ => SyncTargets::Local,
            },
            _ => SyncTargets::Local,
        };
        let can_rate = matches!(bangumi_target, Ok(Some(_)));
        self.apply_account_marks_values(
            &data.media,
            data.local_mark.clone(),
            data.observed_level,
            data.observed_rating,
            data.rating,
            sync_targets,
            can_rate,
        );
    }
    pub(crate) fn show_account_marks(&mut self) {
        let Ok(media) = self.account_media() else {
            return;
        };
        let local = self
            .db
            .catalog_marks(&media)
            .unwrap_or_default()
            .into_iter()
            .find(|m| m.reference.is_none());
        let remote = [Provider::Bangumi, Provider::Dandanplay]
            .into_iter()
            .filter_map(|p| {
                self.syncs
                    .observed
                    .get(&(media.clone(), p))
                    .filter(|o| {
                        o.job.subject.confirmed
                            && o.job.subject.relation == Relation::Exact
                            && self.account_job_current(&o.job)
                    })
                    .map(|o| &o.remote)
            })
            .collect::<Vec<_>>();
        let remote_level = remote.iter().find_map(|r| r.level());
        let remote_rating = remote.iter().map(|r| r.rating()).find(|n| *n > 0);
        let rating_score = crate::reviews::cached_rating(&self.db, &media);
        let sync_targets = self.targets(&media);
        let can_rate = self
            .subject_targets(&media, &Intent::Rate(1))
            .is_ok_and(|t| !t.is_empty());
        self.apply_account_marks_values(
            &media,
            local,
            remote_level,
            remote_rating,
            rating_score,
            sync_targets,
            can_rate,
        );
    }
    pub(crate) fn sync_stored_marks(&mut self, only: Option<&MediaId>) {
        if !self.accounts.signed_in() {
            return;
        }
        let marks = match self.db.catalog_local_marks() {
            Ok(marks) => marks,
            Err(error) => {
                self.state.sync_note = error.message;
                return;
            }
        };
        for mark in marks
            .into_iter()
            .filter(|m| only.is_none_or(|id| id == &m.media))
        {
            match self.subject_targets(&mark.media, &Intent::Read) {
                Ok(targets) => {
                    for (session, link) in targets {
                        if link.reference.provider == Provider::Dandanplay && mark.status.is_none()
                        {
                            continue;
                        }
                        if let Err(error) =
                            self.db
                                .catalog_subject_enqueue(session.account(), &mark, &link)
                        {
                            self.state.sync_note = error.message;
                        }
                    }
                }
                Err(error) => self.state.sync_note = error,
            }
        }
        self.queue_subjects();
        self.pump_accounts();
    }
    fn opened_read_targets(&self) -> Vec<MediaId> {
        let merge_seasons = self.db.setting("merge_seasons").as_deref() == Some("true");
        if merge_seasons
            && let Ok(root) = MediaId::parse(&self.state.opened)
            && let Ok(children) = self.db.catalog_children(&root)
        {
            let mut seasons: Vec<_> = children
                .into_iter()
                .filter(|n| n.kind == Kind::Season && n.season_number.is_some_and(|s| s > 0))
                .collect();
            seasons.sort_by_key(|n| n.season_number);
            if !seasons.is_empty() {
                return seasons.into_iter().map(|n| n.id).collect();
            }
        }
        self.account_media().into_iter().collect()
    }
    fn read_in_flight(&self, media: &MediaId, provider: Provider) -> bool {
        let matches_read = |j: &Job| {
            j.media == *media
                && j.subject.reference.provider == provider
                && matches!(j.intent, Intent::Read)
        };
        self.syncs.running.as_ref().is_some_and(matches_read)
            || self.syncs.waiting.iter().any(matches_read)
    }
    fn queue_read_for(&mut self, media: &MediaId, force: bool) -> bool {
        let targets = match self.read_subject_targets(media) {
            Ok(targets) => targets,
            Err(error) => {
                if self.account_media().ok().as_ref() == Some(media) {
                    self.state.sync_note = error;
                }
                return false;
            }
        };
        let mut queued = false;
        for (session, link) in targets {
            let provider = link.reference.provider;
            if !force {
                if self.read_in_flight(media, provider) {
                    continue;
                }
                if let Some(obs) = self.syncs.observed.get(&(media.clone(), provider))
                    && obs.job.subject == link
                    && obs.job.session.account() == session.account()
                    && self.account_job_current(&obs.job)
                {
                    continue;
                }
            }
            self.queue_account(media.clone(), session, link, Intent::Read);
            queued = true;
        }
        queued
    }
    pub(crate) fn remote_watched_episodes(
        &self,
        root: &MediaNode,
        season: &str,
        merged: bool,
    ) -> HashSet<MediaId> {
        let mut scopes = Vec::new();
        if merged {
            if let Ok(children) = self.db.catalog_children(&root.id) {
                let mut seasons: Vec<_> = children
                    .into_iter()
                    .filter(|n| n.kind == Kind::Season && n.season_number.is_some_and(|s| s > 0))
                    .collect();
                seasons.sort_by_key(|n| n.season_number);
                scopes.extend(seasons.into_iter().map(|n| n.id));
            }
            if scopes.is_empty() {
                scopes.push(root.id.clone());
            }
        } else if !season.is_empty() {
            scopes.push(MediaId(season.to_string()));
        } else {
            scopes.push(root.id.clone());
        }

        let mut watched = HashSet::new();
        for scope in scopes {
            for provider in [Provider::Bangumi, Provider::Dandanplay] {
                let Some(obs) = self.syncs.observed.get(&(scope.clone(), provider)) else {
                    continue;
                };
                if !self.account_job_current(&obs.job) {
                    continue;
                }
                watched.extend(match_episodes::watched_in_scope(
                    &self.db,
                    &scope,
                    &obs.job.subject,
                    &obs.remote,
                ));
            }
        }
        watched
    }
    pub(crate) fn sync_opened_preloaded(
        &mut self,
        preloaded: OpenedSyncData,
        account_media: &MediaId,
        detail_cache_version: u64,
    ) {
        let targets: Vec<MediaId> = preloaded.targets.iter().map(|t| t.media.clone()).collect();
        if targets.is_empty() {
            return;
        }
        if self.syncs.opened_targets != targets {
            self.syncs.opened = targets.first().cloned();
            self.syncs.opened_targets = targets;
            self.state.sync_note.clear();
            let mut queued = false;
            for target in preloaded.targets {
                let mut resolved = Vec::new();
                let mut target_error = None;
                for (provider, subject_result) in target.subjects {
                    let Some(session) = self.account_session(provider) else {
                        continue;
                    };
                    match subject_result {
                        Ok(Some((link, episodes))) => resolved.push((session, link, episodes)),
                        Ok(None) => {}
                        Err(error) => {
                            target_error = Some(error);
                            break;
                        }
                    }
                }
                if let Some(error) = target_error {
                    if target.media == *account_media {
                        self.state.sync_note = error;
                    }
                    continue;
                }
                if resolved.is_empty() {
                    continue;
                }
                let mark = match target.local_mark {
                    Ok(mark) => mark,
                    Err(error) => {
                        self.state.sync_note = error;
                        continue;
                    }
                };
                for (session, subject, episodes) in resolved {
                    self.syncs.next += 1;
                    let job = Job {
                        id: self.syncs.next,
                        media: target.media.clone(),
                        session,
                        subject,
                        intent: Intent::Read,
                        view: self.syncs.view,
                        review: self.syncs.review,
                        session_id: self.current_task_session(),
                        claim: None,
                        mark: mark.clone(),
                        episodes,
                        prevalidated_version: Some(detail_cache_version),
                    };
                    self.syncs.versions.insert(job.key(), job.id);
                    self.syncs.waiting.retain(|j| j.key() != job.key());
                    self.syncs.waiting.push_back(job);
                    queued = true;
                }
            }
            if queued {
                self.pump_accounts_with_media(Some(account_media));
            }
        }
    }
    pub(crate) fn sync_opened(&mut self) {
        let targets = self.opened_read_targets();
        if targets.is_empty() {
            return;
        }
        if self.syncs.opened_targets != targets {
            self.syncs.opened = targets.first().cloned();
            self.syncs.opened_targets = targets.clone();
            self.state.sync_note.clear();
            let mut queued = false;
            for media in &targets {
                queued |= self.queue_read_for(media, true);
            }
            if queued {
                self.pump_accounts();
            }
        }
    }
    pub(crate) fn sync_opened_refresh(&mut self) {
        let targets = self.opened_read_targets();
        if targets.is_empty() {
            return;
        }
        let mut queued = false;
        for media in &targets {
            queued |= self.queue_read_for(media, false);
        }
        if queued {
            self.pump_accounts();
        }
    }
    pub(crate) fn sync_all_again(&mut self) {
        self.syncs.change_view(&mut self.state);
        self.syncs.clear_observed();
        self.state.review_loading = false;
        self.state.review_saving = false;
        self.state.review_open = false;
        self.state.review_text.clear();
        self.syncs.watch_attempted.clear();
        self.syncs.subject_attempted.clear();
        if !self.accounts.signed_in() {
            return;
        }
        self.sync_opened();
        self.sync_stored_marks(None);
        self.sync_played();
    }
}
