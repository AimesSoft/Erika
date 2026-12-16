//! Compile-time exhaustive dirty-field tracking for [`library::State`].

use bern::media::MediaSource;
use erika_library_protocol::library::{
    CatalogBinding, CatalogDanmaku, CatalogDecision, CatalogItem, CatalogKind, CatalogMapping,
    CatalogProvider, CatalogReceipt, CatalogReference, CatalogRelation, FileNote, LibraryCrumb,
    LibraryDir, LibraryFile, LibraryFolder, LibraryNotice, LibraryPoster, LibrarySourceRow,
    MatchNote, MatchRow, MatchSeason, MatchWork, Matching, SourceContent, SourceStatus, State,
    field_index,
};

const FIELD_COUNT: usize = 29;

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

impl<T: Fingerprint> Fingerprint for Option<T> {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        match self {
            None => f.write_u64(0),
            Some(value) => {
                f.write_u64(1);
                value.fingerprint(f);
            }
        }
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

impl Fingerprint for LibraryPoster {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let LibraryPoster {
            id,
            title,
            poster,
            initial,
            episodes,
            watched,
            rating,
            progress,
            watching,
            movie,
        } = self;
        id.fingerprint(f);
        title.fingerprint(f);
        poster.fingerprint(f);
        initial.fingerprint(f);
        episodes.fingerprint(f);
        watched.fingerprint(f);
        rating.fingerprint(f);
        progress.fingerprint(f);
        watching.fingerprint(f);
        movie.fingerprint(f);
    }
}

impl Fingerprint for SourceContent {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        f.write_u64(match self {
            SourceContent::Anime => 0,
            SourceContent::Series => 1,
            SourceContent::Movie => 2,
        });
    }
}

impl Fingerprint for SourceStatus {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        match self {
            SourceStatus::Ready { files } => {
                f.write_u64(0);
                files.fingerprint(f);
            }
            SourceStatus::Scanning { done, total } => {
                f.write_u64(1);
                done.fingerprint(f);
                total.fingerprint(f);
            }
            SourceStatus::Matching { done, total } => {
                f.write_u64(2);
                done.fingerprint(f);
                total.fingerprint(f);
            }
            SourceStatus::Missing => f.write_u64(3),
            SourceStatus::Offline => f.write_u64(4),
        }
    }
}

impl Fingerprint for LibrarySourceRow {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let LibrarySourceRow {
            id,
            shared,
            dandanplay,
            name,
            content,
            location,
            status,
            unmatched,
        } = self;
        id.fingerprint(f);
        shared.fingerprint(f);
        dandanplay.fingerprint(f);
        name.fingerprint(f);
        content.fingerprint(f);
        location.fingerprint(f);
        status.fingerprint(f);
        unmatched.fingerprint(f);
    }
}

impl Fingerprint for FileNote {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        match self {
            FileNote::Content { title } => {
                f.write_u64(0);
                title.fingerprint(f);
            }
            FileNote::Matched { anime, episode } => {
                f.write_u64(1);
                anime.fingerprint(f);
                episode.fingerprint(f);
            }
            FileNote::Manual { anime, episode } => {
                f.write_u64(2);
                anime.fingerprint(f);
                episode.fingerprint(f);
            }
            FileNote::Unmatched => f.write_u64(3),
            FileNote::Unreadable => f.write_u64(4),
        }
    }
}

impl Fingerprint for LibraryFile {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let LibraryFile {
            key,
            show,
            name,
            note,
            matched,
            readable,
            place,
        } = self;
        key.fingerprint(f);
        show.fingerprint(f);
        name.fingerprint(f);
        note.fingerprint(f);
        matched.fingerprint(f);
        readable.fingerprint(f);
        place.fingerprint(f);
    }
}

impl Fingerprint for LibraryDir {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let LibraryDir {
            name,
            files,
            unmatched,
        } = self;
        name.fingerprint(f);
        files.fingerprint(f);
        unmatched.fingerprint(f);
    }
}

impl Fingerprint for LibraryCrumb {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let LibraryCrumb { depth, name } = self;
        depth.fingerprint(f);
        name.fingerprint(f);
    }
}

impl Fingerprint for LibraryFolder {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let LibraryFolder {
            source,
            shared,
            dandanplay,
            content,
            title,
            location,
            crumbs,
            dirs,
            files,
            can_batch,
            empty,
            missing,
        } = self;
        source.fingerprint(f);
        shared.fingerprint(f);
        dandanplay.fingerprint(f);
        content.fingerprint(f);
        title.fingerprint(f);
        location.fingerprint(f);
        crumbs.fingerprint(f);
        dirs.fingerprint(f);
        files.fingerprint(f);
        can_batch.fingerprint(f);
        empty.fingerprint(f);
        missing.fingerprint(f);
    }
}

