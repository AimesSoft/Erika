//! Compile-time exhaustive dirty-field tracking for [`anime::State`].

use bern::date::CalendarDate;
use bern::media::MediaSource;
use erika_anime_protocol::anime::{
    Airing, AiringGroup, BackTo, Broadcast, BroadcastDay, Episode, EpisodeCaption, EpisodeFilter,
    EpisodeNote, EpisodeSort, EpisodeTitle, MappingCandidate, MappingKind, MappingProvider,
    MappingRelation, MappingRow, MappingTarget, NextAction, Review, Score, SeasonChoice,
    SeasonSource, Show, State, SyncTargets, Tag, TimelineBreak, WatchHistoryItem, WatchStatus,
    Watching, field_index,
};

const FIELD_COUNT: usize = 90;

/// Two-lane 128-bit structural fingerprint with zero heap allocations.
struct Fingerprinter {
    a: u64,
    b: u64,
}

impl Fingerprinter {
    fn new() -> Self {
        Self {
            a: 0xcbf2_9ce4_8422_2325,
            b: 0x9e37_79b9_7f4a_7c15,
        }
    }

    #[inline]
    fn write_u64(&mut self, value: u64) {
        self.a ^= value;
        self.a = self.a.wrapping_mul(0x0000_0100_0000_01b3);
        self.b = self.b.rotate_left(13) ^ value.wrapping_mul(0x517c_c1b7_2722_0a95);
        self.b = self.b.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }

    #[inline]
    fn write_bytes(&mut self, bytes: &[u8]) {
        self.write_u64(bytes.len() as u64);
        let mut chunks = bytes.chunks_exact(8);
        for chunk in &mut chunks {
            self.write_u64(u64::from_le_bytes(chunk.try_into().unwrap()));
        }
        let rem = chunks.remainder();
        if !rem.is_empty() {
            let mut tail = [0u8; 8];
            tail[..rem.len()].copy_from_slice(rem);
            self.write_u64(u64::from_le_bytes(tail));
        }
    }

    #[inline]
    fn finish(self) -> (u64, u64) {
        (self.a, self.b)
    }
}

trait Fingerprint {
    fn fingerprint(&self, f: &mut Fingerprinter);
}

impl Fingerprint for bool {
    #[inline]
    fn fingerprint(&self, f: &mut Fingerprinter) {
        f.write_u64(u64::from(*self));
    }
}

impl Fingerprint for i64 {
    #[inline]
    fn fingerprint(&self, f: &mut Fingerprinter) {
        f.write_u64(*self as u64);
    }
}

impl Fingerprint for f64 {
    #[inline]
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let bits = if *self == 0.0 {
            0
        } else if self.is_nan() {
            f64::NAN.to_bits()
        } else {
            self.to_bits()
        };
        f.write_u64(bits);
    }
}

impl Fingerprint for String {
    #[inline]
    fn fingerprint(&self, f: &mut Fingerprinter) {
        f.write_bytes(self.as_bytes());
    }
}

impl Fingerprint for MediaSource {
    #[inline]
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let MediaSource { url } = self;
        url.fingerprint(f);
    }
}

impl Fingerprint for CalendarDate {
    #[inline]
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let CalendarDate { year, month, day } = self;
        year.fingerprint(f);
        month.fingerprint(f);
        day.fingerprint(f);
    }
}

impl<T: Fingerprint> Fingerprint for Vec<T> {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        f.write_u64(self.len() as u64);
        for item in self {
            item.fingerprint(f);
        }
    }
}

impl Fingerprint for Tag {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let Tag { name } = self;
        name.fingerprint(f);
    }
}

impl Fingerprint for WatchStatus {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        f.write_u64(match self {
            WatchStatus::Want => 0,
            WatchStatus::Watching => 1,
            WatchStatus::Watched => 2,
            WatchStatus::Dropped => 3,
            WatchStatus::Unmarked => 4,
        });
    }
}

impl Fingerprint for Score {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        f.write_u64(match self {
            Score::Unrated => 0,
            Score::One => 1,
            Score::Two => 2,
            Score::Three => 3,
            Score::Four => 4,
            Score::Five => 5,
            Score::Six => 6,
            Score::Seven => 7,
            Score::Eight => 8,
            Score::Nine => 9,
            Score::Ten => 10,
        });
    }
}

impl Fingerprint for SyncTargets {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        f.write_u64(match self {
            SyncTargets::Local => 0,
            SyncTargets::Dandanplay => 1,
            SyncTargets::Bangumi => 2,
            SyncTargets::Both => 3,
        });
    }
}

