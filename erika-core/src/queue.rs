//! Actual media sources behind the player's episode list.
use super::*;
use std::cmp::Ordering;
use std::path::Path;

#[derive(Clone)]
pub(super) struct Entry {
    pub source: MediaSource,
    pub title: String,
    pub note: PlayingNote,
    pub label: String,
    pub media: Option<erika_catalog::MediaId>,
    pub start: Option<f64>,
    pub end: Option<f64>,
}

fn video(path: &Path) -> bool {
    path.extension().and_then(|s| s.to_str()).is_some_and(|s| {
        [
            "mkv", "mp4", "m4v", "mov", "avi", "webm", "ts", "m2ts", "mpg", "mpeg", "flv", "wmv",
            "ogv",
        ]
        .contains(&s.to_ascii_lowercase().as_str())
    })
}

// Compare digit runs numerically without overflowing on long filenames.
fn natural(a: &str, b: &str) -> Ordering {
    let (a, b) = (a.to_lowercase(), b.to_lowercase());
    let (mut a, mut b) = (a.as_bytes(), b.as_bytes());
    while !a.is_empty() && !b.is_empty() {
        let order = if a[0].is_ascii_digit() && b[0].is_ascii_digit() {
            let (an, bn) = (
                a.iter().take_while(|c| c.is_ascii_digit()).count(),
                b.iter().take_while(|c| c.is_ascii_digit()).count(),
            );
            let (aa, bb) = (&a[..an], &b[..bn]);
            let aa = &aa[aa.iter().take_while(|c| **c == b'0').count()..];
            let bb = &bb[bb.iter().take_while(|c| **c == b'0').count()..];
            a = &a[an..];
            b = &b[bn..];
            aa.len().cmp(&bb.len()).then_with(|| aa.cmp(bb))
        } else {
            let order = a[0].cmp(&b[0]);
            a = &a[1..];
            b = &b[1..];
            order
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    a.len().cmp(&b.len())
}

pub(super) fn folder(path: &Path) -> Result<Vec<Entry>, CommandError> {
    folder_url(&MediaSource::file(path).url)
}

pub(super) fn folder_url(url: &str) -> Result<Vec<Entry>, CommandError> {
    let entries = bern::files::list(url).map_err(|e| match e.code.as_str() {
        "invalid_url" | "not_a_folder" | "unreadable_source" => e,
        _ => CommandError::new("folder_unreadable", e.message),
    })?;
    let mut videos = entries
        .into_iter()
        .filter(|e| !e.folder && video(Path::new(&e.name)))
        .collect::<Vec<_>>();
    videos.sort_by(|a, b| natural(&a.name, &b.name).then_with(|| a.url.cmp(&b.url)));
    Ok(videos
        .into_iter()
        .map(|entry| Entry {
            title: Path::new(&entry.name)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| entry.name.clone()),
            source: MediaSource::new(entry.url),
            note: PlayingNote::LocalFile,
            label: String::new(),
            media: None,
            start: None,
            end: None,
        })
        .collect())
}

impl ErikaEngine {
    fn catalog_queue(&self) -> erika_store::catalog::Result<Vec<Entry>> {
        let Some(file) = self.file else {
            return Ok(Vec::new());
        };
        let Some(binding) = self.db.catalog_binding(file)? else {
            return Ok(Vec::new());
        };
        let Some(item) = binding.items.first() else {
            return Ok(Vec::new());
        };
        let Some(node) = self.db.catalog_node(&item.media)? else {
            return Ok(Vec::new());
        };
        let Some(root) = self.db.catalog_node(&node.root)? else {
            return Ok(Vec::new());
        };
        let mut files = self.db.catalog_files(&root.id)?;
        // A queue plays each content item once. Keep the version already playing
        // when a work has several encodes; the library still exposes all versions.
        files.sort_by_key(|f| f.file != file);
        let mut seen_media = std::collections::HashSet::new();
        let mut seen_files = std::collections::HashSet::new();
        let mut entries = Vec::new();
        for candidate in files {
            if bern::files::file_path(&candidate.url).is_some_and(|p| !p.is_file()) {
                continue;
            }
            let Some(node) = self.db.catalog_node(&candidate.media)? else {
                continue;
            };
            let Some(binding) = self.db.catalog_binding(candidate.file)? else {
                continue;
            };
            let Some(item) = binding.items.iter().find(|i| i.media == node.id) else {
                continue;
            };
            // A partially timed combined release is also indivisible. Reserve
            // all its content IDs together so alternate encodes cannot repeat
            // an episode already contained in this queue entry.
            let combined = !binding.has_item_positions();
            if combined {
                if !seen_files.insert(candidate.file)
                    || binding.items.iter().any(|i| seen_media.contains(&i.media))
                {
                    continue;
                }
                seen_media.extend(binding.items.iter().map(|i| i.media.clone()));
            } else if !seen_media.insert(node.id.clone()) {
                continue;
            }
            let (note, label) = match (node.kind, node.season_number, node.episode_number) {
                (erika_catalog::Kind::Episode, Some(season), Some(episode)) => (
                    crate::catalog_playback::episode_note(season, episode, &node.title),
                    format!("S{season:02}E{episode:02} · {}", node.title),
                ),
                (erika_catalog::Kind::Movie, _, _) => (PlayingNote::Movie, node.title.clone()),
                _ => (
                    PlayingNote::Media {
                        label: node.title.clone(),
                    },
                    node.title.clone(),
                ),
            };
            let source = MediaSource::new(candidate.url);
            let combined_label = self.source_name(&source);
            let entry = Entry {
                label: if combined {
                    combined_label.clone()
                } else {
                    label
                },
                title: root.title.clone(),
                source,
                note: if combined {
                    PlayingNote::Media {
                        label: combined_label,
                    }
                } else {
                    note
                },
                media: (!combined).then_some(node.id),
                start: (!combined).then_some(item.start_seconds).flatten(),
                end: (!combined).then(|| binding.item_end(item)).flatten(),
            };
            entries.push((
                (node.season_number, node.episode_number, candidate.file),
                entry,
            ));
        }
        entries.sort_by_key(|(order, _)| *order);
        Ok(entries.into_iter().map(|(_, entry)| entry).collect())
    }

    pub(super) fn prepare_queue(&mut self, source: &MediaSource) {
        self.queue = match self.catalog_queue() {
            Ok(entries) => entries,
            Err(error) => {
                self.notify(Notice::OperationFailed {
                    reason: error.message,
                });
                Vec::new()
            }
        };
        if self.queue.is_empty() {
            self.queue = bern::files::file_path(&source.url)
                .and_then(|p| p.parent().map(Path::to_path_buf))
                .and_then(|p| folder(&p).ok())
                .unwrap_or_default();
        }
        if !self.queue.iter().any(|e| e.source.url == source.url) {
            self.queue = vec![Entry {
                source: source.clone(),
                title: self.state.title.clone(),
                note: player::source_note(source),
                label: String::new(),
                media: None,
                start: None,
                end: None,
            }];
        }
        self.publish_queue(source);
    }

    pub(super) fn publish_queue(&mut self, source: &MediaSource) {
        let index = self
            .queue
            .iter()
            .position(|e| {
                e.source.url == source.url
                    && e.media
                        .as_ref()
                        .is_none_or(|id| self.media_playing.as_ref() == Some(id))
            })
            .or_else(|| {
                // A gap between known chapters has no current media ID, but
                // must not jump the list back to the file's first chapter.
                self.queue
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| {
                        e.source.url == source.url
                            && e.start.is_some_and(|start| start <= self.state.elapsed)
                    })
                    .max_by(|(_, a), (_, b)| a.start.unwrap().total_cmp(&b.start.unwrap()))
                    .map(|(i, _)| i)
            })
            .or_else(|| self.queue.iter().position(|e| e.source.url == source.url))
            .unwrap_or(0);
        let player = &mut self.state.player;
        player.queue_index = index as i64 + 1;
        player.episodes = self.queue.len() > 1;
        if !player.episodes && player.tab == PlayerTab::Playlist {
            player.tab = PlayerTab::Playback;
        }
        player.has_previous = index > 0;
        player.has_next = index + 1 < self.queue.len();
        player.episode_list = self
            .queue
            .iter()
            .enumerate()
            .map(|(i, entry)| MediaTrack {
                id: i as i64 + 1,
                name: if entry.label.is_empty() {
                    entry.title.clone()
                } else {
                    entry.label.clone()
                },
                external: false,
            })
            .collect();
    }

    pub(super) fn play_queue(&mut self, index: i64, resume: bool) -> Result<(), CommandError> {
        let entry = index
            .checked_sub(1)
            .and_then(|i| self.queue.get(i as usize))
            .cloned()
            .ok_or_else(|| CommandError::new("episode_out_of_range", "播放列表中没有这一集"))?;
        if bern::files::file_path(&entry.source.url).is_some_and(|p| !p.is_file()) {
            return Err(CommandError::new("file_missing", "视频文件已移动或删除"));
        }
        let (file, fingerprint) = self.identify(&entry.source);
        let (start, progress) = if resume {
            self.saved_position(file)
        } else {
            (0.0, 0.0)
        };
        let start = if let Some(begin) = entry.start {
            if start >= begin && entry.end.is_none_or(|end| start < end) {
                start
            } else {
                begin
            }
        } else {
            start
        };
        self.launch_playback(crate::player::PlaybackLaunch {
            title: entry.title,
            subtitle: entry.note,
            still: no_picture(),
            progress,
            source: Some(entry.source),
            start,
            entry: bern::current_entry(),
            file,
            fingerprint,
            recognize: true,
            from_stage: false,
            media_playing: entry.media,
            from_queue: true,
            preserve_start_elapsed: false,
        });
        Ok(())
    }

    pub(super) fn advance_at_end(&mut self) {
        match self.state.preferences.playback_end {
            PlaybackEnd::Pause => {
                self.state.paused = true;
            }
            PlaybackEnd::Exit => {
                self.close_player_now();
            }
            PlaybackEnd::Next => {
                // EOF consumes the entire physical file, including every chapter. Do
                // not reopen a later queue item that points back into that same file.
                let next = self
                    .queue
                    .iter()
                    .enumerate()
                    .skip(self.state.player.queue_index.max(0) as usize)
                    .find(|(_, entry)| {
                        self.current_source()
                            .is_none_or(|s| s.url != entry.source.url)
                    })
                    .map(|(index, _)| index as i64 + 1);
                if let Some(next) = next {
                    if let Err(error) = self.play_queue(next, false) {
                        self.state.paused = true;
                        self.notify(Notice::OperationFailed {
                            reason: error.message,
                        });
                    }
                } else {
                    self.state.paused = true;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filenames_sort_by_number_and_keep_specials() {
        let mut files = ["EP10.mkv", "EP2.mkv", "EP01.mkv", "SP1.mkv"];
        files.sort_by(|a, b| natural(a, b));
        assert_eq!(files, ["EP01.mkv", "EP2.mkv", "EP10.mkv", "SP1.mkv"]);
        assert!(video(Path::new("show.MKV")));
        assert!(!video(Path::new("show.xml")));
    }

    #[test]
    fn folder_url_lists_and_sorts_non_file_scheme_entries() {
        struct MockOpener;
        impl bern::files::Opener for MockOpener {
            fn name(&self, url: &str) -> Option<String> {
                url.rsplit('/').next().map(str::to_string)
            }
            fn open(&self, url: &str) -> Result<bern::files::SourceFile, CommandError> {
                Err(CommandError::new("source_unavailable", url.to_string()))
            }
            fn list(&self, url: &str) -> Result<Vec<bern::files::Entry>, CommandError> {
                if url != "mock-content-queue://tree/anime" {
                    return Err(CommandError::new("not_a_folder", url.to_string()));
                }
                let entry = |name: &str, folder: bool| bern::files::Entry {
                    url: format!("mock-content-queue://doc/{name}"),
                    name: name.to_string(),
                    path: name.to_string(),
                    folder,
                    size: if folder { 0 } else { 100 },
                    modified: None,
                };
                Ok(vec![
                    entry("EP10.mkv", false),
                    entry("notes.txt", false),
                    entry("Season 2", true),
                    entry("EP2.MP4", false),
                    entry("EP01.mkv", false),
                ])
            }
        }

        bern::files::install("mock-content-queue", MockOpener);
        let entries = folder_url("mock-content-queue://tree/anime").expect("list mock folder");
        let titles: Vec<_> = entries.iter().map(|e| e.title.as_str()).collect();
        let urls: Vec<_> = entries.iter().map(|e| e.source.url.as_str()).collect();
        assert_eq!(titles, vec!["EP01", "EP2", "EP10"]);
        assert_eq!(
            urls,
            vec![
                "mock-content-queue://doc/EP01.mkv",
                "mock-content-queue://doc/EP2.MP4",
                "mock-content-queue://doc/EP10.mkv",
            ]
        );
        assert_eq!(
            folder_url("mock-content-queue://doc/EP01.mkv")
                .err()
                .expect("expected error")
                .code,
            "not_a_folder"
        );
    }
}