impl Fingerprint for MatchNote {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        match self {
            MatchNote::Now { title } => {
                f.write_u64(0);
                title.fingerprint(f);
            }
            MatchNote::Invalid { reason } => {
                f.write_u64(1);
                reason.fingerprint(f);
            }
            MatchNote::Unmatched => f.write_u64(2),
            MatchNote::Twin => f.write_u64(3),
            MatchNote::Unreadable => f.write_u64(4),
        }
    }
}

impl Fingerprint for MatchRow {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let MatchRow {
            key,
            name,
            on,
            assignment,
            destination,
            editing,
            note,
            odd,
        } = self;
        key.fingerprint(f);
        name.fingerprint(f);
        on.fingerprint(f);
        assignment.fingerprint(f);
        destination.fingerprint(f);
        editing.fingerprint(f);
        note.fingerprint(f);
        odd.fingerprint(f);
    }
}

impl Fingerprint for MatchWork {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let MatchWork {
            id,
            title,
            detail,
            chosen,
        } = self;
        id.fingerprint(f);
        title.fingerprint(f);
        detail.fingerprint(f);
        chosen.fingerprint(f);
    }
}

impl Fingerprint for MatchSeason {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let MatchSeason { id, title } = self;
        id.fingerprint(f);
        title.fingerprint(f);
    }
}

impl Fingerprint for Matching {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let Matching {
            open,
            single,
            place,
            work,
            title,
            movie,
            seasons,
            season,
            loading,
            error,
            by_order,
            start,
            lowest,
            align_to,
            rows,
            shown,
            odd_only,
            all_count,
            odd_count,
            on_count,
            skipped_count,
            bad_count,
            ready,
            linked,
            results,
            searching,
            search_failed,
        } = self;
        open.fingerprint(f);
        single.fingerprint(f);
        place.fingerprint(f);
        work.fingerprint(f);
        title.fingerprint(f);
        movie.fingerprint(f);
        seasons.fingerprint(f);
        season.fingerprint(f);
        loading.fingerprint(f);
        error.fingerprint(f);
        by_order.fingerprint(f);
        start.fingerprint(f);
        lowest.fingerprint(f);
        align_to.fingerprint(f);
        rows.fingerprint(f);
        shown.fingerprint(f);
        odd_only.fingerprint(f);
        all_count.fingerprint(f);
        odd_count.fingerprint(f);
        on_count.fingerprint(f);
        skipped_count.fingerprint(f);
        bad_count.fingerprint(f);
        ready.fingerprint(f);
        linked.fingerprint(f);
        results.fingerprint(f);
        searching.fingerprint(f);
        search_failed.fingerprint(f);
    }
}

impl Fingerprint for LibraryNotice {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        match self {
            LibraryNotice::Failed { reason } => {
                f.write_u64(0);
                reason.fingerprint(f);
            }
            LibraryNotice::Matched { count, title } => {
                f.write_u64(1);
                count.fingerprint(f);
                title.fingerprint(f);
            }
            LibraryNotice::Unlinked => f.write_u64(2),
            LibraryNotice::MatchFailed => f.write_u64(3),
            LibraryNotice::Scanned {
                name,
                files,
                unmatched,
            } => {
                f.write_u64(4);
                name.fingerprint(f);
                files.fingerprint(f);
                unmatched.fingerprint(f);
            }
            LibraryNotice::Retyped { name, content } => {
                f.write_u64(5);
                name.fingerprint(f);
                content.fingerprint(f);
            }
            LibraryNotice::FolderUnreadable => f.write_u64(6),
            LibraryNotice::CannotScan => f.write_u64(7),
            LibraryNotice::Removed { name } => {
                f.write_u64(8);
                name.fingerprint(f);
            }
        }
    }
}

impl Fingerprint for CatalogKind {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        f.write_u64(match self {
            CatalogKind::Tv => 0,
            CatalogKind::Movie => 1,
            CatalogKind::Season => 2,
            CatalogKind::Episode => 3,
            CatalogKind::Subject => 4,
            CatalogKind::Item => 5,
        });
    }
}

impl Fingerprint for CatalogProvider {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        f.write_u64(match self {
            CatalogProvider::Tmdb => 0,
            CatalogProvider::Dandanplay => 1,
            CatalogProvider::Bangumi => 2,
            CatalogProvider::Misaka => 3,
            CatalogProvider::Jellyfin => 4,
        });
    }
}

impl Fingerprint for CatalogRelation {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        f.write_u64(match self {
            CatalogRelation::Exact => 0,
            CatalogRelation::PartOf => 1,
            CatalogRelation::Contains => 2,
            CatalogRelation::Related => 3,
        });
    }
}