impl Fingerprint for Show {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let Show {
            id,
            title,
            poster,
            poster_thumb,
            backdrop,
            logo,
            episodes,
            watched,
            rating,
            movie,
            premiere,
            has_premiere,
            tags,
            summary,
            status,
        } = self;
        id.fingerprint(f);
        title.fingerprint(f);
        poster.fingerprint(f);
        poster_thumb.fingerprint(f);
        backdrop.fingerprint(f);
        logo.fingerprint(f);
        episodes.fingerprint(f);
        watched.fingerprint(f);
        rating.fingerprint(f);
        movie.fingerprint(f);
        premiere.fingerprint(f);
        has_premiere.fingerprint(f);
        tags.fingerprint(f);
        summary.fingerprint(f);
        status.fingerprint(f);
    }
}

impl Fingerprint for Watching {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let Watching {
            id,
            title,
            still,
            episode,
            chapter,
            left,
            progress,
        } = self;
        id.fingerprint(f);
        title.fingerprint(f);
        still.fingerprint(f);
        episode.fingerprint(f);
        chapter.fingerprint(f);
        left.fingerprint(f);
        progress.fingerprint(f);
    }
}

impl Fingerprint for WatchHistoryItem {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let WatchHistoryItem {
            url,
            work_id,
            title,
            chapter,
            still,
            left,
            progress,
            watched_at,
        } = self;
        url.fingerprint(f);
        work_id.fingerprint(f);
        title.fingerprint(f);
        chapter.fingerprint(f);
        still.fingerprint(f);
        left.fingerprint(f);
        progress.fingerprint(f);
        watched_at.fingerprint(f);
    }
}

impl Fingerprint for Airing {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let Airing {
            id,
            title,
            poster,
            aired,
        } = self;
        id.fingerprint(f);
        title.fingerprint(f);
        poster.fingerprint(f);
        aired.fingerprint(f);
    }
}

impl Fingerprint for AiringGroup {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let AiringGroup {
            time,
            aired,
            shows,
            width,
            at,
            span,
        } = self;
        time.fingerprint(f);
        aired.fingerprint(f);
        shows.fingerprint(f);
        width.fingerprint(f);
        at.fingerprint(f);
        span.fingerprint(f);
    }
}

impl Fingerprint for TimelineBreak {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let TimelineBreak { after, at } = self;
        after.fingerprint(f);
        at.fingerprint(f);
    }
}

impl Fingerprint for Broadcast {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let Broadcast {
            id,
            title,
            poster,
            time,
            timed,
            episode,
            aired,
            tonight,
        } = self;
        id.fingerprint(f);
        title.fingerprint(f);
        poster.fingerprint(f);
        time.fingerprint(f);
        timed.fingerprint(f);
        episode.fingerprint(f);
        aired.fingerprint(f);
        tonight.fingerprint(f);
    }
}

impl Fingerprint for BroadcastDay {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let BroadcastDay {
            id,
            date,
            count,
            today,
            tomorrow,
            day_after,
            shows,
            preview,
            remaining,
        } = self;
        id.fingerprint(f);
        date.fingerprint(f);
        count.fingerprint(f);
        today.fingerprint(f);
        tomorrow.fingerprint(f);
        day_after.fingerprint(f);
        shows.fingerprint(f);
        preview.fingerprint(f);
        remaining.fingerprint(f);
    }
}

impl Fingerprint for EpisodeTitle {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        match self {
            EpisodeTitle::Content { label } => {
                f.write_u64(0);
                label.fingerprint(f);
            }
            EpisodeTitle::Plain { number } => {
                f.write_u64(1);
                number.fingerprint(f);
            }
            EpisodeTitle::Start { number } => {
                f.write_u64(2);
                number.fingerprint(f);
            }
            EpisodeTitle::Continue { number } => {
                f.write_u64(3);
                number.fingerprint(f);
            }
        }
    }
}

impl Fingerprint for EpisodeNote {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        match self {
            EpisodeNote::Left { minutes } => {
                f.write_u64(0);
                minutes.fingerprint(f);
            }
            EpisodeNote::Length { minutes } => {
                f.write_u64(1);
                minutes.fingerprint(f);
            }
            EpisodeNote::Unwatched => f.write_u64(2),
            EpisodeNote::Missing => f.write_u64(3),
            EpisodeNote::Collection => f.write_u64(4),
            EpisodeNote::File => f.write_u64(5),
        }
    }
}

