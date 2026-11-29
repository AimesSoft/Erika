//! Read-only, display-layer episode alignment between canonical TMDB items and
//! remote Bangumi / Dandanplay observations.
//!
//! This module NEVER writes to `media_watched`, NEVER creates provider links,
//! and NEVER triggers account write-backs. It separates main episodes from
//! specials and validates alignment with air dates and contiguous episode
//! number offsets so split cours and mismatched seasons fail closed.
use super::Remote;
use crate::content;
use erika_catalog::{Kind, MediaId, MediaNode, Provider, ProviderLink, Relation};
use erika_dandanplay::bangumi::site;
use erika_store::Db;
use std::collections::{BTreeMap, HashMap, HashSet};

#[derive(Clone, Copy, Debug)]
struct RemoteMain {
    number: i64,
    air_day: Option<i64>,
    watched: bool,
}

#[derive(Clone, Debug)]
struct LocalMain {
    id: MediaId,
    number: i64,
    air_day: Option<i64>,
}

/// Convert `YYYY-MM-DD` (or ISO prefix) into days since Unix epoch.
fn parse_day(raw: &str) -> Option<i64> {
    let (y, m, d) = erika_catalog::resolve::parse_ymd(raw)?;
    let y = i64::from(y) - if m <= 2 { 1 } else { 0 };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m_adj = i64::from(m) + if m > 2 { -3 } else { 9 };
    let doy = (153 * m_adj + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

fn parse_positive_int(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || !trimmed.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    trimmed.parse::<i64>().ok().filter(|n| *n > 0)
}

/// Extract main episodes from a remote observation.
/// Returns `(unique_by_number, had_duplicate_numbers, earliest_remote_day)`.
fn extract_remote_main(remote: &Remote) -> (BTreeMap<i64, RemoteMain>, bool, Option<i64>) {
    let mut map: BTreeMap<i64, Option<RemoteMain>> = BTreeMap::new();
    let mut had_duplicates = false;
    let mut earliest_day: Option<i64> = match remote {
        Remote::Dandanplay(d) => d
            .seasons
            .iter()
            .filter_map(|s| s.air_date.as_deref().and_then(parse_day))
            .min(),
        Remote::Bangumi(_) => None,
    };

    let mut push = |number: i64, air_day: Option<i64>, watched: bool| {
        if let Some(day) = air_day {
            earliest_day = Some(earliest_day.map_or(day, |cur| cur.min(day)));
        }
        match map.entry(number) {
            std::collections::btree_map::Entry::Vacant(slot) => {
                slot.insert(Some(RemoteMain {
                    number,
                    air_day,
                    watched,
                }));
            }
            std::collections::btree_map::Entry::Occupied(mut slot) => {
                had_duplicates = true;
                slot.insert(None);
            }
        }
    };

    match remote {
        Remote::Bangumi(c) => {
            for ep in &c.episodes {
                if ep.kind != site::EpisodeKind::Main || ep.number <= 0 {
                    continue;
                }
                let day = ep.air_date.as_deref().and_then(parse_day);
                push(ep.number, day, ep.watched);
            }
        }
        Remote::Dandanplay(d) => {
            for ep in &d.episodes {
                let Some(number) = parse_positive_int(&ep.episode_number) else {
                    continue;
                };
                let day = ep.air_date.as_deref().and_then(parse_day);
                let watched = ep
                    .last_watched
                    .as_deref()
                    .is_some_and(|s| !s.trim().is_empty());
                push(number, day, watched);
            }
        }
    }

    let clean = map
        .into_iter()
        .filter_map(|(k, v)| v.map(|ep| (k, ep)))
        .collect();
    (clean, had_duplicates, earliest_day)
}

fn exact_episode_decision(
    db: &Db,
    item: &MediaNode,
    provider: Provider,
    remote: &Remote,
) -> Option<Option<bool>> {
    let links = db.catalog_links(&item.id).unwrap_or_default();
    let confirmed: Vec<_> = links
        .iter()
        .filter(|l| {
            l.confirmed
                && l.relation == Relation::Exact
                && l.reference.provider == provider
                && l.reference.scope.is_empty()
                && (l.reference.kind == Kind::Episode
                    || (item.kind == Kind::Movie
                        && provider == Provider::Bangumi
                        && l.reference.kind == Kind::Subject))
        })
        .collect();
    if confirmed.len() == 1 {
        // Explicit exact episode mapping is authoritative; never fall back to number matching.
        return Some(remote.watched(&confirmed[0].reference));
    }
    if confirmed.len() > 1 {
        return Some(None);
    }

    // Automatic unconfirmed episode link (e.g. from dandanplay file recognition):
    // use it when it directly matches an episode present on the remote response.
    let auto_ep: Vec<_> = links
        .iter()
        .filter(|l| {
            !l.confirmed
                && !l.manual
                && l.reference.provider == provider
                && l.reference.kind == Kind::Episode
                && l.reference.scope.is_empty()
        })
        .collect();
    if auto_ep.len() == 1
        && let Some(watched) = remote.watched(&auto_ep[0].reference)
    {
        return Some(Some(watched));
    }
    None
}

/// Choose a validated integer offset `delta` where `remote.number == local.number + delta`.
fn resolve_offset(
    scope: &MediaNode,
    subject_link: &ProviderLink,
    locals: &[LocalMain],
    remotes: &BTreeMap<i64, RemoteMain>,
    had_remote_duplicates: bool,
    earliest_remote_day: Option<i64>,
) -> Option<i64> {
    if locals.is_empty() || remotes.is_empty() {
        return None;
    }

    let local_dated: Vec<&LocalMain> = locals.iter().filter(|l| l.air_day.is_some()).collect();
    let remote_dated: Vec<&RemoteMain> = remotes.values().filter(|r| r.air_day.is_some()).collect();

    // Path A: Both sides have episode air dates -> validate offset strictly by air dates.
    if !local_dated.is_empty() && !remote_dated.is_empty() {
        let mut candidate_deltas: HashSet<i64> = HashSet::new();
        for l in &local_dated {
            let l_day = l.air_day.unwrap();
            for r in &remote_dated {
                let r_day = r.air_day.unwrap();
                if (l_day - r_day).abs() <= 3 {
                    candidate_deltas.insert(r.number - l.number);
                }
            }
        }

        let mut valid: Vec<(i64, usize)> = Vec::new();
        for delta in candidate_deltas {
            let mut paired = 0usize;
            let mut matched = 0usize;
            let mut conflicts = 0usize;
            for l in &local_dated {
                let Some(r) = remotes.get(&(l.number + delta)) else {
                    continue;
                };
                let Some(r_day) = r.air_day else {
                    continue;
                };
                paired += 1;
                let diff = (l.air_day.unwrap() - r_day).abs();
                if diff <= 3 {
                    matched += 1;
                } else if diff > 14 {
                    conflicts += 1;
                }
            }
            if conflicts == 0
                && ((paired >= 2 && matched * 5 >= paired * 4) || (paired == 1 && matched == 1))
            {
                valid.push((delta, matched));
            }
        }

        if !valid.is_empty() {
            valid.sort_by(|a, b| b.1.cmp(&a.1));
            let best_score = valid[0].1;
            let winners: Vec<i64> = valid
                .iter()
                .filter(|(_, score)| *score == best_score)
                .map(|(delta, _)| *delta)
                .collect();
            return (winners.len() == 1).then_some(winners[0]);
        }

        // Both sides had enough dated episodes to verify alignment, yet dates disagreed:
        // fail closed instead of guessing by number.
        if local_dated.len() >= 2 && remote_dated.len() >= 2 {
            return None;
        }
        // Even with a single dated episode on both sides, reject obvious mismatch (> 14 days).
        if let (Some(l0), Some(r0)) = (local_dated.first(), remote_dated.first())
            && (l0.air_day.unwrap() - r0.air_day.unwrap()).abs() > 14
        {
            return None;
        }
    }

    // Path B: Fallback when episode air dates are missing on at least one side.
    if had_remote_duplicates {
        return None;
    }
    if subject_link.relation == Relation::PartOf {
        // Known split-cour / partial mapping without episode air dates: fail closed.
        return None;
    }
    let local_premiere = parse_day(&scope.date)
        .or_else(|| locals.iter().filter_map(|l| l.air_day).min());
    if let (Some(l_day), Some(r_day)) = (local_premiere, earliest_remote_day)
        && (l_day - r_day).abs() > 60
    {
        return None;
    }

    let local_min = locals.iter().map(|l| l.number).min()?;
    let local_count = locals.len() as i64;
    let remote_min = *remotes.keys().next()?;
    let remote_max = *remotes.keys().next_back()?;
    let remote_count = remotes.len() as i64;

    // Case 1: Direct 1-to-1 numbering (delta == 0).
    if local_min == remote_min {
        if scope.season_number.unwrap_or(1) > 1 && remote_count > local_count + 4 {
            return None;
        }
        if subject_link.relation != Relation::Exact && remote_count > local_count * 2 {
            return None;
        }
        return Some(0);
    }

    // Case 2: Continuous sequel numbering (e.g. TMDB S2 1..=12 vs Bangumi 13..=24).
    let remote_contiguous = remote_max - remote_min + 1 == remote_count;
    if local_min == 1
        && remote_min > 1
        && remote_contiguous
        && remote_count <= local_count + 2
    {
        return Some(remote_min - local_min);
    }

    None
}

/// Compute the set of canonical local episode/movie IDs observed as watched in `remote`
/// for the given `scope` (a season node or a movie/root node).
pub(super) fn watched_in_scope(
    db: &Db,
    scope_id: &MediaId,
    subject_link: &ProviderLink,
    remote: &Remote,
) -> HashSet<MediaId> {
    let mut watched = HashSet::new();
    let Ok(Some(scope)) = db.catalog_node(scope_id) else {
        return watched;
    };
    let Ok(items) = content::items(db, &scope) else {
        return watched;
    };
    let provider = subject_link.reference.provider;
    let (remotes, had_duplicates, earliest_remote_day) = extract_remote_main(remote);

    let mut undecided_locals = Vec::new();
    for item in items {
        if let Some(decision) = exact_episode_decision(db, &item, provider, remote) {
            if decision == Some(true) {
                watched.insert(item.id);
            }
            continue;
        }

        if item.kind == Kind::Movie {
            let movie_watched = match remote {
                Remote::Bangumi(c) => {
                    c.interest == Some(site::Interest::Collect)
                        || (remotes.len() == 1 && remotes.values().next().is_some_and(|e| e.watched))
                }
                Remote::Dandanplay(d) => {
                    (remotes.len() == 1 && remotes.values().next().is_some_and(|e| e.watched))
                        || d.favorite_status.as_deref() == Some("finished")
                }
            };
            if movie_watched {
                watched.insert(item.id);
            }
            continue;
        }

        // Only regular-season main episodes participate in number/date alignment.
        // Season 0 (Specials) never guesses by episode number.
        if item.kind == Kind::Episode
            && item.season_number.is_some_and(|s| s > 0)
            && let Some(number) = item.episode_number.filter(|n| *n > 0)
        {
            undecided_locals.push(LocalMain {
                id: item.id,
                number: i64::from(number),
                air_day: parse_day(&item.date),
            });
        }
    }

    if let Some(delta) = resolve_offset(
        &scope,
        subject_link,
        &undecided_locals,
        &remotes,
        had_duplicates,
        earliest_remote_day,
    ) {
        let remote_by_num: HashMap<i64, bool> = remotes
            .into_iter()
            .map(|(num, ep)| (num, ep.watched))
            .collect();
        for local in undecided_locals {
            if remote_by_num.get(&(local.number + delta)) == Some(&true) {
                watched.insert(local.id);
            }
        }
    }

    watched
}
