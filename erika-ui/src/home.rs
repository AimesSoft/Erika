//! Shell-owned home page: always offers a compact drag-and-drop / open
//! playback banner at the top, followed by watch history (the rich stage when
//! the anime runtime is active, or the lightweight pure-mode recents strip
//! otherwise), today's airing timeline when New Shows is enabled, and any
//! module home sections (such as the library's recently added row).
use crate::pure::{PureDraft, pure_recents, pure_recents_props};
use crate::{ErikaDraft, MainPage};
use bern::prelude::*;
#[cfg(feature = "bern-module-anime")]
use erika_anime_protocol::anime::{self, BackTo};
#[cfg(feature = "bern-module-anime")]
use erika_anime_ui::{
    details, details_props, phone_card, phone_card_props, phone_stage, phone_stage_props,
    season_note, season_note_props, stage, stage_props, timeline, timeline_props, timeline_track,
    timeline_track_props,
};
use erika_protocol::erika;

/// The home page across desktop, tablet, phone and TV.
#[component]
pub fn home_page(
    app: erika::Client,
    #[cfg(feature = "bern-module-anime")] anime: anime::Client,
) -> impl View {
    ui! {
        if build.modules.anime && app.modules.anime && anime.opened != "" && !anime.opened_from_schedule && anime.back == BackTo::Home && !window.unfolded && (window.compact || window.tv || (window.short && window.medium)) {
            Stack(appearance: dark, tint: text.primary, appear: detail_in, disappear: detail_out) {
                details(app: app, anime: anime)
            }
        } else if window.compact || (window.short && window.medium) {
            phone_home(app: app, #[cfg(feature = "bern-module-anime")] anime: anime)
        } else {
            desktop_home(app: app, #[cfg(feature = "bern-module-anime")] anime: anime)
        }
    }
}

#[component]
pub fn desktop_home(
    app: erika::Client,
    #[cfg(feature = "bern-module-anime")] anime: anime::Client,
) -> impl View {
    ui! {
        ScrollView(appear: page_in) {
            // A television's page keeps the overscan's 56 points (`.x-page`).
            Column(gap: 0, padding_x: if window.tv { 56 } else if window.medium { 24 } else { 32 }, padding_y: 6) {
                Row(gap: 14, align: baseline) {
                    Text(content: tr! { "zh-Hans" => "首页", "en" => "Home" }, style: large_title)
                    if build.modules.anime && app.modules.anime {
                        Text(content: tr! { "zh-Hans" => "{today, date, EEE · M 月 d 日}", "en" => "{today, date, EEE · MMM d}"; today: anime.today }, emphasis: secondary)
                    }
                    Spacer
                }
                Canvas(height: if window.short { 10 } else { 18 })
                home_drop_banner(app: app)
                if build.modules.anime && app.modules.anime {
                    if anime.has_stage {
                        Canvas(height: if window.short { 14 } else { 24 })
                        Row(gap: 10, align: baseline) {
                            Text(content: tr! { "zh-Hans" => "最近观看", "en" => "Recently watched" }, style: title3)
                            Spacer
                            Button(id: watch_history, label: tr! { "zh-Hans" => "观看记录 ›", "en" => "History ›" }, prominence: plain, variant: more_link, anchor: watch_history) => anime.show_watch_history(true)
                        }
                        Canvas(height: if window.short { 8 } else { 12 })
                        stage(anime: anime)
                    }
                } else if app.has_recents {
                    Canvas(height: if window.short { 14 } else { 24 })
                    Row(gap: 10, align: baseline) {
                        Text(content: tr! { "zh-Hans" => "最近播放", "en" => "Recently Played" }, style: title3)
                        Spacer
                    }
                    Canvas(height: if window.short { 8 } else { 12 })
                    pure_recents(app: app)
                }
                if build.modules.anime && app.features.anime {
                    Canvas(height: if window.short { 16 } else { 30 })
                    timeline(app: app, anime: anime)
                }
                // The other modules' sections, as the library's recently added.
                Slot(id: home_sections)
                Canvas(height: if window.short { 16 } else { 32 })
            }
        }
    }
}

/// Responsive double-line rounded + dashed frame shared by the home drop
/// banner across desktop, tablet, phone and TV.
#[component]
pub fn home_drop_frame_bg(height: f64, edge_height: f64, dash_height: f64, over: bool) -> impl View {
    ui! {
        if over {
            Stack(align: center, height: height) {
                Canvas(height: height) {
                    Shape(kind: rounded, corner: card, fill: accent, opacity: 0.08)
                }
                Column(padding: 1) {
                    Canvas(height: edge_height) {
                        Shape(kind: rounded, corner: frame_edge, stroke: accent, stroke_width: 2)
                    }
                }
                Column(padding: 10) {
                    Canvas(height: dash_height) {
                        Shape(kind: rounded, corner: frame_dash, stroke: accent, stroke_width: 1.5, dash: 4.5, dash_gap: 3)
                    }
                }
            }
        } else {
            Stack(align: center, height: height) {
                Canvas(height: height) {
                    Shape(kind: rounded, corner: card, fill: fill.subtle)
                }
                Column(padding: 1) {
                    Canvas(height: edge_height) {
                        Shape(kind: rounded, corner: frame_edge, stroke: text.placeholder, stroke_width: 2)
                    }
                }
                Column(padding: 10) {
                    Canvas(height: dash_height) {
                        Shape(kind: rounded, corner: frame_dash, stroke: text.placeholder, stroke_width: 1.5, dash: 4.5, dash_gap: 3)
                    }
                }
            }
        }
    }
}

/// Compact always-visible drop/open banner at the top of the home page.
#[component]
pub fn home_drop_banner(app: erika::Client, #[session] draft: PureDraft) -> impl View {
    ui! {
        if window.tv {
            Stack(align: center, height: 144.0) {
                home_drop_frame_bg(height: 144.0, edge_height: 142.0, dash_height: 124.0, over: false)
                Row(gap: 20, padding_x: 32, align: center) {
                    Stack(variant: pure_symbol, width: 44, height: 44, align: center) {
                        Label(title: tr! { "zh-Hans" => "视频", "en" => "Video" }, icon: "play.rectangle", display: icon, font_size: 36)
                    }
                    Column(gap: 4) {
                        Text(content: tr! { "zh-Hans" => "打开一个视频", "en" => "Open a video" }, style: title3)
                        Text(content: tr! { "zh-Hans" => "打开链接，或从手机投送到电视", "en" => "Open a link, or cast from your phone" }, style: body, emphasis: secondary)
                    }
                    Spacer
                    Row(gap: 10, align: center) {
                        Button(id: home_tv_open_link, label: tr! { "zh-Hans" => "打开链接…", "en" => "Open Link…" }, icon: "link", shape: capsule, height: 42, prominence: prominent, variant: primary) => app.show_link_prompt(true)
                        if !(build.modules.anime && app.modules.anime) && app.has_recents {
                            Button(id: home_tv_continue_last, label: tr! { "zh-Hans" => "继续上次", "en" => "Continue" }, icon: "play.fill", shape: capsule, height: 42) => app.continue_last()
                        }
                    }
                }
            }
        } else {
            Drop(id: home_drop, label: tr! { "zh-Hans" => "把视频拖到这里", "en" => "Drop a video here" }, value: draft.file, files: "video", over: draft.over) {
                if window.medium && window.short {
                    Stack(align: center, height: 82.0, nudge: draft.over) {
                        home_drop_frame_bg(height: 82.0, edge_height: 80.0, dash_height: 62.0, over: draft.over)
                        Row(gap: 12, padding_x: 20, align: center) {
                            Stack(variant: pure_symbol, width: 28, height: 28, align: center) {
                                Label(title: tr! { "zh-Hans" => "视频", "en" => "Video" }, icon: "play.rectangle", display: icon, font_size: 24)
                            }
                            Text(content: tr! { "zh-Hans" => "打开视频", "en" => "Open Video" }, style: headline)
                            Spacer
                            Row(gap: 8, align: center) {
                                Button(id: home_medium_short_open_file, label: tr! { "zh-Hans" => "打开文件", "en" => "Open File" }, icon: "folder", shape: capsule, height: 34, prominence: prominent, variant: primary, pick: draft.file, files: "video") => app.open_file(draft.file)
                                Button(id: home_medium_short_open_folder, label: tr! { "zh-Hans" => "文件夹", "en" => "Folder" }, shape: capsule, height: 32, pick: draft.folder, files: "folder") => app.open_folder(draft.folder)
                                Button(id: home_medium_short_open_link, label: tr! { "zh-Hans" => "链接", "en" => "Link" }, shape: capsule, height: 32) => app.show_link_prompt(true)
                            }
                        }
                    }
                } else if window.medium {
                    Stack(align: center, height: 148.0, nudge: draft.over) {
                        home_drop_frame_bg(height: 148.0, edge_height: 146.0, dash_height: 128.0, over: draft.over)
                        Column(gap: 12, padding_x: 22, align: center) {
                            Row(gap: 10, align: center) {
                                Stack(variant: pure_symbol, width: 32, height: 32, align: center) {
                                    Label(title: tr! { "zh-Hans" => "视频", "en" => "Video" }, icon: "play.rectangle", display: icon, font_size: 26)
                                }
                                Text(content: tr! { "zh-Hans" => "把视频拖到这里", "en" => "Drop a video here" }, style: title3)
                            }
                            Row(gap: 8, align: center) {
                                Button(id: home_medium_open_file, label: tr! { "zh-Hans" => "打开文件", "en" => "Open File" }, icon: "folder", shape: capsule, height: 34, prominence: prominent, variant: primary, pick: draft.file, files: "video") => app.open_file(draft.file)
                                Button(id: home_medium_open_folder, label: tr! { "zh-Hans" => "打开文件夹", "en" => "Open Folder" }, shape: capsule, height: 32, pick: draft.folder, files: "folder") => app.open_folder(draft.folder)
                                Button(id: home_medium_open_link, label: tr! { "zh-Hans" => "打开链接…", "en" => "Open Link…" }, shape: capsule, height: 32) => app.show_link_prompt(true)
                            }
                        }
                    }
                } else {
                    Stack(align: center, height: 132.0, nudge: draft.over) {
                        home_drop_frame_bg(height: 132.0, edge_height: 130.0, dash_height: 112.0, over: draft.over)
                        Row(gap: 16, padding_x: 28, align: center) {
                            Stack(variant: pure_symbol, width: 42, height: 42, align: center) {
                                Label(title: tr! { "zh-Hans" => "视频", "en" => "Video" }, icon: "play.rectangle", display: icon, font_size: 34)
                            }
                            Column(gap: 4) {
                                Text(content: tr! { "zh-Hans" => "把视频拖到这里", "en" => "Drop a video here" }, style: title3)
                                Text(content: tr! { "zh-Hans" => "支持文件、文件夹、链接和字幕", "en" => "Files, folders, links and subtitles" }, style: caption, emphasis: secondary)
                            }
                            Spacer
                            Row(gap: 8, align: center) {
                                Button(id: home_open_file, label: tr! { "zh-Hans" => "打开文件", "en" => "Open File" }, icon: "folder", shape: capsule, height: 34, prominence: prominent, variant: primary, pick: draft.file, files: "video") => app.open_file(draft.file)
                                Button(id: home_open_folder, label: tr! { "zh-Hans" => "打开文件夹", "en" => "Open Folder" }, shape: capsule, height: 32, pick: draft.folder, files: "folder") => app.open_folder(draft.folder)
                                Button(id: home_open_link, label: tr! { "zh-Hans" => "打开链接…", "en" => "Open Link…" }, shape: capsule, height: 32) => app.show_link_prompt(true)
                            }
                        }
                    }
                }
            } => app.open_file(draft.file)
        }
    }
}

/// Compact drop/open card at the top of the phone home page.
#[component]
pub fn phone_home_drop_banner(app: erika::Client, #[session] pure: PureDraft) -> impl View {
    ui! {
        Drop(id: phone_home_drop, label: tr! { "zh-Hans" => "打开一个视频", "en" => "Open a video" }, value: pure.file, files: "video", over: pure.over) {
            Stack(align: center, height: 138.0, nudge: pure.over) {
                home_drop_frame_bg(height: 138.0, edge_height: 136.0, dash_height: 118.0, over: pure.over)
                Column(gap: 12, padding_x: 18, align: center) {
                    Row(gap: 10, align: center) {
                        Stack(variant: pure_symbol, width: 32, height: 32, align: center) {
                            Label(title: tr! { "zh-Hans" => "视频", "en" => "Video" }, icon: "play.rectangle", display: icon, font_size: 26)
                        }
                        Text(content: tr! { "zh-Hans" => "打开一个视频", "en" => "Open a video" }, style: headline)
                    }
                    Row(gap: 8, align: center) {
                        Button(id: phone_home_open_file, label: tr! { "zh-Hans" => "打开文件", "en" => "Open File" }, icon: "folder", shape: capsule, height: 34, prominence: prominent, variant: phone_main, pick: pure.file, files: "video") => app.open_file(pure.file)
                        Button(id: phone_home_open_folder, label: tr! { "zh-Hans" => "文件夹", "en" => "Folder" }, shape: capsule, height: 32, pick: pure.folder, files: "folder") => app.open_folder(pure.folder)
                        Button(id: phone_home_open_link, label: tr! { "zh-Hans" => "链接", "en" => "Link" }, shape: capsule, height: 32) => app.show_link_prompt(true)
                    }
                }
            }
        } => app.open_file(pure.file)
    }
}

/// Lightweight recently-played list shown on the phone home page when neither
/// New Shows nor Library is enabled.
#[component]
pub fn phone_home_recents(app: erika::Client) -> impl View {
    ui! {
        Column(gap: 10, padding_x: 16) {
            Row(gap: 10, align: baseline) {
                Text(content: tr! { "zh-Hans" => "最近播放", "en" => "Recently Played" }, style: title3)
                Spacer
                Button(id: phone_home_continue_last, label: tr! { "zh-Hans" => "继续上次", "en" => "Continue" }, prominence: plain, variant: more_link) => app.continue_last()
            }
            Column(gap: 6) {
                ForEach(items: app.recents, key: name) |recent| {
                    Button(id: phone_home_recent, label: recent.name, variant: recent_row, width: fill) {
                        Row(gap: 12, align: center) {
                            Stack(align: bottom_leading, variant: phone_recent_thumb) {
                                Image(source: recent.still, width: 72, height: 40.5, fit: cover, corner: 6, label: recent.name)
                                Rail {
                                    Canvas(from: 0, to: 1, height: 3, appearance: light) {
                                        Shape(kind: rect, fill: text.primary, opacity: 0.41)
                                    }
                                }
                                Rail {
                                    Canvas(from: 0, to: recent.progress, height: 3) {
                                        Shape(kind: rect, fill: accent)
                                    }
                                }
                            }
                            Column(gap: 0) {
                                Text(content: recent.name, style: headline, font_size: 13, lines: 1, line_height: 18)
                                Text(content: tr! { "zh-Hans" => "剩 {left, duration, m:ss}", "en" => "{left, duration, m:ss} left"; left: recent.remaining }, style: caption, emphasis: secondary, line_height: 15)
                            }
                            Spacer
                        }
                    } => app.play_recent(recent.name)
                }
            }
        }
    }
}

/// The phone's home page.
#[component]
pub fn phone_home(
    app: erika::Client,
    #[cfg(feature = "bern-module-anime")] anime: anime::Client,
    #[session] draft: ErikaDraft,
) -> impl View {
    ui! {
        ScrollView(appear: page_in) {
            Column(gap: 0) {
                // The shell's header row scrolls with the page.
                Slot(id: page_header)
                Column(gap: 0, padding_x: 16) {
                    Canvas(height: 6)
                    phone_home_drop_banner(app: app)
                }
                if build.modules.anime && app.modules.anime {
                    if anime.has_stage {
                        Column(gap: 0, padding_x: 16) {
                            Canvas(height: 22)
                            Row(gap: 10, align: baseline) {
                                Text(content: tr! { "zh-Hans" => "最近观看", "en" => "Recently watched" }, style: title3)
                                Spacer
                                Button(id: phone_watch_history, label: tr! { "zh-Hans" => "观看记录", "en" => "History" }, anchor: watch_history) {
                                    Text(content: tr! { "zh-Hans" => "观看记录 ›", "en" => "History ›" }, font_size: 13, emphasis: secondary)
                                } => anime.show_watch_history(true)
                            }
                            Canvas(height: 12)
                            phone_stage(anime: anime)
                            Canvas(height: 14.5)
                            Text(content: tr! { "zh-Hans" => "继续观看", "en" => "Continue watching" }, style: caption, emphasis: secondary)
                            Canvas(height: 11)
                            Text(content: anime.stage.title, style: title3, font_size: 20, lines: 1)
                            Canvas(height: 4)
                            Row(gap: 6, align: baseline) {
                                if anime.stage.chapter != "" {
                                    Text(content: anime.stage.chapter, font_size: 13, mark: accent)
                                }
                                Text(content: tr! { "zh-Hans" => "剩 {left} 分钟", "en" => "{left} min left"; left: anime.stage.left }, font_size: 13, emphasis: secondary)
                            }
                            Canvas(height: 15.7)
                            Button(id: phone_resume, label: tr! { "zh-Hans" => "继续播放", "en" => "Continue" }, icon: "play.fill", prominence: prominent, shape: capsule, height: 42, width: fill, variant: phone_main) => anime.resume(anime.stage.id)
                            Canvas(height: 30)
                            Row(gap: 10, align: baseline) {
                                Text(content: tr! { "zh-Hans" => "也在看", "en" => "Also watching" }, style: title3)
                                Text(content: tr! { "zh-Hans" => "点一下换上舞台", "en" => "Tap one to put it on the stage" }, style: caption, emphasis: secondary)
                                Spacer
                            }
                            Canvas(height: 12)
                        }
                        // `.x-hrow`: 16 from the left edge, which it stops at, and
                        // running under the right one.
                        Row(gap: 0, align: top) {
                            Canvas(width: 16)
                            ScrollView(axis: horizontal, indicators: mouse) {
                                Row(gap: 0, align: top) {
                                    Row(gap: 12, align: top) {
                                        ForEach(items: anime.also, key: id) |watching| {
                                            phone_card(anime: anime, watching: watching)
                                        }
                                    }
                                    Canvas(width: 16)
                                }
                            }
                        }
                    }
                } else if app.has_recents {
                    Canvas(height: 22)
                    phone_home_recents(app: app)
                }
                if build.modules.anime && app.features.anime {
                    Column(gap: 0, padding_x: 16) {
                        Canvas(height: 28)
                        Row(gap: 10, align: baseline) {
                            Text(content: tr! { "zh-Hans" => "今日更新", "en" => "Airing today" }, style: title3)
                            Spacer
                            Button(id: phone_schedule, label: tr! { "zh-Hans" => "新番表", "en" => "Schedule" }) {
                                Text(content: tr! { "zh-Hans" => "新番表 ›", "en" => "Schedule ›" }, font_size: 13, emphasis: secondary)
                            } => draft.page.set(MainPage::New)
                        }
                        Canvas(height: 12)
                    }
                    // The timeline, at least the design's 900 points, opens with
                    // "now" in the middle, or as near it as the track reaches.
                    if anime.has_airing {
                        Row(gap: 0, align: top) {
                            Canvas(width: 16)
                            ScrollView(axis: horizontal, indicators: mouse, open_center: anime.now_at) {
                                Row(gap: 0) {
                                    Column(gap: 0, width: anime.track_width) {
                                        timeline_track(anime: anime)
                                    }
                                    Canvas(width: 16)
                                }
                            }
                        }
                    } else {
                        Column(gap: 0, padding_x: 16) {
                            season_note(app: app, anime: anime)
                        }
                    }
                }
                // The other modules' sections, as the library's recently added.
                Slot(id: home_sections)
                Canvas(height: 24)
            }
        }
    }
}