impl Fingerprint for EpisodeCaption {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        match self {
            EpisodeCaption::Left { minutes } => {
                f.write_u64(0);
                minutes.fingerprint(f);
            }
            EpisodeCaption::LeftWatched { minutes } => {
                f.write_u64(1);
                minutes.fingerprint(f);
            }
            EpisodeCaption::Length { minutes } => {
                f.write_u64(2);
                minutes.fingerprint(f);
            }
            EpisodeCaption::LengthWatched { minutes } => {
                f.write_u64(3);
                minutes.fingerprint(f);
            }
            EpisodeCaption::Unwatched => f.write_u64(4),
            EpisodeCaption::UnwatchedWatched => f.write_u64(5),
            EpisodeCaption::Missing => f.write_u64(6),
            EpisodeCaption::MissingWatched => f.write_u64(7),
            EpisodeCaption::Collection => f.write_u64(8),
            EpisodeCaption::CollectionWatched => f.write_u64(9),
            EpisodeCaption::File => f.write_u64(10),
            EpisodeCaption::FileWatched => f.write_u64(11),
        }
    }
}

impl Fingerprint for Episode {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let Episode {
            id,
            number,
            season,
            title,
            note,
            caption,
            pictured,
            still,
            numeral,
            season_marker,
            watched,
            next,
            progress,
        } = self;
        id.fingerprint(f);
        number.fingerprint(f);
        season.fingerprint(f);
        title.fingerprint(f);
        note.fingerprint(f);
        caption.fingerprint(f);
        pictured.fingerprint(f);
        still.fingerprint(f);
        numeral.fingerprint(f);
        season_marker.fingerprint(f);
        watched.fingerprint(f);
        next.fingerprint(f);
        progress.fingerprint(f);
    }
}

impl Fingerprint for NextAction {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        match self {
            NextAction::Start => f.write_u64(0),
            NextAction::Resume => f.write_u64(1),
            NextAction::Continue { episode } => {
                f.write_u64(2);
                episode.fingerprint(f);
            }
        }
    }
}

impl Fingerprint for BackTo {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        f.write_u64(match self {
            BackTo::Home => 0,
            BackTo::Schedule => 1,
            BackTo::Library => 2,
            BackTo::Search => 3,
        });
    }
}

impl Fingerprint for SeasonSource {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        f.write_u64(match self {
            SeasonSource::Dandanplay => 0,
            SeasonSource::Bangumi => 1,
        });
    }
}

impl Fingerprint for SeasonChoice {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let SeasonChoice { id, title, number } = self;
        id.fingerprint(f);
        title.fingerprint(f);
        number.fingerprint(f);
    }
}

impl Fingerprint for EpisodeFilter {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        f.write_u64(match self {
            EpisodeFilter::All => 0,
            EpisodeFilter::Available => 1,
            EpisodeFilter::Unwatched => 2,
            EpisodeFilter::Watched => 3,
        });
    }
}

impl Fingerprint for EpisodeSort {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        f.write_u64(match self {
            EpisodeSort::Ascending => 0,
            EpisodeSort::Descending => 1,
        });
    }
}

impl Fingerprint for MappingProvider {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        f.write_u64(match self {
            MappingProvider::Bangumi => 0,
            MappingProvider::Dandanplay => 1,
        });
    }
}

impl Fingerprint for MappingKind {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        f.write_u64(match self {
            MappingKind::Subject => 0,
            MappingKind::Episode => 1,
        });
    }
}

impl Fingerprint for MappingRelation {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        f.write_u64(match self {
            MappingRelation::Related => 0,
            MappingRelation::Exact => 1,
            MappingRelation::PartOf => 2,
            MappingRelation::Contains => 3,
        });
    }
}

impl Fingerprint for MappingTarget {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let MappingTarget { id, title } = self;
        id.fingerprint(f);
        title.fingerprint(f);
    }
}

impl Fingerprint for MappingRow {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let MappingRow {
            id,
            provider,
            kind,
            reference,
            title,
            relation,
            confirmed,
        } = self;
        id.fingerprint(f);
        provider.fingerprint(f);
        kind.fingerprint(f);
        reference.fingerprint(f);
        title.fingerprint(f);
        relation.fingerprint(f);
        confirmed.fingerprint(f);
    }
}

impl Fingerprint for MappingCandidate {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let MappingCandidate { id, title, date } = self;
        id.fingerprint(f);
        title.fingerprint(f);
        date.fingerprint(f);
    }
}