impl Fingerprint for CatalogDecision {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        f.write_u64(match self {
            CatalogDecision::Auto => 0,
            CatalogDecision::Manual => 1,
            CatalogDecision::Blocked => 2,
        });
    }
}

impl Fingerprint for CatalogReference {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let CatalogReference {
            provider,
            scope,
            kind,
            id,
        } = self;
        provider.fingerprint(f);
        scope.fingerprint(f);
        kind.fingerprint(f);
        id.fingerprint(f);
    }
}

impl Fingerprint for CatalogItem {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let CatalogItem {
            media,
            start_seconds,
            end_seconds,
        } = self;
        media.fingerprint(f);
        start_seconds.fingerprint(f);
        end_seconds.fingerprint(f);
    }
}

impl Fingerprint for CatalogBinding {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let CatalogBinding {
            file,
            revision,
            decision,
            items,
            evidence,
        } = self;
        file.fingerprint(f);
        revision.fingerprint(f);
        decision.fingerprint(f);
        items.fingerprint(f);
        evidence.fingerprint(f);
    }
}

impl Fingerprint for CatalogDanmaku {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let CatalogDanmaku {
            file,
            revision,
            reference,
            media,
            manual,
            fingerprint_verified,
            shift_seconds,
            user_shift_seconds,
        } = self;
        file.fingerprint(f);
        revision.fingerprint(f);
        reference.fingerprint(f);
        media.fingerprint(f);
        manual.fingerprint(f);
        fingerprint_verified.fingerprint(f);
        shift_seconds.fingerprint(f);
        user_shift_seconds.fingerprint(f);
    }
}

impl Fingerprint for CatalogMapping {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let CatalogMapping {
            media,
            reference,
            relation,
            coverage,
            evidence,
            confirmed,
            manual,
            revision,
        } = self;
        media.fingerprint(f);
        reference.fingerprint(f);
        relation.fingerprint(f);
        coverage.fingerprint(f);
        evidence.fingerprint(f);
        confirmed.fingerprint(f);
        manual.fingerprint(f);
        revision.fingerprint(f);
    }
}

impl Fingerprint for CatalogReceipt {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let CatalogReceipt {
            request,
            change,
            preview,
            bindings,
            danmaku,
            mappings,
        } = self;
        request.fingerprint(f);
        change.fingerprint(f);
        preview.fingerprint(f);
        bindings.fingerprint(f);
        danmaku.fingerprint(f);
        mappings.fingerprint(f);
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
            shared_prompt,
            shared_connecting,
            shared_error,
            remote_prompt,
            remote_connecting,
            remote_error,
            remote_editing,
            remote_name,
            remote_address,
            remote_has_token,
            remote_saved,
            posters,
            browse_revision,
            recent,
            has_recent,
            opened,
            show,
            sources,
            has_sources,
            several_sources,
            unmatched,
            unmatched_count,
            browsing,
            folder,
            matching,
            notice,
            has_notice,
            notice_revision,
            catalog_result,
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

        check!(field_index::SHARED_PROMPT, shared_prompt);
        check!(field_index::SHARED_CONNECTING, shared_connecting);
        check!(field_index::SHARED_ERROR, shared_error);
        check!(field_index::REMOTE_PROMPT, remote_prompt);
        check!(field_index::REMOTE_CONNECTING, remote_connecting);
        check!(field_index::REMOTE_ERROR, remote_error);
        check!(field_index::REMOTE_EDITING, remote_editing);
        check!(field_index::REMOTE_NAME, remote_name);
        check!(field_index::REMOTE_ADDRESS, remote_address);
        check!(field_index::REMOTE_HAS_TOKEN, remote_has_token);
        check!(field_index::REMOTE_SAVED, remote_saved);
        check!(field_index::POSTERS, posters);
        check!(field_index::BROWSE_REVISION, browse_revision);
        check!(field_index::RECENT, recent);
        check!(field_index::HAS_RECENT, has_recent);
        check!(field_index::OPENED, opened);
        check!(field_index::SHOW, show);
        check!(field_index::SOURCES, sources);
        check!(field_index::HAS_SOURCES, has_sources);
        check!(field_index::SEVERAL_SOURCES, several_sources);
        check!(field_index::UNMATCHED, unmatched);
        check!(field_index::UNMATCHED_COUNT, unmatched_count);
        check!(field_index::BROWSING, browsing);
        check!(field_index::FOLDER, folder);
        check!(field_index::MATCHING, matching);
        check!(field_index::NOTICE, notice);
        check!(field_index::HAS_NOTICE, has_notice);
        check!(field_index::NOTICE_REVISION, notice_revision);
        check!(field_index::CATALOG_RESULT, catalog_result);
    }
}
