//! Compile-time exhaustive dirty-field tracking for [`downloads::State`].

use erika_downloads_protocol::downloads::{
    AddProblem, AddSheet, DataSize, DownloadNotice, DownloadTab, DownloadTask, DownloadVideo,
    PreviewFile, SavePlace, State, field_index,
};

const FIELD_COUNT: usize = 16;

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

impl Fingerprint for DownloadTab {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        f.write_u64(match self {
            DownloadTab::Active => 0,
            DownloadTab::Completed => 1,
        });
    }
}

impl Fingerprint for DataSize {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        match self {
            DataSize::Unknown => f.write_u64(0),
            DataSize::Kilobytes { kilobytes } => {
                f.write_u64(1);
                kilobytes.fingerprint(f);
            }
            DataSize::Megabytes { megabytes } => {
                f.write_u64(2);
                megabytes.fingerprint(f);
            }
            DataSize::Gigabytes { gigabytes } => {
                f.write_u64(3);
                gigabytes.fingerprint(f);
            }
        }
    }
}

impl Fingerprint for DownloadVideo {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let DownloadVideo { index, name } = self;
        index.fingerprint(f);
        name.fingerprint(f);
    }
}

impl Fingerprint for DownloadTask {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let DownloadTask {
            id,
            title,
            fetching,
            size,
            progress,
            percent,
            speed,
            upload,
            running,
            completed,
            failed,
            error,
            first,
            videos,
            playable,
            single,
            first_video,
            folder,
            scheduled,
            waiting_schedule,
            schedule_start,
            schedule_stop,
        } = self;
        id.fingerprint(f);
        title.fingerprint(f);
        fetching.fingerprint(f);
        size.fingerprint(f);
        progress.fingerprint(f);
        percent.fingerprint(f);
        speed.fingerprint(f);
        upload.fingerprint(f);
        running.fingerprint(f);
        completed.fingerprint(f);
        failed.fingerprint(f);
        error.fingerprint(f);
        first.fingerprint(f);
        videos.fingerprint(f);
        playable.fingerprint(f);
        single.fingerprint(f);
        first_video.fingerprint(f);
        folder.fingerprint(f);
        scheduled.fingerprint(f);
        waiting_schedule.fingerprint(f);
        schedule_start.fingerprint(f);
        schedule_stop.fingerprint(f);
    }
}

impl Fingerprint for PreviewFile {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let PreviewFile { index, name, size } = self;
        index.fingerprint(f);
        name.fingerprint(f);
        size.fingerprint(f);
    }
}

impl Fingerprint for SavePlace {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let SavePlace {
            id,
            name,
            path,
            chosen,
        } = self;
        id.fingerprint(f);
        name.fingerprint(f);
        path.fingerprint(f);
        chosen.fingerprint(f);
    }
}

impl Fingerprint for AddProblem {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        match self {
            AddProblem::Empty => f.write_u64(0),
            AddProblem::NotMagnet => f.write_u64(1),
            AddProblem::Unreadable { detail } => {
                f.write_u64(2);
                detail.fingerprint(f);
            }
            AddProblem::Failed { detail } => {
                f.write_u64(3);
                detail.fingerprint(f);
            }
            AddProblem::Unavailable => f.write_u64(4),
        }
    }
}

impl Fingerprint for AddSheet {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        let AddSheet {
            open,
            reading,
            read,
            name,
            size,
            file_count,
            files,
            more_files,
            folder_name,
            place,
            places,
            has_places,
            own_folder,
            scheduled,
            schedule_start,
            schedule_stop_enabled,
            schedule_stop,
            problem,
        } = self;
        open.fingerprint(f);
        reading.fingerprint(f);
        read.fingerprint(f);
        name.fingerprint(f);
        size.fingerprint(f);
        file_count.fingerprint(f);
        files.fingerprint(f);
        more_files.fingerprint(f);
        folder_name.fingerprint(f);
        place.fingerprint(f);
        places.fingerprint(f);
        has_places.fingerprint(f);
        own_folder.fingerprint(f);
        scheduled.fingerprint(f);
        schedule_start.fingerprint(f);
        schedule_stop_enabled.fingerprint(f);
        schedule_stop.fingerprint(f);
        problem.fingerprint(f);
    }
}

impl Fingerprint for DownloadNotice {
    fn fingerprint(&self, f: &mut Fingerprinter) {
        match self {
            DownloadNotice::Finished { title } => {
                f.write_u64(0);
                title.fingerprint(f);
            }
            DownloadNotice::Added => f.write_u64(1),
            DownloadNotice::Scheduled { time } => {
                f.write_u64(10);
                time.fingerprint(f);
            }
            DownloadNotice::ScheduleStarted { title } => {
                f.write_u64(11);
                title.fingerprint(f);
            }
            DownloadNotice::SchedulePaused { title } => {
                f.write_u64(12);
                title.fingerprint(f);
            }
            DownloadNotice::ScheduleCleared => f.write_u64(13),
            DownloadNotice::AlreadyExists => f.write_u64(8),
            DownloadNotice::AlreadyCompleted => f.write_u64(9),
            DownloadNotice::Removed => f.write_u64(2),
            DownloadNotice::Deleted => f.write_u64(3),
            DownloadNotice::Paused => f.write_u64(4),
            DownloadNotice::Resumed => f.write_u64(5),
            DownloadNotice::NothingToPlay => f.write_u64(6),
            DownloadNotice::Failed { detail } => {
                f.write_u64(7);
                detail.fingerprint(f);
            }
        }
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
            tab,
            active,
            completed,
            active_count,
            completed_count,
            running,
            available,
            adding,
            deleting,
            deleting_title,
            to_library,
            speed_limit_enabled,
            speed_limit_mbps,
            has_scheduled,
            notice,
            notice_revision,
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

        check!(field_index::TAB, tab);
        check!(field_index::ACTIVE, active);
        check!(field_index::COMPLETED, completed);
        check!(field_index::ACTIVE_COUNT, active_count);
        check!(field_index::COMPLETED_COUNT, completed_count);
        check!(field_index::RUNNING, running);
        check!(field_index::AVAILABLE, available);
        check!(field_index::ADDING, adding);
        check!(field_index::DELETING, deleting);
        check!(field_index::DELETING_TITLE, deleting_title);
        check!(field_index::TO_LIBRARY, to_library);
        check!(field_index::SPEED_LIMIT_ENABLED, speed_limit_enabled);
        check!(field_index::SPEED_LIMIT_MBPS, speed_limit_mbps);
        check!(field_index::HAS_SCHEDULED, has_scheduled);
        check!(field_index::NOTICE, notice);
        check!(field_index::NOTICE_REVISION, notice_revision);
    }
}