impl Fingerprint for Review {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let Review {
            id,
            author,
            avatar,
            text,
            rating,
            updated,
        } = self;
        id.fingerprint(f);
        author.fingerprint(f);
        avatar.fingerprint(f);
        text.fingerprint(f);
        rating.fingerprint(f);
        updated.fingerprint(f);
    }
}

#[inline]
fn digest(value: &impl Fingerprint) -> (u64, u64) {
    let mut f = Fingerprinter::new();
    value.fingerprint(&mut f);
    f.finish()
}

pub(crate) struct DirtyTracker {
    fingerprints: [(u64, u64); FIELD_COUNT],
    latched: [bool; FIELD_COUNT],
}

impl DirtyTracker {
    pub(crate) fn new(state: &State) -> Self {
        let mut tracker = Self {
            fingerprints: [(0, 0); FIELD_COUNT],
            latched: [false; FIELD_COUNT],
        };
        tracker.visit(state, true);
        tracker
    }

    pub(crate) fn sync(&mut self, state: &State) {
        self.visit(state, false);
    }

    pub(crate) fn take(&mut self, state: &State) -> Vec<usize> {
        self.sync(state);
        let mut out = Vec::new();
        for (index, dirty) in self.latched.iter_mut().enumerate() {
            if *dirty {
                *dirty = false;
                out.push(index);
            }
        }
        out
    }

