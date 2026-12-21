//! Explicit links for current TMDB identities. The editor keeps the revisions
//! it displayed; a concurrent CLI/plugin edit cannot be silently overwritten.
use super::*;
use anime::{
    MappingCandidate, MappingKind, MappingProvider, MappingRelation, MappingRow, MappingTarget,
};
use erika_catalog::{Kind, MediaId, MediaNode, Provider, ProviderLink, ProviderRef, Relation};
use erika_store::catalog::{CatalogBatch, Error, Result};

pub(super) struct SearchFinished {
    generation: u64,
    target: MediaId,
    result: erika_dandanplay::Result<Vec<erika_dandanplay::bangumi::Subject>>,
}

#[derive(Default)]
pub(super) struct Editor {
    target: Option<MediaId>,
    links: Vec<(String, ProviderLink)>,
    search_generation: u64,
    candidates: Vec<erika_dandanplay::bangumi::Subject>,
}

fn cached_mapping_title(db: &erika_store::Db, link: &ProviderLink) -> String {
    if link.reference.provider != Provider::Bangumi || link.reference.kind != Kind::Subject {
        return String::new();
    }
    let id = &link.reference.id;
    for key in [
        format!("bangumi.title_cn.{id}"),
        format!("bangumi.title_ja.{id}"),
    ] {
        if let Some(value) = db.setting(&key) {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    String::new()
}

fn target(node: &MediaNode) -> MappingTarget {
    let title = match node.kind {
        Kind::Season => format!("S{:02} · {}", node.season_number.unwrap(), node.title),
        Kind::Episode => format!(
            "S{:02}E{:02} · {}",
            node.season_number.unwrap(),
            node.episode_number.unwrap(),
            node.title
        ),
        _ => node.title.clone(),
    };
    MappingTarget {
        id: node.id.0.clone(),
        title,
    }
}
fn relation(value: &MappingRelation) -> Relation {
    match value {
        MappingRelation::Exact => Relation::Exact,
        MappingRelation::PartOf => Relation::PartOf,
        MappingRelation::Contains => Relation::Contains,
        MappingRelation::Related => Relation::Related,
    }
}
fn relation_view(value: Relation) -> MappingRelation {
    match value {
        Relation::Exact => MappingRelation::Exact,
        Relation::PartOf => MappingRelation::PartOf,
        Relation::Contains => MappingRelation::Contains,
        Relation::Related => MappingRelation::Related,
    }
}

/// Automatic, still-undecided evidence the user can confirm or dismiss.
fn candidate(link: &ProviderLink) -> bool {
    !link.confirmed && !link.manual && link.reference.kind == Kind::Subject
}

impl AnimeEngine {
    pub(super) fn open_provider_editor(&mut self) -> Result<()> {
        let root = self
            .db
            .catalog_node(&MediaId::parse(&self.state.opened)?)?
            .filter(|n| n.kind.work())
            .ok_or_else(|| Error::invalid("请先打开已识别的作品"))?;
        let mut targets = vec![target(&root)];
        let mut seasons = self.db.catalog_children(&root.id)?;
        seasons.sort_by_key(|n| n.season_number);
        for season in seasons {
            targets.push(target(&season));
            let mut episodes = self.db.catalog_children(&season.id)?;
            episodes.sort_by_key(|n| n.episode_number);
            targets.extend(episodes.iter().map(target));
        }
        self.state.mapping_targets = targets;
        let selected = if self.state.selected_season.is_empty() {
            root.id.0
        } else {
            self.state.selected_season.clone()
        };
        self.state.mapping_open = true;
        self.select_provider_target(&selected)?;
        Ok(())
    }

    pub(super) fn select_provider_target(&mut self, id: &str) -> Result<()> {
        if !self.state.mapping_open || !self.state.mapping_targets.iter().any(|t| t.id == id) {
            return Err(Error::invalid("不在当前作品的关联范围内"));
        }
        let media = MediaId::parse(id)?;
        let node = self
            .db
            .catalog_node(&media)?
            .filter(|n| n.root.0 == self.state.opened)
            .ok_or_else(|| Error::invalid("媒体已改变，请重新打开关联面板"))?;
        let links: Vec<_> = self
            .db
            .catalog_links(&media)?
            .into_iter()
            .filter(|l| {
                matches!(
                    l.reference.provider,
                    Provider::Bangumi | Provider::Dandanplay
                ) && l.reference.scope.is_empty()
                    && matches!(l.reference.kind, Kind::Subject | Kind::Episode)
            })
            .map(|l| (MediaId::new().0, l))
            .collect();
        self.state.mapping_rows = links
            .iter()
            .filter(|(_, l)| l.confirmed || candidate(l))
            .map(|(id, l)| MappingRow {
                id: id.clone(),
                provider: if l.reference.provider == Provider::Bangumi {
                    MappingProvider::Bangumi
                } else {
                    MappingProvider::Dandanplay
                },
                kind: if l.reference.kind == Kind::Subject {
                    MappingKind::Subject
                } else {
                    MappingKind::Episode
                },
                reference: l.reference.id.clone(),
                title: cached_mapping_title(&self.db, l),
                relation: relation_view(l.relation),
                confirmed: l.confirmed,
            })
            .collect();
        self.state.mapping_target = id.into();
        self.state.mapping_movie = node.kind == Kind::Movie;
        self.state.mapping_episode = node.kind == Kind::Episode;
        self.state.mapping_error.clear();
        self.state.mapping_searching = false;
        self.state.mapping_has_results = false;
        self.state.mapping_results.clear();
        let next_generation = self.provider_editor.search_generation.wrapping_add(1);
        self.provider_editor = Editor {
            target: Some(media),
            links,
            search_generation: next_generation,
            candidates: Vec::new(),
        };
        Ok(())
    }

    pub(super) fn close_provider_editor(&mut self) {
        self.state.mapping_open = false;
        self.state.mapping_searching = false;
        self.state.mapping_has_results = false;
        self.state.mapping_results.clear();
        self.state.mapping_error.clear();
        let next_generation = self.provider_editor.search_generation.wrapping_add(1);
        self.provider_editor = Editor {
            search_generation: next_generation,
            ..Default::default()
        };
    }

    pub(super) fn submit_mapping(
        &mut self,
        provider: MappingProvider,
        kind: MappingKind,
        relation_value: MappingRelation,
        input: &str,
    ) -> Result<()> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err(Error::invalid("请输入作品名或正整数 ID"));
        }
        if trimmed.bytes().all(|b| b.is_ascii_digit()) {
            return self.save_mapping(provider, kind, relation_value, trimmed);
        }
        if provider != MappingProvider::Bangumi || kind != MappingKind::Subject {
            return Err(Error::invalid("请输入提供方条目的正整数 ID"));
        }
        self.search_bangumi_mapping(trimmed)
    }

    fn search_bangumi_mapping(&mut self, keyword: &str) -> Result<()> {
        let target = self.editor_target()?;
        self.provider_editor.search_generation =
            self.provider_editor.search_generation.wrapping_add(1);
        let generation = self.provider_editor.search_generation;
        self.provider_editor.candidates.clear();
        self.state.mapping_results.clear();
        self.state.mapping_has_results = false;
        self.state.mapping_error.clear();
        if !self.metadata.network_enabled() {
            self.state.mapping_searching = false;
            return Ok(());
        }
        self.state.mapping_searching = true;
        let keyword = keyword.to_string();
        let session = self.current_task_session();
        let deliver = crate::receiver(&self.inbox);
        erika_catalog::client::spawn(async move {
            let result = erika_dandanplay::bangumi::search_subjects(&keyword).await;
            deliver(Done::MappingSearch(
                session,
                SearchFinished {
                    generation,
                    target,
                    result,
                },
            ));
        });
        Ok(())
    }

    pub(super) fn take_mapping_search(&mut self, finished: SearchFinished) {
        if !self.state.mapping_open
            || finished.generation != self.provider_editor.search_generation
            || self.provider_editor.target.as_ref() != Some(&finished.target)
        {
            return;
        }
        self.state.mapping_searching = false;
        match finished.result {
            Ok(subjects) => {
                self.state.mapping_results = subjects
                    .iter()
                    .map(|s| MappingCandidate {
                        id: s.id.to_string(),
                        title: if !s.name_cn.trim().is_empty() {
                            s.name_cn.trim().to_string()
                        } else {
                            s.name.trim().to_string()
                        },
                        date: s.date.clone(),
                    })
                    .collect();
                self.state.mapping_has_results = !self.state.mapping_results.is_empty();
                self.provider_editor.candidates = subjects;
                if !self.state.mapping_has_results {
                    self.state.mapping_error = "未找到匹配的 Bangumi 条目".into();
                } else {
                    self.state.mapping_error.clear();
                }
            }
            Err(error) => {
                self.provider_editor.candidates.clear();
                self.state.mapping_results.clear();
                self.state.mapping_has_results = false;
                self.state.mapping_error = error.message;
            }
        }
    }

    pub(super) fn pick_mapping_candidate(&mut self, subject_id: &str) -> Result<()> {
        let media = self.editor_target()?;
        let trimmed = subject_id.trim();
        let external = trimmed
            .parse::<u64>()
            .ok()
            .filter(|n| *n > 0)
            .ok_or_else(|| Error::invalid("无效的 Bangumi 条目 ID"))?;
        if let Some(subject) = self
            .provider_editor
            .candidates
            .iter()
            .find(|s| s.id.to_string() == trimmed)
            .cloned()
        {
            reviews::save_bangumi_subject(&self.db, subject.id, &subject);
        }
        let reference = ProviderRef {
            provider: Provider::Bangumi,
            scope: String::new(),
            kind: Kind::Subject,
            id: external.to_string(),
        };
        let previous = self
            .provider_editor
            .links
            .iter()
            .find(|(_, l)| l.reference == reference)
            .map(|(_, l)| l);
        let link = ProviderLink {
            media,
            reference,
            relation: Relation::Exact,
            coverage: previous.map(|l| l.coverage.clone()).unwrap_or_default(),
            confirmed: true,
            manual: true,
            evidence: "manual:details:search".into(),
            revision: previous.map_or(0, |l| l.revision),
        };
        self.commit_mapping(link)
    }

    fn editor_target(&self) -> Result<MediaId> {
        self.provider_editor
            .target
            .clone()
            .filter(|id| self.state.mapping_open && id.0 == self.state.mapping_target)
            .ok_or_else(|| Error::invalid("请先打开关联面板"))
    }

    pub(super) fn save_mapping(
        &mut self,
        provider: MappingProvider,
        kind: MappingKind,
        relation_value: MappingRelation,
        reference: &str,
    ) -> Result<()> {
        let media = self.editor_target()?;
        let external = reference
            .trim()
            .parse::<u64>()
            .ok()
            .filter(|n| *n > 0)
            .ok_or_else(|| Error::invalid("请输入提供方条目的正整数 ID"))?;
        let reference = ProviderRef {
            provider: match provider {
                MappingProvider::Bangumi => Provider::Bangumi,
                MappingProvider::Dandanplay => Provider::Dandanplay,
            },
            scope: String::new(),
            kind: match kind {
                MappingKind::Subject => Kind::Subject,
                MappingKind::Episode => Kind::Episode,
            },
            id: external.to_string(),
        };
        let previous = self
            .provider_editor
            .links
            .iter()
            .find(|(_, l)| l.reference == reference)
            .map(|(_, l)| l);
        let link = ProviderLink {
            media,
            reference,
            relation: relation(&relation_value),
            coverage: previous.map(|l| l.coverage.clone()).unwrap_or_default(),
            confirmed: true,
            manual: true,
            evidence: "manual:details".into(),
            revision: previous.map_or(0, |l| l.revision),
        };
        self.commit_mapping(link)
    }

    /// A confirmed candidate becomes an exact, manual link: the same as typing
    /// its ID in, without retyping it.
    pub(super) fn confirm_mapping(&mut self, row: &str) -> Result<()> {
        self.editor_target()?;
        let mut link = self
            .provider_editor
            .links
            .iter()
            .find(|(id, l)| id == row && candidate(l))
            .map(|(_, l)| l.clone())
            .ok_or_else(|| Error::invalid("关联已改变，请刷新"))?;
        if link.relation != Relation::PartOf {
            link.relation = Relation::Exact;
        }
        link.confirmed = true;
        link.manual = true;
        link.evidence = "manual:details:confirm".into();
        self.commit_mapping(link)
    }

    /// Unlinking a confirmed link or dismissing a candidate is a manual
    /// decision; neither is read again nor replaced by automatic evidence.
    pub(super) fn remove_mapping(&mut self, row: &str) -> Result<()> {
        self.editor_target()?;
        let mut link = self
            .provider_editor
            .links
            .iter()
            .find(|(id, l)| id == row && (l.confirmed || candidate(l)))
            .map(|(_, l)| l.clone())
            .ok_or_else(|| Error::invalid("关联已改变，请刷新"))?;
        link.confirmed = false;
        link.manual = true;
        link.evidence = "manual:details:revoke".into();
        self.commit_mapping(link)
    }

    fn commit_mapping(&mut self, link: ProviderLink) -> Result<()> {
        let media = link.media.0.clone();
        self.db.catalog_request(
            &MediaId::new().0,
            &CatalogBatch {
                links: vec![link],
                ..Default::default()
            },
            false,
        )?;
        anime::emit::catalog_changed();
        // Invalidate in-flight observations; linking alone does not send account
        // writes or invent episode mappings from a subject's episode numbers.
        self.syncs.change_view(&mut self.state);
        self.reviews.cancel();
        self.state.comments.clear();
        self.state.has_comments = false;
        self.state.comments_source.clear();
        self.state.comments_error.clear();
        self.state.comments_loading = false;
        self.state.review_open = false;
        self.state.rating_open = false;
        self.show_opened();
        self.load_reviews();
        self.sync_opened();
        self.select_provider_target(&media)?;
        Ok(())
    }

    pub(super) fn mapping_result(
        &mut self,
        result: Result<()>,
    ) -> std::result::Result<(), CommandError> {
        if let Err(error) = &result {
            self.state.mapping_error = error.message.clone();
        }
        result.map_err(content::command)
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod search_tests {
    use super::*;
    use crate::tests::{engine, series};
    use anime::Commands;

    #[test]
    fn mapping_row_displays_cached_bangumi_title_and_search_pick_binds_exact() {
        let mut e = engine();
        let (work, _, regular) = series(&e, 2);
        e.open(work.node.id.0.clone()).unwrap();
        e.show_mappings(true).unwrap();

        // Numeric input binds directly via submit_provider_mapping.
        e.db.set_setting("bangumi.title_cn.1671", Some("化物语"));
        e.submit_provider_mapping(
            MappingProvider::Bangumi,
            MappingKind::Subject,
            MappingRelation::Exact,
            "1671".into(),
        )
        .unwrap();
        assert_eq!(e.state.mapping_rows.len(), 1);
        assert_eq!(e.state.mapping_rows[0].reference, "1671");
        assert_eq!(e.state.mapping_rows[0].title, "化物语");

        // Unlink before picking a new search result.
        let row_id = e.state.mapping_rows[0].id.clone();
        e.remove_provider_mapping(row_id).unwrap();
        assert!(e.state.mapping_rows.is_empty());

        // Keyword input initiates Bangumi search; stale generations are ignored.
        e.submit_provider_mapping(
            MappingProvider::Bangumi,
            MappingKind::Subject,
            MappingRelation::Related,
            "伪物语".into(),
        )
        .unwrap();
        let generation = e.provider_editor.search_generation;
        e.take_mapping_search(SearchFinished {
            generation: generation.wrapping_sub(1),
            target: regular.node.id.clone(),
            result: Ok(vec![erika_dandanplay::bangumi::Subject {
                id: 9999,
                name: "Stale".into(),
                ..Default::default()
            }]),
        });
        assert!(!e.state.mapping_has_results);

        e.take_mapping_search(SearchFinished {
            generation,
            target: regular.node.id.clone(),
            result: Ok(vec![erika_dandanplay::bangumi::Subject {
                id: 23161,
                name: "偽物語".into(),
                name_cn: "伪物语".into(),
                date: "2012-01-07".into(),
                ..Default::default()
            }]),
        });
        assert!(e.state.mapping_has_results);
        assert_eq!(e.state.mapping_results.len(), 1);
        assert_eq!(e.state.mapping_results[0].id, "23161");
        assert_eq!(e.state.mapping_results[0].title, "伪物语");
        assert_eq!(e.state.mapping_results[0].date, "2012-01-07");

        // One-click pick binds as Exact + confirmed + manual and caches title.
        e.pick_provider_mapping("23161".into()).unwrap();
        assert!(!e.state.mapping_has_results);
        let link = sync::subject(&e.db, &regular.node.id, Provider::Bangumi)
            .unwrap()
            .unwrap();
        assert_eq!(
            (
                link.reference.id.as_str(),
                link.relation,
                link.confirmed,
                link.manual
            ),
            ("23161", Relation::Exact, true, true)
        );
        assert_eq!(e.state.mapping_rows.len(), 1);
        assert_eq!(e.state.mapping_rows[0].title, "伪物语");
    }
}