    fn visit(&mut self, state: &State, init: bool) {
        let State {
            signed_in,
            bangumi_signed_in,
            season_source,
            can_choose_season_source,
            loading,
            error,
            season_label,
            has_stage,
            has_airing,
            today,
            stage,
            also,
            airing,
            breaks,
            now_at,
            track_width,
            track_wide,
            now,
            aired_count,
            later_count,
            week,
            selected_day,
            calendar_rows_ready,
            opened_from_schedule,
            opened,
            hero_id,
            view_generation,
            show,
            detail_wash_ready,
            detail_body_ready,
            detail_actions_ready,
            detail_film_ready,
            details_loading,
            details_failed,
            details_error,
            seasons,
            selected_season,
            selected_season_title,
            episodes,
            episode_list_open,
            episode_filter,
            episode_sort,
            has_seasons,
            listed_episodes,
            has_listed_episodes,
            episode_jump_target,
            episode_jump_seq,
            episode_jump_error,
            first_episode,
            last_episode,
            next_episode,
            next,
            back,
            comments,
            comments_loading,
            has_comments,
            comments_source,
            comments_error,
            my_score,
            can_rate,
            fine_scores,
            can_review,
            sync_targets,
            syncing,
            sync_note,
            status_open,
            comments_open,
            rating_open,
            review_open,
            review_loading,
            review_saving,
            review_text,
            review_error,
            episode_marking,
            hover_glow,
            can_map,
            mapping_open,
            mapping_targets,
            mapping_target,
            mapping_movie,
            mapping_episode,
            mapping_rows,
            mapping_error,
            mapping_searching,
            mapping_has_results,
            mapping_results,
            watch_history_open,
            has_watch_history,
            watch_history_count,
            watch_history,
        } = state;

        macro_rules! check {
            ($idx:expr, $field:expr) => {{
                let fp = digest($field);
                let slot = &mut self.fingerprints[$idx];
                if init {
                    *slot = fp;
                } else if *slot != fp {
                    *slot = fp;
                    self.latched[$idx] = true;
                }
            }};
        }

        check!(field_index::SIGNED_IN, signed_in);
        check!(field_index::BANGUMI_SIGNED_IN, bangumi_signed_in);
        check!(field_index::SEASON_SOURCE, season_source);
        check!(
            field_index::CAN_CHOOSE_SEASON_SOURCE,
            can_choose_season_source
        );
        check!(field_index::LOADING, loading);
        check!(field_index::ERROR, error);
        check!(field_index::SEASON_LABEL, season_label);
        check!(field_index::HAS_STAGE, has_stage);
        check!(field_index::HAS_AIRING, has_airing);
        check!(field_index::TODAY, today);
        check!(field_index::STAGE, stage);
        check!(field_index::ALSO, also);
        check!(field_index::AIRING, airing);
        check!(field_index::BREAKS, breaks);
        check!(field_index::NOW_AT, now_at);
        check!(field_index::TRACK_WIDTH, track_width);
        check!(field_index::TRACK_WIDE, track_wide);
        check!(field_index::NOW, now);
        check!(field_index::AIRED_COUNT, aired_count);
        check!(field_index::LATER_COUNT, later_count);
        check!(field_index::WEEK, week);
        check!(field_index::SELECTED_DAY, selected_day);
        check!(field_index::CALENDAR_ROWS_READY, calendar_rows_ready);
        check!(field_index::OPENED_FROM_SCHEDULE, opened_from_schedule);
        check!(field_index::OPENED, opened);
        check!(field_index::HERO_ID, hero_id);
        check!(field_index::VIEW_GENERATION, view_generation);
        check!(field_index::SHOW, show);
        check!(field_index::DETAIL_WASH_READY, detail_wash_ready);
        check!(field_index::DETAIL_BODY_READY, detail_body_ready);
        check!(field_index::DETAIL_ACTIONS_READY, detail_actions_ready);
        check!(field_index::DETAIL_FILM_READY, detail_film_ready);
        check!(field_index::DETAILS_LOADING, details_loading);
        check!(field_index::DETAILS_FAILED, details_failed);
        check!(field_index::DETAILS_ERROR, details_error);
        check!(field_index::SEASONS, seasons);
        check!(field_index::SELECTED_SEASON, selected_season);
        check!(field_index::SELECTED_SEASON_TITLE, selected_season_title);
        check!(field_index::EPISODES, episodes);
        check!(field_index::EPISODE_LIST_OPEN, episode_list_open);
        check!(field_index::EPISODE_FILTER, episode_filter);
        check!(field_index::EPISODE_SORT, episode_sort);
        check!(field_index::HAS_SEASONS, has_seasons);
        check!(field_index::LISTED_EPISODES, listed_episodes);
        check!(field_index::HAS_LISTED_EPISODES, has_listed_episodes);
        check!(field_index::EPISODE_JUMP_TARGET, episode_jump_target);
        check!(field_index::EPISODE_JUMP_SEQ, episode_jump_seq);
        check!(field_index::EPISODE_JUMP_ERROR, episode_jump_error);
        check!(field_index::FIRST_EPISODE, first_episode);
        check!(field_index::LAST_EPISODE, last_episode);
        check!(field_index::NEXT_EPISODE, next_episode);
        check!(field_index::NEXT, next);
        check!(field_index::BACK, back);
        check!(field_index::COMMENTS, comments);
        check!(field_index::COMMENTS_LOADING, comments_loading);
        check!(field_index::HAS_COMMENTS, has_comments);
        check!(field_index::COMMENTS_SOURCE, comments_source);
        check!(field_index::COMMENTS_ERROR, comments_error);
        check!(field_index::MY_SCORE, my_score);
        check!(field_index::CAN_RATE, can_rate);
        check!(field_index::FINE_SCORES, fine_scores);
        check!(field_index::CAN_REVIEW, can_review);
        check!(field_index::SYNC_TARGETS, sync_targets);
        check!(field_index::SYNCING, syncing);
        check!(field_index::SYNC_NOTE, sync_note);
        check!(field_index::STATUS_OPEN, status_open);
        check!(field_index::COMMENTS_OPEN, comments_open);
        check!(field_index::RATING_OPEN, rating_open);
        check!(field_index::REVIEW_OPEN, review_open);
        check!(field_index::REVIEW_LOADING, review_loading);
        check!(field_index::REVIEW_SAVING, review_saving);
        check!(field_index::REVIEW_TEXT, review_text);
        check!(field_index::REVIEW_ERROR, review_error);
        check!(field_index::EPISODE_MARKING, episode_marking);
        check!(field_index::HOVER_GLOW, hover_glow);
        check!(field_index::CAN_MAP, can_map);
        check!(field_index::MAPPING_OPEN, mapping_open);
        check!(field_index::MAPPING_TARGETS, mapping_targets);
        check!(field_index::MAPPING_TARGET, mapping_target);
        check!(field_index::MAPPING_MOVIE, mapping_movie);
        check!(field_index::MAPPING_EPISODE, mapping_episode);
        check!(field_index::MAPPING_ROWS, mapping_rows);
        check!(field_index::MAPPING_ERROR, mapping_error);
        check!(field_index::MAPPING_SEARCHING, mapping_searching);
        check!(field_index::MAPPING_HAS_RESULTS, mapping_has_results);
        check!(field_index::MAPPING_RESULTS, mapping_results);
        check!(field_index::WATCH_HISTORY_OPEN, watch_history_open);
        check!(field_index::HAS_WATCH_HISTORY, has_watch_history);
        check!(field_index::WATCH_HISTORY_COUNT, watch_history_count);
        check!(field_index::WATCH_HISTORY, watch_history);
    }
}
