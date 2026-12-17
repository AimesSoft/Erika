//! Interface of the anime module: the home page with its stage and today's
//! timeline, the details of a show, and the week of new shows. Sizes follow
//! the design's desktop prototype (`design/app.html`, Apple, 1280 × 800).

use bern::prelude::*;
use erika_anime_protocol::anime::{self, BackTo, Score, WatchStatus};
use erika_protocol::erika;
mod provider_editor;
use provider_editor::*;

/// Drafts of the anime module's pages.
#[bern::session]
pub struct AnimeDraft {
    /// Canonical UUID at the leading edge of the film.
    pub episode: String,
    pub film_page: i64,
    pub episode_list_pos: String,
    pub episode_jump: String,
    /// The review being written, started from the one on Bangumi.
    pub review: String,
}

/// Mounted everywhere: the clock that moves "now" along today's timeline
/// and turns the schedule over to the next broadcast day.
#[component]
pub fn anime_clock(anime: anime::Client) -> impl View {
    ui! {
        Stack {
            Timer(interval: 10) => anime.tick()
        }
    }
}

/// The home page: the stage and today's timeline, or the details of the
/// show opened from them.
#[component]
pub fn home_page(app: erika::Client, anime: anime::Client) -> impl View {
    ui! {
        // A foldable open flat shows the details in its right half; a
        // window with a sidebar covers it with them, leaving this page as it
        // is underneath.
        if anime.opened != "" && !anime.opened_from_schedule && anime.back == BackTo::Home && !window.unfolded && (window.compact || window.tv) {
            Stack(appearance: dark, tint: text.primary, appear: detail_in, disappear: detail_out) {
                details(app: app, anime: anime)
            }
        } else {
            home(app: app, anime: anime)
        }
    }
}

#[component]
pub fn home(app: erika::Client, anime: anime::Client) -> impl View {
    ui! {
        // By the window, as the shell chooses: beside a sidebar the page is
        // the desktop's however little room the sidebar leaves it. The
        // television shows the desktop's stage, larger (design 6.2 `TV`).
        if window.compact {
            phone_home(app: app, anime: anime)
        } else {
            desktop_home(app: app, anime: anime)
        }
    }
}

#[component]
pub fn desktop_home(app: erika::Client, anime: anime::Client) -> impl View {
    ui! {
        ScrollView(appear: page_in) {
            // A television's page keeps the overscan's 56 points (`.x-page`).
            Column(gap: 0, padding_x: if window.tv { 56 } else if window.medium { 24 } else { 32 }, padding_y: 6) {
                Row(gap: 14, align: baseline) {
                    Text(content: tr! { "zh-Hans" => "首页", "en" => "Home" }, style: large_title)
                    Text(content: tr! { "zh-Hans" => "{today, date, EEE · M 月 d 日}", "en" => "{today, date, EEE · MMM d}"; today: anime.today }, emphasis: secondary)
                    Spacer
                }
                Canvas(height: 18)
                Row(gap: 10, align: baseline) {
                    Text(content: tr! { "zh-Hans" => "最近观看", "en" => "Recently watched" }, style: title3)
                    Spacer
                    Button(id: watch_history, label: tr! { "zh-Hans" => "观看记录 ›", "en" => "History ›" }, prominence: plain, variant: more_link, anchor: watch_history) => anime.show_watch_history(true)
                }
                Canvas(height: 12)
                if anime.has_stage {
                    stage(anime: anime)
                } else {
                    stage_empty(height: if window.tv { 240.0 } else { 200.0 }, edge_height: if window.tv { 238.0 } else { 198.0 }, dash_height: if window.tv { 220.0 } else { 180.0 })
                }
                Canvas(height: 30)
                timeline(app: app, anime: anime)
                // The other modules' sections, as the library's recently added.
                Slot(id: home_sections)
                Canvas(height: 32)
            }
        }
    }
}

/// "Continue watching": the show on the stage, and the others beside it.
#[component]
pub fn stage(anime: anime::Client) -> impl View {
    ui! {
        // A tablet held upright has no room beside the frame.
        if window.medium {
            Column(gap: 16) {
                phone_stage(anime: anime)
                stage_side(anime: anime)
            }
        } else {
            // A television's stage is 560 × 315 with 36 points beside it
            // (`.h-stage`, `.h-frame` on the television).
            Row(gap: if window.tv { 36 } else { 28 }, align: top) {
                stage_frame(anime: anime)
                stage_side(anime: anime)
            }
        }
    }
}

/// Empty dashed frame shown under "Recently watched" when no history exists.
#[component]
pub fn stage_empty(height: f64, edge_height: f64, dash_height: f64) -> impl View {
    ui! {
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
            Column(gap: 8, align: center) {
                Stack(variant: pure_symbol, width: 40, height: 40, align: center) {
                    Label(title: tr! { "zh-Hans" => "最近观看", "en" => "Recently watched" }, icon: "play.rectangle", display: icon, font_size: 32)
                }
                Text(content: tr! { "zh-Hans" => "暂无观看记录", "en" => "No watch history yet" }, emphasis: secondary)
            }
        }
    }
}

/// Detailed watch history sheet opened from the home page or foldable stage column.
#[component]
pub fn watch_history_modal(anime: anime::Client) -> impl View {
    ui! {
        Modal(width: 640, cover: compact, from: watch_history) {
            Column(gap: 12, padding: 18) {
                Row(gap: 10, align: center) {
                    Text(content: tr! { "zh-Hans" => "观看记录", "en" => "Watch History" }, style: title3)
                    if anime.has_watch_history {
                        Text(content: tr! { "zh-Hans" => "{count} 条", "en" => "{count}"; count: anime.watch_history_count }, style: caption, emphasis: secondary)
                    }
                    Spacer
                }
                if anime.has_watch_history {
                    Column(height: 420) {
                        ScrollView {
                            Column(gap: 4) {
                                ForEach(items: anime.watch_history, key: url) |item| {
                                    watch_history_row(anime: anime, item: item)
                                }
                            }
                        }
                    }
                } else {
                    Stack(height: 420, align: center) {
                        Column(gap: 8, align: center) {
                            Stack(variant: pure_symbol, width: 40, height: 40, align: center) {
                                Label(title: tr! { "zh-Hans" => "观看记录", "en" => "Watch History" }, icon: "play.rectangle", display: icon, font_size: 32)
                            }
                            Text(content: tr! { "zh-Hans" => "暂无观看记录", "en" => "No watch history yet" }, emphasis: secondary)
                        }
                    }
                }
            }
        } => anime.show_watch_history(false)
    }
}

#[component]
pub fn watch_history_row(anime: anime::Client, item: anime::WatchHistoryItem) -> impl View {
    ui! {
        Button(id: history_row, label: item.title, variant: row, width: fill) {
            Row(gap: 12, align: center) {
                Stack(align: bottom_leading, width: 96, height: 54, variant: thumbnail) {
                    if item.still.url != "" {
                        Image(source: item.still, width: 96, height: 54, fit: cover, corner: thumb, label: item.title)
                    } else {
                        Stack(align: center, width: 96, height: 54) {
                            Canvas(width: 96, height: 54) {
                                Shape(kind: rect, corner: thumb, fill: fill.subtle)
                            }
                            Stack(variant: pure_symbol, width: 24, height: 24, align: center) {
                                Label(title: item.title, icon: "play.rectangle", display: icon, font_size: 18)
                            }
                        }
                    }
                    if item.progress > 0.0 {
                        Rail {
                            Canvas(from: 0, to: item.progress, height: 3) {
                                Shape(kind: rect, fill: accent)
                            }
                        }
                    }
                }
                Column(gap: 3) {
                    Text(content: item.title, style: headline, lines: 1)
                    Row(gap: 8, align: center) {
                        if item.chapter != "" {
                            Text(content: item.chapter, style: caption, emphasis: secondary, lines: 1)
                        }
                        if item.left > 0 {
                            Text(content: tr! { "zh-Hans" => "剩 {left} 分钟", "en" => "{left} min left"; left: item.left }, style: caption, emphasis: secondary, lines: 1)
                        }
                        if item.watched_at != "" {
                            Text(content: item.watched_at, style: caption, emphasis: secondary, lines: 1)
                        }
                    }
                }
                Spacer
            }
            ContextMenu {
                MenuItem(id: ctx_history_play, label: tr! { "zh-Hans" => "播放", "en" => "Play" }, icon: "play.fill") => anime.play_history(item.url)
                MenuItem(id: ctx_history_details, label: tr! { "zh-Hans" => "查看番剧详情", "en" => "Show Details" }, icon: "info.circle", enabled: item.work_id != "") => anime.open_from_history(item.work_id)
                Divider
                MenuItem(id: ctx_history_remove, label: tr! { "zh-Hans" => "移除观看记录", "en" => "Remove from History" }, icon: "trash", role: destructive) => anime.remove_history(item.url)
            }
        } => anime.play_history(item.url)
    }
}

/// The frame of what was watched last, with its way to go on: what a
/// foldable's right half shows while nothing is open there.
#[component]
pub fn stage_column(anime: anime::Client) -> impl View {
    ui! {
        ScrollView(appear: page_in) {
            Column(gap: 12, padding_x: 16, padding_y: 16) {
                Row(gap: 10, align: baseline) {
                    Text(content: tr! { "zh-Hans" => "最近观看", "en" => "Recently watched" }, style: title3)
                    Spacer
                    Button(id: fold_watch_history, label: tr! { "zh-Hans" => "观看记录 ›", "en" => "History ›" }, prominence: plain, variant: more_link, anchor: watch_history) => anime.show_watch_history(true)
                }
                if anime.has_stage {
                    phone_stage(anime: anime)
                    stage_side(anime: anime)
                } else {
                    stage_empty(height: 180.0, edge_height: 178.0, dash_height: 160.0)
                }
            }
        }
    }
}

#[component]
pub fn stage_frame(anime: anime::Client) -> impl View {
    ui! {
            Button(id: stage, label: anime.stage.title, variant: stage) {
                Stack(align: center) {
                    Stack(align: bottom_leading) {
                        Image(source: anime.stage.still, width: if window.tv { 560 } else { 528 }, height: if window.tv { 315 } else { 297 }, corner: card, fit: cover, label: anime.stage.title, hero: frame, hero_key: anime.stage.title)
                        Rail {
                            Canvas(from: 0, to: anime.stage.progress, height: 5) {
                                Shape(kind: rect, fill: accent)
                            }
                        }
                    }
                    // The television always shows the way to play, on a dark
                    // disc (`.h-hint`).
                    if window.tv {
                        Stack(width: 69, height: 69, align: center, appearance: dark) {
                            Canvas(width: 69, height: 69) {
                                Shape(kind: ellipse, fill: surface.canvas, opacity: 0.45)
                            }
                            Label(title: tr! { "zh-Hans" => "播放", "en" => "Play" }, icon: "play.fill", display: icon, style: title3)
                        }
                    } else {
                        Label(title: tr! { "zh-Hans" => "播放", "en" => "Play" }, icon: "play.fill", display: icon, style: title2, appearance: dark, reveal: hover)
                    }
                }
                ContextMenu {
                    MenuItem(id: ctx_stage_play, label: tr! { "zh-Hans" => "播放", "en" => "Play" }, icon: "play.fill") => anime.resume(anime.stage.id)
                    MenuItem(id: ctx_stage_details, label: tr! { "zh-Hans" => "查看番剧详情", "en" => "Show Details" }, icon: "info.circle") => anime.open(anime.stage.id)
                    Divider
                    MenuItem(id: ctx_stage_remove, label: tr! { "zh-Hans" => "移除观看记录", "en" => "Remove from History" }, icon: "trash", role: destructive) => anime.remove_watching(anime.stage.id)
                }
            } => anime.resume(anime.stage.id)
    }
}

#[component]
pub fn stage_side(anime: anime::Client) -> impl View {
    ui! {
            // The prototype's `528px 1fr`: this column takes the rest, so the
            // page never asks for more room than the window leaves it.
            Column(gap: 0) {
                Canvas(height: 4)
                Text(content: tr! { "zh-Hans" => "继续观看", "en" => "Continue watching" }, style: caption, emphasis: secondary)
                Canvas(height: 6)
                Text(content: anime.stage.title, style: title2, lines: 1)
                Canvas(height: 8)
                Row(gap: 6, align: baseline) {
                    if anime.stage.chapter != "" {
                        Text(content: anime.stage.chapter, mark: accent)
                    }
                    Text(content: tr! { "zh-Hans" => "剩 {left} 分钟", "en" => "{left} min left"; left: anime.stage.left }, emphasis: secondary)
                }
                Canvas(height: 16)
                Button(id: resume, label: tr! { "zh-Hans" => "继续播放", "en" => "Continue" }, icon: "play.fill", prominence: prominent, variant: primary) => anime.resume(anime.stage.id)
                Canvas(height: 24)
                Column(gap: 4) {
                    ForEach(items: anime.also, key: id) |watching| {
                        Stack(align: leading) {
                            Button(id: swap, label: watching.title, variant: row) {
                                Row(gap: 12, align: center) {
                                    Stack(align: bottom_leading, variant: thumbnail) {
                                        Image(source: watching.still, width: if window.tv { 120 } else { 96 }, height: if window.tv { 68 } else { 54 }, fit: cover, corner: thumb, label: watching.title, hero: frame, hero_key: watching.title)
                                        Rail {
                                            Canvas(from: 0, to: watching.progress, height: 3) {
                                                Shape(kind: rect, fill: accent)
                                            }
                                        }
                                        // The television's way to play it, a small disc
                                        // in the corner (`.h-pl`).
                                        if window.tv {
                                            Stack(width: 120, height: 68, align: bottom_trailing) {
                                                Column(gap: 0, padding_x: 6, padding_y: 8) {
                                                    Stack(width: 30, height: 30, align: center, appearance: dark) {
                                                        Canvas(width: 30, height: 30) {
                                                            Shape(kind: ellipse, fill: surface.canvas, opacity: 0.55)
                                                        }
                                                        Label(title: tr! { "zh-Hans" => "播放", "en" => "Play" }, icon: "play.fill", display: icon, style: caption)
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    Column(gap: 3) {
                                        Text(content: watching.title, style: headline, lines: 1)
                                        Row(gap: 6) {
                                            if watching.chapter != "" {
                                                Text(content: watching.chapter, style: caption, emphasis: secondary)
                                            }
                                            Text(content: tr! { "zh-Hans" => "剩 {left} 分钟", "en" => "{left} min left"; left: watching.left }, style: caption, emphasis: secondary)
                                        }
                                    }
                                    Spacer
                                }
                            } => anime.stage(watching.id)
                            // A pointer's way to play it at once; the remote
                            // puts it on the stage first.
                            if !window.tv {
                            Row(gap: 0, padding: 6, reveal: hover) {
                                Button(id: play_also, label: tr! { "zh-Hans" => "播放", "en" => "Play" }, variant: preview_play) {
                                    Stack(align: center, width: 96, height: 54, appearance: dark) {
                                        Label(title: tr! { "zh-Hans" => "播放", "en" => "Play" }, icon: "play.fill", display: icon, style: title3)
                                    }
                                } => anime.resume(watching.id)
                            }
                            }
                            ContextMenu {
                                MenuItem(id: ctx_also_play, label: tr! { "zh-Hans" => "播放", "en" => "Play" }, icon: "play.fill") => anime.resume(watching.id)
                                MenuItem(id: ctx_also_details, label: tr! { "zh-Hans" => "查看番剧详情", "en" => "Show Details" }, icon: "info.circle") => anime.open(watching.id)
                                Divider
                                MenuItem(id: ctx_also_remove, label: tr! { "zh-Hans" => "移除观看记录", "en" => "Remove from History" }, icon: "trash", role: destructive) => anime.remove_watching(watching.id)
                            }
                        }
                    }
                }
            }
    }
}

/// Today's shows hung on a line at the time they air, with "now" between
/// the aired and the coming.
#[component]
pub fn timeline(app: erika::Client, anime: anime::Client) -> impl View {
    ui! {
        Column(gap: 0) {
            Row(gap: 10, align: baseline) {
                Text(content: tr! { "zh-Hans" => "今日更新", "en" => "Airing today" }, style: title3)
                if anime.has_airing {
                    Text(content: tr! { "zh-Hans" => "已更新 {aired} 部 · 今晚还有 {later} 部", "en" => "{aired} aired · {later} more tonight"; aired: anime.aired_count, later: anime.later_count }, emphasis: secondary)
                }
                Spacer
                Button(id: schedule, label: tr! { "zh-Hans" => "新番表 ›", "en" => "Schedule ›" }, prominence: plain, variant: more_link) => pages.new.show()
            }
            Canvas(height: 12)
            if anime.has_airing {
                // A track longer than the page scrolls; it opens with "now"
                // in the middle, or as near it as the track reaches.
                ScrollView(axis: horizontal, indicators: mouse, open_center: anime.now_at) {
                    Column(gap: 0, width: if window.large { anime.track_wide } else { anime.track_width }) {
                        timeline_track(anime: anime)
                    }
                }
            } else {
                season_note(app: app, anime: anime)
            }
        }
    }
}

/// What the timeline or the schedule says when it has nothing to show:
/// that an account is needed, that the season is loading, why it failed,
/// or that nothing airs today at a known time.
#[component]
pub fn season_note(app: erika::Client, anime: anime::Client) -> impl View {
    ui! {
        Column(gap: 4, padding_y: 10) {
            if anime.loading {
                Text(content: tr! { "zh-Hans" => "正在载入这一季的新番…", "en" => "Loading this season's shows…" }, emphasis: secondary)
            } else {
                Text(content: tr! { "zh-Hans" => "今天没有知道播出时刻的番；新番表按星期列着这一季的全部。", "en" => "Nothing airs today at a known time; the schedule lists the whole season by day." }, emphasis: secondary)
                Text(content: anime.error, style: caption, emphasis: tertiary)
            }
        }
    }
}

/// The track of the timeline: the shows of each time side by side above
/// the ruler, a stem down to that time under them, breaks where an empty
/// stretch was shrunk, and "now" between the aired and the coming. The engine places
/// every group as a fraction of the track and gives its length; the caller
/// sizes the track and scrolls it.
#[component]
pub fn timeline_track(anime: anime::Client) -> impl View {
    ui! {
            Stack(align: top_leading) {
                Column(gap: 0) {
                    Canvas(height: 24)
                    Rail(anchor: start) {
                        ForEach(items: anime.airing, key: time, stagger: 0.06) |group| {
                            Row(gap: 8, align: top, at: group.at, appear: timeline_card_in, appear_delay: 0.22) {
                                ForEach(items: group.shows, key: id) |show| {
                                    Column(gap: 0, width: 88) {
                                        Button(id: open_airing, label: show.title, variant: poster) {
                                            Image(source: show.poster, width: 88, height: 132, fit: cover, corner: poster, label: show.title, hero: poster, hero_key: show.id)
                                            Hover(delay: 0.15) => anime.prefetch(show.id)
                                        } => anime.open(show.id)
                                        Canvas(height: 6)
                                        Text(content: show.title, style: caption, lines: 1)
                                        if show.aired {
                                            Text(content: tr! { "zh-Hans" => "已更新", "en" => "Aired" }, style: caption, emphasis: secondary, lines: 1)
                                        } else {
                                            Text(content: tr! { "zh-Hans" => "稍后", "en" => "Later" }, style: caption, emphasis: secondary, lines: 1)
                                        }
                                    }
                                }
                            }
                        }
                    }
                    // A stem from each time's posters down to its dot on the
                    // ruler, the dot hollow until they air; a bracket first
                    // joins the posters of a time.
                    Rail(anchor: start) {
                        ForEach(items: anime.airing, key: time) |group| {
                            Column(gap: 0, width: group.width, align: center, at: group.at) {
                                Canvas(height: 8)
                                Canvas(width: group.span, height: 1) {
                                    Shape(kind: rect, fill: text.placeholder)
                                }
                                Canvas(width: 1, height: 22) {
                                    Shape(kind: rect, fill: text.placeholder)
                                }
                                if group.aired {
                                    Canvas(width: 7, height: 7) {
                                        Shape(kind: ellipse, fill: text.secondary)
                                    }
                                } else {
                                    Canvas(width: 7, height: 7) {
                                        Shape(kind: ellipse, x: 0.75, y: 0.75, width: 5.5, height: 5.5, stroke: text.placeholder, stroke_width: 1.5)
                                    }
                                }
                            }
                        }
                    }
                    Canvas(height: 1, appear: timeline_rule_in, appear_delay: 0.12) {
                        Shape(kind: rect, fill: text.placeholder)
                    }
                    Rail(anchor: start) {
                        ForEach(items: anime.airing, key: time) |group| {
                            Column(gap: 0, width: group.width, align: center, at: group.at) {
                                Canvas(height: 7)
                                Text(content: tr! { "zh-Hans" => "{time, duration, hh:mm}", "en" => "{time, duration, hh:mm}"; time: group.time }, style: caption, emphasis: secondary)
                            }
                        }
                        ForEach(items: anime.breaks, key: after) |gap| {
                            Text(content: tr! { "zh-Hans" => "⋯", "en" => "⋯" }, style: caption, emphasis: tertiary, at: gap.at)
                        }
                    }
                }
                Rail(anchor: start) {
                    // The marker grows upward from the ruler after the cards.
                    Row(gap: 7, align: top, at: anime.now_at, appear: timeline_now_in, appear_delay: 0.72) {
                        Canvas(width: 2, height: 232) {
                            Shape(kind: capsule, fill: accent)
                        }
                        Text(content: tr! { "zh-Hans" => "现在 {now, duration, hh:mm}", "en" => "Now {now, duration, hh:mm}"; now: anime.now }, style: caption2, mark: accent)
                    }
                }
            }
    }
}

/// The opened show: a viewport-sized dark backdrop behind independently
/// scrolling facts, pure Liquid Glass actions and episodes.
#[component]
pub fn details(
    app: erika::Client,
    anime: anime::Client,
    #[session] draft: AnimeDraft,
) -> impl View {
    ui! {
        Stack(align: top_leading) {
            if anime.episode_jump_target != "" {
                Watch(value: anime.episode_jump_seq) => draft.episode.set(anime.episode_jump_target)
            }
            Stack(under_bars: true, align: top_leading) {
                details_wash(anime: anime)
            }
            Adaptive(id: details_layout) {
                Layout(size: compact) {
                    phone_details(anime: anime)
                }
                Layout(size: expanded) {
                    desktop_details(anime: anime)
                }
                Layout(size: tv) {
                    desktop_details(anime: anime)
                }
            }
            if anime.episode_list_open {
                episode_list_modal(app: app, anime: anime)
            }

        }
    }
}

/// Sub-window listing episodes with filtering, sorting and numeric jump.
#[component]
pub fn episode_list_modal(
    app: erika::Client,
    anime: anime::Client,
    #[session] draft: AnimeDraft,
) -> impl View {
    ui! {
        Modal(width: 640, cover: compact, from: episode_list) {
            Column(gap: 12, padding: 18) {
                if anime.episode_jump_target != "" {
                    Watch(value: anime.episode_jump_seq) => draft.episode_list_pos.set(anime.episode_jump_target)
                }
                Row(gap: 10, align: center) {
                    Text(content: tr! { "zh-Hans" => "剧集列表", "en" => "Episodes" }, style: title3)
                    if anime.show.episodes > 0 {
                        Text(content: tr! { "zh-Hans" => "{count} 话", "en" => "{count} ep"; count: anime.show.episodes }, style: caption, emphasis: secondary)
                    }
                    Spacer
                }
                if anime.has_seasons {
                    ScrollView(axis: horizontal, indicators: hidden) {
                        season_switcher_capsule(anime: anime)
                    }
                }
                Flow(gap: 10) {
                    Picker(id: episode_filter, label: tr! { "zh-Hans" => "筛选", "en" => "Filter" }, label_hidden: true, selected: anime.episode_filter, style: segmented) => anime.set_episode_filter(anime.episode_filter)
                    Picker(id: episode_sort, label: tr! { "zh-Hans" => "排序", "en" => "Sort" }, label_hidden: true, selected: anime.episode_sort, style: segmented) => anime.set_episode_sort(anime.episode_sort)
                    Spacer
                    Row(gap: 6, width: 152, align: center) {
                        TextInput(id: episode_jump, label: tr! { "zh-Hans" => "集数跳转", "en" => "Episode number" }, label_hidden: true, value: draft.episode_jump, prompt: tr! { "zh-Hans" => "输入集数跳转", "en" => "Jump to #" }) => anime.jump_to_episode(draft.episode_jump)
                        IconButton(id: episode_jump_go, icon: "chevron.right", label: tr! { "zh-Hans" => "跳转", "en" => "Jump" }, enabled: draft.episode_jump != "") => anime.jump_to_episode(draft.episode_jump)
                    }
                }
                if anime.episode_jump_error != "" {
                    Text(content: anime.episode_jump_error, style: caption, emphasis: secondary)
                }
                if anime.has_listed_episodes {
                    Column(height: 380) {
                        ScrollView(position: draft.episode_list_pos, arrival: nudge) {
                            Column(gap: 4) {
                                ForEach(items: anime.listed_episodes, key: id) |episode| {
                                    episode_list_row(anime: anime, episode: episode)
                                }
                            }
                        }
                    }
                } else {
                    Column(gap: 6, padding_y: 28, align: center) {
                        Text(content: tr! { "zh-Hans" => "没有符合筛选条件的剧集", "en" => "No episodes match this filter" }, emphasis: secondary)
                    }
                }
            }
        } => anime.show_episode_list(false)
    }
}

#[component]
pub fn episode_list_row(anime: anime::Client, episode: anime::Episode) -> impl View {
    ui! {
        Column(gap: 6) {
            if episode.season_marker != "" {
                Row(gap: 7, padding_y: 4, align: center) {
                    Canvas(width: 2, height: 14) {
                        Shape(kind: capsule, fill: text.secondary)
                    }
                    Text(content: episode.season_marker, style: caption, emphasis: secondary)
                }
            }
            Row(gap: 8, align: center) {
                if anime.hover_glow {
                    Button(id: episode_row_glow, label: episode.title, variant: episode_row, width: fill, glow: 1, glow_opacity: 0.3) {
                        episode_list_row_body(anime: anime, episode: episode)
                    } => anime.play_listed_episode(episode.id)
                } else {
                    Button(id: episode_row, label: episode.title, variant: episode_row, width: fill) {
                        episode_list_row_body(anime: anime, episode: episode)
                    } => anime.play_listed_episode(episode.id)
                }
            if anime.episode_marking {
                if episode.watched {
                    IconButton(id: row_mark_unwatched, icon: "checkmark.circle", label: tr! { "zh-Hans" => "标记为未看", "en" => "Mark as not watched" }, prominence: plain) => anime.mark_episode(episode.id, false)
                } else {
                    IconButton(id: row_mark_watched, icon: "circle", label: tr! { "zh-Hans" => "标记为已看", "en" => "Mark as watched" }, prominence: plain) => anime.mark_episode(episode.id, true)
                }
            }
        }
        }
    }
}

#[component]
pub fn episode_list_row_body(anime: anime::Client, episode: anime::Episode) -> impl View {
    ui! {
        Row(gap: 12, align: center) {
            Stack(align: bottom_leading, width: 96, height: 54, variant: phone_thumb) {
                Stack(align: center, width: 96, height: 54) {
                    Canvas(width: 96, height: 54) {
                        Shape(kind: rect, corner: thumb, fill: fill.subtle)
                    }
                    Text(content: episode.numeral, style: headline, emphasis: secondary)
                }
                Image(source: episode.still, width: 96, height: 54, fit: cover, corner: thumb, label: episode.title)
                Rail {
                    Canvas(from: 0, to: episode.progress, height: 3) {
                        Shape(kind: rect, fill: text.primary)
                    }
                }
            }
            Column(gap: 3) {
                Text(content: episode.title, style: headline, lines: 1)
                Text(content: episode.caption, style: caption, emphasis: secondary, lines: 1)
            }
            Spacer
            if anime.episode_jump_target == episode.id {
                Label(title: tr! { "zh-Hans" => "已定位", "en" => "Located" }, icon: "checkmark", display: icon)
            }
        }
    }
}

/// Quick watch-status bubble opened from the heart icon in the action capsule.
#[component]
pub fn status_popover(anime: anime::Client) -> impl View {
    ui! {
        Column(gap: 2, width: 170) {
            Button(id: status_want, label: tr! { "zh-Hans" => "想看", "en" => "Want to Watch" }) {
                Row(gap: 10, height: 34, padding_x: 6, align: center) {
                    Text(content: tr! { "zh-Hans" => "想看", "en" => "Want to Watch" })
                    Spacer
                    if anime.show.status == WatchStatus::Want {
                        Label(title: tr! { "zh-Hans" => "已选", "en" => "Selected" }, icon: "checkmark", display: icon)
                    }
                }
            } => anime.set_status(WatchStatus::Want)
            Button(id: status_watching, label: tr! { "zh-Hans" => "在看", "en" => "Watching" }) {
                Row(gap: 10, height: 34, padding_x: 6, align: center) {
                    Text(content: tr! { "zh-Hans" => "在看", "en" => "Watching" })
                    Spacer
                    if anime.show.status == WatchStatus::Watching {
                        Label(title: tr! { "zh-Hans" => "已选", "en" => "Selected" }, icon: "checkmark", display: icon)
                    }
                }
            } => anime.set_status(WatchStatus::Watching)
            Button(id: status_watched, label: tr! { "zh-Hans" => "看过", "en" => "Watched" }) {
                Row(gap: 10, height: 34, padding_x: 6, align: center) {
                    Text(content: tr! { "zh-Hans" => "看过", "en" => "Watched" })
                    Spacer
                    if anime.show.status == WatchStatus::Watched {
                        Label(title: tr! { "zh-Hans" => "已选", "en" => "Selected" }, icon: "checkmark", display: icon)
                    }
                }
            } => anime.set_status(WatchStatus::Watched)
            Button(id: status_dropped, label: tr! { "zh-Hans" => "抛弃", "en" => "Dropped" }) {
                Row(gap: 10, height: 34, padding_x: 6, align: center) {
                    Text(content: tr! { "zh-Hans" => "抛弃", "en" => "Dropped" })
                    Spacer
                    if anime.show.status == WatchStatus::Dropped {
                        Label(title: tr! { "zh-Hans" => "已选", "en" => "Selected" }, icon: "checkmark", display: icon)
                    }
                }
            } => anime.set_status(WatchStatus::Dropped)
        }
    }
}

/// Bangumi reviews popover opened from the comments icon beside status.
#[component]
pub fn comments_popover(anime: anime::Client) -> impl View {
    ui! {
        Column(gap: 12, padding: 18, height: 420) {
            Row(gap: 8, align: center) {
                Text(content: tr! { "zh-Hans" => "评论", "en" => "Comments" }, style: headline)
                Spacer
                IconButton(id: refresh_reviews, icon: "arrow.clockwise", label: tr! { "zh-Hans" => "刷新", "en" => "Refresh" }, enabled: !anime.comments_loading, prominence: plain) => anime.refresh_comments()
            }
            ScrollView {
                review_section(anime: anime)
            }
        }
    }
}

/// Combined watch-status, rating and review popover opened from the compose icon.
#[component]
pub fn rate_review_popover(anime: anime::Client, #[session] draft: AnimeDraft) -> impl View {
    ui! {
        Column(gap: 12, padding: 18) {
            if !anime.review_loading {
                Watch(value: anime.review_loading) => draft.review.set(anime.review_text)
            }
            Row(gap: 8, align: center) {
                Button(id: compose_want, label: tr! { "zh-Hans" => "想看", "en" => "Want" }, shape: capsule, height: 30) => anime.set_status(WatchStatus::Want)
                Button(id: compose_watching, label: tr! { "zh-Hans" => "在看", "en" => "Watching" }, shape: capsule, height: 30) => anime.set_status(WatchStatus::Watching)
                Button(id: compose_watched, label: tr! { "zh-Hans" => "看过", "en" => "Watched" }, shape: capsule, height: 30) => anime.set_status(WatchStatus::Watched)
                Button(id: compose_dropped, label: tr! { "zh-Hans" => "抛弃", "en" => "Dropped" }, shape: capsule, height: 30) => anime.set_status(WatchStatus::Dropped)
            }
            Divider
            if anime.can_rate {
                Row(gap: 10, align: center) {
                    Text(content: tr! { "zh-Hans" => "评分", "en" => "Score" }, style: headline)
                    Spacer
                    if anime.my_score != Score::Unrated {
                        Button(id: rating_clear, label: tr! { "zh-Hans" => "清除", "en" => "Clear" }, role: destructive, prominence: plain) => anime.pick_score(Score::Unrated)
                    }
                    if anime.fine_scores {
                        Picker(id: score_steps, label: tr! { "zh-Hans" => "评分", "en" => "Score" }, label_hidden: true, style: menu, selected: anime.my_score) {
                            PickerOption(value: Score::Ten, label: tr! { "zh-Hans" => "10 分 · 超神作", "en" => "10 · All-time best" })
                            PickerOption(value: Score::Nine, label: tr! { "zh-Hans" => "9 分 · 神作", "en" => "9 · Masterpiece" })
                            PickerOption(value: Score::Eight, label: tr! { "zh-Hans" => "8 分 · 力荐", "en" => "8 · Great" })
                            PickerOption(value: Score::Seven, label: tr! { "zh-Hans" => "7 分 · 推荐", "en" => "7 · Good" })
                            PickerOption(value: Score::Six, label: tr! { "zh-Hans" => "6 分 · 还行", "en" => "6 · Fair" })
                            PickerOption(value: Score::Five, label: tr! { "zh-Hans" => "5 分 · 不过不失", "en" => "5 · Average" })
                            PickerOption(value: Score::Four, label: tr! { "zh-Hans" => "4 分 · 较差", "en" => "4 · Poor" })
                            PickerOption(value: Score::Three, label: tr! { "zh-Hans" => "3 分 · 差", "en" => "3 · Bad" })
                            PickerOption(value: Score::Two, label: tr! { "zh-Hans" => "2 分 · 很差", "en" => "2 · Very bad" })
                            PickerOption(value: Score::One, label: tr! { "zh-Hans" => "1 分 · 不忍直视", "en" => "1 · Unwatchable" })
                        } => anime.pick_score(anime.my_score)
                    } else {
                        Picker(id: score_even, label: tr! { "zh-Hans" => "评分", "en" => "Score" }, label_hidden: true, style: menu, selected: anime.my_score) {
                            PickerOption(value: Score::Ten, label: tr! { "zh-Hans" => "10 分 · 超神作", "en" => "10 · All-time best" })
                            PickerOption(value: Score::Eight, label: tr! { "zh-Hans" => "8 分 · 力荐", "en" => "8 · Great" })
                            PickerOption(value: Score::Six, label: tr! { "zh-Hans" => "6 分 · 还行", "en" => "6 · Fair" })
                            PickerOption(value: Score::Four, label: tr! { "zh-Hans" => "4 分 · 较差", "en" => "4 · Poor" })
                            PickerOption(value: Score::Two, label: tr! { "zh-Hans" => "2 分 · 很差", "en" => "2 · Very bad" })
                        } => anime.pick_score(anime.my_score)
                    }
                }
            }
            if anime.can_review {
                if anime.review_loading {
                    Text(content: tr! { "zh-Hans" => "正在读取评价…", "en" => "Reading your review…" }, style: caption, emphasis: secondary)
                } else {
                    TextInput(id: review_field, label: tr! { "zh-Hans" => "评价", "en" => "Review" }, label_hidden: true, value: draft.review, kind: multiline, prompt: tr! { "zh-Hans" => "写下你的评价（最多 200 字）", "en" => "Write a review (up to 200 characters)" })
                }
                if anime.review_error != "" {
                    Text(content: anime.review_error, style: caption, lines: 3)
                }
                Row(gap: 10, align: center) {
                    if anime.review_text != "" {
                        Button(id: review_remove, label: tr! { "zh-Hans" => "删除评价", "en" => "Delete" }, role: destructive, prominence: plain, enabled: !anime.review_saving, clears: draft.review) => anime.submit_review("")
                    }
                    Spacer
                    if anime.review_saving {
                        Button(id: review_sending, label: tr! { "zh-Hans" => "正在提交…", "en" => "Sending…" }, enabled: false) => anime.show_review(true)
                    } else {
                        Button(id: review_send, label: tr! { "zh-Hans" => "提交", "en" => "Send" }, enabled: !anime.review_loading) => anime.submit_review(draft.review)
                    }
                }
            } else if anime.bangumi_signed_in {
                Row(gap: 10, align: center) {
                    Text(content: tr! { "zh-Hans" => "未关联 Bangumi 条目", "en" => "Not linked to Bangumi" }, style: caption, emphasis: secondary)
                    Spacer
                    if anime.can_map {
                        Button(id: review_link_bangumi, label: tr! { "zh-Hans" => "关联 Bangumi", "en" => "Link Bangumi" }, icon: "link") => anime.show_mappings(true)
                    }
                }
            } else {
                Text(content: tr! { "zh-Hans" => "登录 Bangumi 后可打分与发布评价", "en" => "Sign in to Bangumi to rate and review" }, style: caption, emphasis: secondary)
            }
        }
    }
}

/// Shared icon-only Liquid Glass action capsule beside the play button.
#[component]
pub fn detail_action_capsule(anime: anime::Client) -> impl View {
    ui! {
        ControlGroup(label: tr! { "zh-Hans" => "作品操作", "en" => "Show actions" }, height: 36) {
            PopoverButton(id: status, icon: "heart", label: anime.show.status, open: anime.status_open) {
                status_popover(anime: anime)
            } => anime.show_status(anime.status_open)
            PopoverButton(id: comments, icon: "bubble.left.and.bubble.right", label: tr! { "zh-Hans" => "评论", "en" => "Comments" }, open: anime.comments_open) {
                Column(width: if window.compact { 310.0 } else { 460.0 }) { comments_popover(anime: anime) }
            } => anime.show_comments(anime.comments_open)
            PopoverButton(id: review_rate, icon: "square.and.pencil", label: tr! { "zh-Hans" => "评价与打分", "en" => "Rate and review" }, open: anime.review_open) {
                Column(width: if window.compact { 310.0 } else { 440.0 }) { rate_review_popover(anime: anime) }
            } => anime.show_review(anime.review_open)
            if anime.can_map {
                PopoverButton(id: provider_links, icon: "link", label: tr! { "zh-Hans" => "提供方关联", "en" => "Provider links" }, open: anime.mapping_open) {
                    Column(width: if window.compact { 310.0 } else { 460.0 }) { provider_popover(anime: anime) }
                } => anime.show_mappings(anime.mapping_open)
            }
        }
    }
}

/// How the marks of the open show are syncing, under its actions.
#[component]
pub fn sync_status(anime: anime::Client) -> impl View {
    ui! {
        Column(gap: 0) {
            if anime.syncing {
                Text(content: tr! { "zh-Hans" => "正在同步观看记录…", "en" => "Syncing your watch records…" }, style: caption, emphasis: secondary, lines: 1)
            } else if anime.sync_note != "" {
                Text(content: anime.sync_note, style: caption, emphasis: secondary, lines: 3)
            }
        }
    }
}

#[component]
pub fn desktop_details(anime: anime::Client) -> impl View {
    ui! {
        if window.short || window.medium {
            ScrollView {
                Column(gap: 0, padding_y: 12) {
                    Column(gap: 0, padding_x: if window.tv { 56 } else { 32 }) {
                        desktop_details_hero(anime: anime)
                    }
                    if anime.detail_film_ready {
                        Canvas(height: 24)
                        desktop_details_film(anime: anime)
                        Canvas(height: 20)
                    }
                }
            }
        } else {
            Column(gap: 0, padding_y: 12) {
                Column(gap: 0, padding_x: if window.tv { 56 } else { 32 }) {
                    desktop_details_hero(anime: anime)
                }
                Spacer
                if anime.detail_film_ready {
                    desktop_details_film(anime: anime)
                }
            }
        }
    }
}

#[component]
pub fn desktop_details_hero(anime: anime::Client) -> impl View {
    ui! {
        Row(gap: 36, align: top) {
            Stack(variant: detail_poster, width: 212, height: 318) {
                Image(source: anime.show.poster, width: 212, height: 318, fit: cover, corner: poster, label: anime.show.title, hero: poster, hero_key: anime.hero_id)
                if anime.detail_actions_ready && anime.hover_glow {
                    Stack(width: 212, height: 318, glow: 1, glow_opacity: 0.35) {
                        Canvas(width: 212, height: 318)
                    }
                }
            }
            Column(gap: 0) {
                Canvas(height: 8)
                Stack(height: 16, align: leading) {
                    if anime.detail_body_ready {
                        detail_kind(anime: anime)
                    }
                }
                Canvas(height: 8)
                if anime.detail_body_ready && anime.show.logo.url != "" {
                    Image(source: anime.show.logo, width: 320, height: 88, fit: contain, label: anime.show.title) {
                        Text(content: anime.show.title, style: title, lines: 2)
                    }
                } else {
                    Text(content: anime.show.title, style: title, lines: 2)
                }
                if anime.detail_body_ready {
                    Canvas(height: 12)
                    Row(gap: 10, align: center, appear: fade) {
                        if anime.show.rating > 0.0 {
                            Text(content: tr! { "zh-Hans" => "★ {rating}", "en" => "★ {rating}"; rating: anime.show.rating }, style: callout)
                        }
                        if !window.medium {
                            Row(gap: 6) {
                                ForEach(items: anime.show.tags, key: name) |tag| {
                                    tag_chip(name: tag.name)
                                }
                            }
                        }
                    }
                    // Upright on a tablet the tags and the summary
                    // have only what the poster leaves them.
                    if window.medium {
                        Canvas(height: 10)
                        ScrollView(axis: horizontal, indicators: mouse) {
                            Row(gap: 6) {
                                ForEach(items: anime.show.tags, key: name) |tag| {
                                    tag_chip(name: tag.name)
                                }
                            }
                        }
                        Canvas(height: 12)
                        Column(appear: fade) {
                            Text(content: anime.show.summary, lines: 5)
                            detail_fetch_status(anime: anime)
                        }
                    } else {
                        Canvas(height: 12)
                        Column(width: 600, appear: fade) {
                            Text(content: anime.show.summary, lines: 5)
                            detail_fetch_status(anime: anime)
                        }
                    }
                }
                if anime.detail_actions_ready {
                    Canvas(height: 18)
                    Row(gap: 12, align: center, appear: fade) {
                        Row(width: 156) {
                            Button(id: watch, label: anime.next, icon: "play.fill", shape: capsule, height: 36, width: fill, variant: watch_capsule) => anime.play_episode(anime.next_episode)
                        }
                        detail_action_capsule(anime: anime)
                    }
                    Canvas(height: 8)
                    sync_status(anime: anime)
                }
            }
        }
    }
}

#[component]
pub fn season_switcher_capsule(anime: anime::Client) -> impl View {
    ui! {
        ControlGroup(label: tr! { "zh-Hans" => "季度切换", "en" => "Seasons" }, height: 36) {
            Row(gap: 2, padding_x: 3, align: center) {
                ForEach(items: anime.seasons, key: id) |season| {
                    Button(id: strip_season, label: season.title) {
                        if season.id == anime.selected_season {
                            Stack(variant: season_active_pill, height: 30, align: center) {
                                Row(padding_x: 13, height: 30, align: center) {
                                    Text(content: season.title, style: footnote)
                                }
                            }
                        } else {
                            Row(padding_x: 13, height: 30, align: center) {
                                Text(content: season.title, style: footnote, emphasis: secondary)
                            }
                        }
                    } => anime.select_season(season.id)
                }
            }
        }
    }
}

#[component]
pub fn desktop_details_film(anime: anime::Client, #[session] draft: AnimeDraft) -> impl View {
    ui! {
        Column(gap: 0, appear: detail_film_in) {
            Row(gap: 12, padding_x: if window.tv { 56 } else { 10 }, align: center, appear: fade) {
                Spacer
                ControlGroup(label: tr! { "zh-Hans" => "剧集翻页", "en" => "Page episodes" }, height: 36) {
                    IconButton(id: film_back, icon: "chevron.left", label: tr! { "zh-Hans" => "上一页", "en" => "Previous" }) => draft.film_page.add(-1)
                    IconButton(id: film_on, icon: "chevron.right", label: tr! { "zh-Hans" => "下一页", "en" => "Next" }) => draft.film_page.add(1)
                    IconButton(id: film_list, icon: "list.bullet", label: tr! { "zh-Hans" => "剧集列表", "en" => "Episodes" }, anchor: episode_list) => anime.show_episode_list(true)
                }
            }
            Canvas(height: 4)
            // Only a mouse, which cannot drag it, gets a scroll bar.
            ScrollView(axis: horizontal, position: draft.episode, page: draft.film_page, wheel: cross, drag_scroll: true, indicators: mouse) {
                Row(gap: 26, padding_x: if window.tv { 56 } else { 32 }, padding_y: 16) {
                    ForEach(items: anime.episodes, key: id) |episode| {
                        film_entry(anime: anime, episode: episode)
                    }
                }
            }
        }
    }
}

/// Season-boundary vertical marker + episode cell for merged multi-season view.
#[component]
pub fn film_entry(anime: anime::Client, episode: anime::Episode) -> impl View {
    ui! {
        Row(gap: 18, align: top) {
            if episode.season_marker != "" {
                Row(gap: 7, align: top) {
                    Canvas(width: 2, height: if window.compact { 166.0 } else { 184.0 }) {
                        Shape(kind: capsule, fill: text.secondary)
                    }
                    Text(content: episode.season_marker, style: caption2, emphasis: secondary)
                }
            }
            film_cell(anime: anime, episode: episode)
        }
    }
}

#[component]
pub fn film_cell_thumb(episode: anime::Episode) -> impl View {
    ui! {
        Stack(align: bottom_leading, width: if window.compact { 220.0 } else { 252.0 }, height: if window.compact { 124.0 } else { 142.0 }) {
            Stack(align: center, width: if window.compact { 220.0 } else { 252.0 }, height: if window.compact { 124.0 } else { 142.0 }) {
                Canvas(width: if window.compact { 220.0 } else { 252.0 }, height: if window.compact { 124.0 } else { 142.0 }) {
                    Shape(kind: rect, fill: fill.subtle)
                }
                Text(content: episode.numeral, style: large_title, emphasis: tertiary)
            }
            Image(source: episode.still, width: if window.compact { 220.0 } else { 252.0 }, height: if window.compact { 124.0 } else { 142.0 }, fit: cover, label: episode.title)
            Rail {
                Canvas(from: 0, to: episode.progress, height: 4) {
                    Shape(kind: rect, fill: text.primary)
                }
            }
        }
    }
}

/// One cell of the film: the still of an episode reached, or its number.
/// Equal-sized cells keep the leading episode as the browsing anchor.
#[component]
pub fn film_cell(anime: anime::Client, episode: anime::Episode) -> impl View {
    ui! {
        Column(gap: 0, width: if window.compact { 220.0 } else { 252.0 }) {
            Stack(align: top_trailing) {
            if anime.hover_glow {
                Button(id: episode_cell_glow, label: episode.title, variant: film, glow: 1, glow_opacity: 0.35) {
                    film_cell_thumb(episode: episode)
                } => anime.play_episode(episode.id)
            } else {
                Button(id: episode_cell, label: episode.title, variant: film) {
                    film_cell_thumb(episode: episode)
                } => anime.play_episode(episode.id)
            }
            // The plugin that marks single episodes turns these on.
            if anime.episode_marking {
                Row(gap: 0, padding: 6) {
                    if episode.watched {
                        IconButton(id: mark_unwatched, icon: "checkmark.circle", label: tr! { "zh-Hans" => "标记为未看", "en" => "Mark as not watched" }) => anime.mark_episode(episode.id, false)
                    } else {
                        IconButton(id: mark_watched, icon: "circle", label: tr! { "zh-Hans" => "标记为已看", "en" => "Mark as watched" }) => anime.mark_episode(episode.id, true)
                    }
                }
            }
            }
            // `.et` and `.es`: the title's 14 / 19 and the caption's 11.5 / 15.
            Canvas(height: 8)
            Text(content: episode.title, style: headline, lines: 1, line_height: 19)
            Text(content: episode.caption, style: caption, emphasis: secondary, lines: 1, line_height: 15)
        }
    }
}

/// A tag of a show: words on a soft capsule.
#[component]
pub fn tag_chip(#[content] name: String) -> impl View {
    ui! {
        // The pill takes the size of its words; a drawn capsule would grow
        // and squeeze them in a row.
        Stack(align: center, variant: tag_pill) {
            Row(gap: 0, padding_x: 9, padding_y: 3) {
                Text(content: name, style: caption, emphasis: secondary, lines: 1)
            }
        }
    }
}

/// The prototype's seven-day accordion. The expanded column uses the
/// available width; the six collapsed columns stay 86 points wide.
#[component]
pub fn new_page(app: erika::Client, anime: anime::Client) -> impl View {
    ui! {
        if anime.opened != "" && anime.opened_from_schedule && !window.unfolded && (window.compact || window.tv) {
            Stack(appearance: dark, tint: text.primary, appear: detail_in, disappear: detail_out) {
                details(app: app, anime: anime)
            }
        } else if window.compact || window.medium {
            ScrollView(appear: page_in) {
                calendar_page(app: app, anime: anime)
            }
        } else {
            Stack(appear: page_in) {
                calendar_page(app: app, anime: anime)
            }
        }
    }
}

/// Wide windows give the week the space below the heading; narrow layouts
/// keep their outer scroll view and expand each day vertically.
#[component]
pub fn calendar_page(app: erika::Client, anime: anime::Client) -> impl View {
    ui! {
        Column(gap: 0) {
            if window.compact {
                Slot(id: page_header)
            }
            // On the phone the title and the season are the header's
            // (`.x-pnav` and the line under it), 14 points above the days.
            Column(gap: 0, padding_x: if window.tv { 56 } else if window.compact { 16 } else if window.medium { 24 } else { 32 }, padding_y: if window.compact { 0 } else { 6 }) {
                if window.compact {
                    Canvas(height: 14)
                } else {
                    Row(gap: 14, align: baseline) {
                        Text(content: tr! { "zh-Hans" => "新番", "en" => "New Shows" }, style: large_title)
                        Text(content: anime.season_label, emphasis: secondary, lines: 1)
                        Spacer
                    }
                    Canvas(height: 18)
                }
                if anime.loading {
                    season_note(app: app, anime: anime)
                    Canvas(height: 12)
                }
                if window.compact || window.medium {
                    Column(gap: 8) {
                        ForEach(items: anime.week, key: id) |day| {
                            calendar_vertical(anime: anime, day: day)
                        }
                    }
                } else {
                    Accordion(count: 7, selected: anime.selected_day, collapsed_width: 86, gap: 8, corner: card, animate: bouncy) {
                        ForEach(items: anime.week, key: id, stagger: 0.036) |day| {
                            Stack(align: top_leading, appear: calendar_column_in, appear_delay: 0.06) {
                                // Keep the collapsed preview column mounted at fixed width 86 so
                                // switching weekdays flips opacity instead of tearing down and
                                // synchronously rebuilding 5-7 PreviewList poster cards on every tap.
                                Rail {
                                    Column(gap: 0, from: 0, to: 1, opacity: if anime.selected_day == day.id { 0.0 } else { 1.0 }) {
                                        Canvas {
                                            Shape(kind: rounded, corner: card, fill: fill.subtle)
                                        }
                                    }
                                }
                                Column(gap: 0, width: 86, align: center, opacity: if anime.selected_day == day.id { 0.0 } else { 1.0 }) {
                                    calendar_header_collapsed(day: day)
                                    Canvas(height: 19)
                                    PreviewList(items: day.shows, key: id, item_height: 97, gap: 10, more_height: 22) |show| {
                                        Column(gap: 4, align: center) {
                                            Image(source: show.poster, width: 52, height: 78, fit: cover, corner: poster)
                                            Row(gap: 0, height: 15) {
                                                if show.timed {
                                                    Text(content: tr! { "zh-Hans" => "{time, duration, hh:mm}", "en" => "{time, duration, hh:mm}"; time: show.time }, style: caption, emphasis: secondary, lines: 1)
                                                }
                                            }
                                        }
                                    }
                                }
                                // Keep the collapsed hit-target button mounted underneath the
                                // expanded layer so collapsing a weekday flips `enabled`/`opacity`
                                // instead of tearing down and rebuilding `Button(select_day)`.
                                Rail {
                                    Column(gap: 0, from: 0, to: 1, opacity: if anime.selected_day == day.id { 0.0 } else { 1.0 }) {
                                        Button(id: select_day, label: tr! { "zh-Hans" => "展开{day, date, EEE} · {count} 部", "en" => "Expand {day, date, EEE} · {count, plural, one {# show} other {# shows}}"; day: day.date, count: day.count }, variant: calendar_day_hit, enabled: anime.selected_day != day.id) {
                                            Canvas
                                        } => anime.select_day(day.id)
                                    }
                                }
                                if anime.selected_day == day.id && anime.calendar_rows_ready {
                                    Rail {
                                        Column(gap: 0, from: 0, to: 1) {
                                            calendar_background()
                                        }
                                    }
                                    Column(gap: 0) {
                                        calendar_header(day: day)
                                        Canvas(height: 15)
                                        ScrollView {
                                            calendar_rows(anime: anime, day: day)
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                Canvas(height: if window.compact || window.medium { 48 } else { 24 })
            }
        }
    }
}

/// The expanded list has its own card background.
#[component]
pub fn calendar_background() -> impl View {
    ui! {
        Canvas {
            Shape(kind: rounded, corner: card, stroke: control.border)
        }
    }
}

/// The heading of a folded day: the same words, stacked in the column's
/// 86 points, 16 from its leading edge and running to the other, as the
/// design pads it, so "今天 · 15 部" fits.
#[component]
pub fn calendar_header_collapsed(day: anime::BroadcastDay) -> impl View {
    ui! {
        Column(gap: 0, width: 86) {
            Canvas(height: 16)
            Row(gap: 0, height: if window.tv { 46 } else { 39 }) {
            Canvas(width: 16)
            Column(gap: 0, width: 70) {
            Text(content: tr! { "zh-Hans" => "{day, date, EEE}", "en" => "{day, date, EEE}"; day: day.date }, style: title3, lines: 1)
            if day.today {
                Text(content: tr! { "zh-Hans" => "今天 · {count} 部", "en" => "Today · {count}"; count: day.count }, style: caption, emphasis: secondary, lines: 1)
            } else if day.tomorrow {
                Text(content: tr! { "zh-Hans" => "明天 · {count} 部", "en" => "Tomorrow · {count}"; count: day.count }, style: caption, emphasis: secondary, lines: 1)
            } else if day.day_after {
                Text(content: tr! { "zh-Hans" => "后天 · {count} 部", "en" => "In 2 days · {count}"; count: day.count }, style: caption, emphasis: secondary, lines: 1)
            } else {
                Text(content: tr! { "zh-Hans" => "{count} 部", "en" => "{count} shows"; count: day.count }, style: caption, emphasis: secondary, lines: 1)
            }
            }
            }
        }
    }
}

#[component]
pub fn calendar_header(day: anime::BroadcastDay) -> impl View {
    ui! {
        Column(gap: 0) {
            Canvas(height: 16)
            Row(gap: 0) {
                Canvas(width: 16, height: 39)
                Column(gap: 0) {
                    // A television's heading and line are larger (`--t-h2`,
                    // `--t-cap`).
                    Row(gap: 0, height: if window.tv { 28 } else { 24 }) {
                        Text(content: tr! { "zh-Hans" => "{day, date, EEE}", "en" => "{day, date, EEE}"; day: day.date }, style: title3, lines: 1)
                        Spacer
                    }
                    Row(gap: 3, height: if window.tv { 18 } else { 15 }) {
                        if day.today {
                            Text(content: tr! { "zh-Hans" => "今天", "en" => "Today" }, style: caption, mark: accent, lines: 1)
                            Text(content: tr! { "zh-Hans" => "· {count} 部", "en" => "· {count}"; count: day.count }, style: caption, emphasis: secondary, lines: 1)
                        } else if day.tomorrow {
                            Text(content: tr! { "zh-Hans" => "明天 · {count} 部", "en" => "Tomorrow · {count}"; count: day.count }, style: caption, emphasis: secondary, lines: 1)
                        } else if day.day_after {
                            Text(content: tr! { "zh-Hans" => "后天 · {count} 部", "en" => "In 2 days · {count}"; count: day.count }, style: caption, emphasis: secondary, lines: 1)
                        } else {
                            Text(content: tr! { "zh-Hans" => "{count} 部", "en" => "{count} shows"; count: day.count }, style: caption, emphasis: secondary, lines: 1)
                        }
                        Spacer
                    }
                }
            }
        }
    }
}

#[component]
pub fn calendar_more(count: i64) -> impl View {
    ui! {
        Stack(align: center, width: 30, height: 22) {
            Canvas {
                Shape(kind: capsule, fill: fill.strong)
            }
            Text(content: tr! { "zh-Hans" => "+{count}", "en" => "+{count}"; count: count }, style: caption, emphasis: secondary, lines: 1)
        }
    }
}

#[component]
pub fn calendar_rows(anime: anime::Client, day: anime::BroadcastDay) -> impl View {
    ui! {
        // `.n-list` (16 from the column's edges) or the phone's `.n-vbody`
        // (12, and 10 below the last). Single-column `Grid` forces `LazyGridPanel`
        // virtualization even though `calendar_rows` is shared between wide and
        // narrow layouts, keeping weekday switching under the frame budget.
        Column(gap: 0, padding_x: if window.compact { 6 } else { 10 }) {
            Grid(min_width: 1000000, gap: 0) {
                ForEach(items: day.shows, key: id) |show| {
                    Button(id: open_scheduled, label: tr! { "zh-Hans" => "{time, duration, hh:mm} · {title}", "en" => "{time, duration, hh:mm} · {title}"; time: show.time, title: show.title }, variant: calendar_row) {
                        Row(gap: 14, padding_x: 6, padding_y: 10, align: center) {
                            // `.n-row`: the time and the title at 14 / 19, the
                            // note at 11.5 / 15.
                            // A television's times are 17 points (`--t-title`).
                            Column(width: if window.tv { 52 } else { 44 }) {
                                if !show.timed {
                                    Text(content: tr! { "zh-Hans" => "—", "en" => "—" }, style: headline, emphasis: tertiary, lines: 1, line_height: if window.tv { 22 } else { 19 })
                                } else if show.aired {
                                    Text(content: tr! { "zh-Hans" => "{time, duration, hh:mm}", "en" => "{time, duration, hh:mm}"; time: show.time }, style: headline, emphasis: secondary, lines: 1, line_height: if window.tv { 22 } else { 19 })
                                } else {
                                    Text(content: tr! { "zh-Hans" => "{time, duration, hh:mm}", "en" => "{time, duration, hh:mm}"; time: show.time }, style: headline, lines: 1, line_height: if window.tv { 22 } else { 19 })
                                }
                            }
                            Image(source: show.poster, width: 58, height: 87, fit: cover, corner: poster)
                            Column(gap: 0) {
                                Text(content: show.title, style: headline, lines: 1, line_height: if window.tv { 22 } else { 19 })
                                if show.aired {
                                    Text(content: tr! { "zh-Hans" => "第 {episode} 集 · 已更新", "en" => "Episode {episode} · Updated"; episode: show.episode }, style: caption, emphasis: secondary, lines: 1, line_height: if window.tv { 18 } else { 15 })
                                } else if show.tonight && show.timed {
                                    Text(content: tr! { "zh-Hans" => "今晚更新", "en" => "Airing tonight" }, style: caption, emphasis: secondary, lines: 1, line_height: if window.tv { 18 } else { 15 })
                                } else if !show.timed {
                                    Text(content: tr! { "zh-Hans" => "播出时刻未知", "en" => "Time unknown" }, style: caption, emphasis: secondary, lines: 1, line_height: if window.tv { 18 } else { 15 })
                                } else {
                                    Text(content: tr! { "zh-Hans" => "等待更新", "en" => "Upcoming" }, style: caption, emphasis: secondary, lines: 1, line_height: if window.tv { 18 } else { 15 })
                                }
                            }
                            Spacer
                        }
                        Hover(delay: 0.15) => anime.prefetch(show.id)
                    } => anime.open_scheduled(show.id)
                }
            }
            Canvas(height: if window.compact { 10 } else { 16 })
        }
    }
}

/// The narrow layout keeps the same broadcasts and actions in a vertical
/// accordion, with the prototype's 28 × 42 cover previews in the header.
#[component]
pub fn calendar_vertical(anime: anime::Client, day: anime::BroadcastDay) -> impl View {
    ui! {
        Stack(align: top_leading, reflow: bouncy) {
            if anime.selected_day == day.id && anime.calendar_rows_ready {
                Rail {
                    Column(gap: 0, from: 0, to: 1) {
                        Stack(variant: calendar_selected) {
                            Canvas
                        }
                    }
                }
                Column(gap: 0, reflow: bouncy) {
                    calendar_vertical_header(anime: anime, day: day)
                    calendar_rows(anime: anime, day: day)
                }
            } else {
                Button(id: select_day, label: tr! { "zh-Hans" => "展开{day, date, EEE} · {count} 部", "en" => "Expand {day, date, EEE} · {count, plural, one {# show} other {# shows}}"; day: day.date, count: day.count }, variant: calendar_day) {
                    calendar_vertical_header(anime: anime, day: day)
                } => anime.select_day(day.id)
            }
        }
    }
}

#[component]
pub fn calendar_vertical_header(anime: anime::Client, day: anime::BroadcastDay) -> impl View {
    ui! {
        Row(gap: 10, padding_x: 14, height: 64) {
            Column(width: 58) {
                Text(content: tr! { "zh-Hans" => "{day, date, EEE}", "en" => "{day, date, EEE}"; day: day.date }, style: title3, lines: 1)
            }
            if day.today {
                Row(gap: 3) {
                    Text(content: tr! { "zh-Hans" => "今天", "en" => "Today" }, style: caption, mark: accent, lines: 1)
                    Text(content: tr! { "zh-Hans" => "· {count} 部", "en" => "· {count}"; count: day.count }, style: caption, emphasis: secondary, lines: 1)
                }
            } else {
                Text(content: tr! { "zh-Hans" => "{count} 部", "en" => "{count} shows"; count: day.count }, style: caption, emphasis: secondary, lines: 1)
            }
            Spacer
            if anime.selected_day != day.id {
                Row(gap: 5) {
                    ForEach(items: day.preview, key: id) |show| {
                        Image(source: show.poster, width: 28, height: 42, fit: cover, corner: poster)
                    }
                    if day.remaining > 0 {
                        calendar_more(count: day.remaining)
                    }
                }
            }
        }
    }
}

/// The phone's home page, measured from the prototype at 390 × 844
/// (`phHTML('home')`, next.css `.ph-stage`, `.ph-cards`, `.ph-tlw`): the
/// stage across the width, what it is with the main button, the others
/// being watched as cards, and today's timeline, each 16 from the edges.
#[component]
pub fn phone_home(app: erika::Client, anime: anime::Client) -> impl View {
    ui! {
        ScrollView(appear: page_in) {
            Column(gap: 0) {
                // The shell's header row scrolls with the page.
                Slot(id: page_header)
                Column(gap: 0, padding_x: 16) {
                    Row(gap: 10, align: baseline) {
                        Text(content: tr! { "zh-Hans" => "最近观看", "en" => "Recently watched" }, style: title3)
                        Spacer
                        Button(id: phone_watch_history, label: tr! { "zh-Hans" => "观看记录", "en" => "History" }, anchor: watch_history) {
                            Text(content: tr! { "zh-Hans" => "观看记录 ›", "en" => "History ›" }, font_size: 13, emphasis: secondary)
                        } => anime.show_watch_history(true)
                    }
                    Canvas(height: 12)
                }
                if anime.has_stage {
                Column(gap: 0, padding_x: 16) {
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
                } else {
                Column(gap: 0, padding_x: 16) {
                    stage_empty(height: 140.0, edge_height: 138.0, dash_height: 120.0)
                }
                }
                Column(gap: 0, padding_x: 16) {
                    Canvas(height: if anime.has_stage { 32.7 } else { 24.0 })
                    Row(gap: 10, align: baseline) {
                        Text(content: tr! { "zh-Hans" => "今日更新", "en" => "Airing today" }, style: title3)
                        Spacer
                        Button(id: phone_schedule, label: tr! { "zh-Hans" => "新番表", "en" => "Schedule" }) {
                            Text(content: tr! { "zh-Hans" => "新番表 ›", "en" => "Schedule ›" }, font_size: 13, emphasis: secondary)
                        } => pages.new.show()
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
                // The other modules' sections, as the library's recently added.
                Slot(id: home_sections)
                Canvas(height: 24)
            }
        }
    }
}

/// A fixed, edge-to-edge backdrop, not part of the scrolling document.
/// Only its edges disappear into the canvas; the middle keeps the artwork.
#[component]
pub fn details_wash(anime: anime::Client) -> impl View {
    ui! {
        Stack(align: top_leading) {
            Canvas {
                Shape(kind: rect, fill: surface.canvas)
            }
            if anime.detail_wash_ready {
                if anime.show.backdrop.url != "" {
                    if anime.show.poster_thumb.url != "" {
                        Image(source: anime.show.poster_thumb, fit: cover, blur: 48)
                    }
                    Image(source: anime.show.backdrop, fit: cover)
                    Canvas {
                        Shape(kind: rect, fill: surface.canvas, opacity: 0.2)
                    }
                    Rail(axis: horizontal) {
                        Canvas(from: 0, to: 0.62) {
                            Shape(kind: rect, fill: surface.canvas, fade: right, opacity: 0.56)
                        }
                    }
                } else {
                    Canvas {
                        Shape(kind: rect, fill_from: anime.show.poster, opacity: 0.34)
                    }
                }
                Rail(axis: vertical) {
                    Canvas(from: 0.58, to: 1) {
                        Shape(kind: rect, fill: surface.canvas, fade: up, opacity: 0.88)
                    }
                }
            }
        }
    }
}

/// `.ph-stage .h-frame`: 16 : 9 across the width, the card corner, the
/// progress along its foot (5 points over a 35 % black track) and the
/// play hint always shown (64 points, 45 % black), since touch has no hover.
#[component]
pub fn phone_stage(anime: anime::Client) -> impl View {
    ui! {
        Button(id: phone_stage, label: anime.stage.title, variant: stage) {
            Stack(align: center) {
                Stack(align: bottom_leading) {
                    Image(source: anime.stage.still, aspect: 1.7777777778, corner: card, fit: cover, label: anime.stage.title, hero: frame, hero_key: anime.stage.title)
                    Stack(appearance: dark) {
                        Canvas(height: 5) {
                            Shape(kind: rect, fill: surface.canvas, opacity: 0.35)
                        }
                    }
                    Rail {
                        Canvas(from: 0, to: anime.stage.progress, height: 5) {
                            Shape(kind: rect, fill: accent)
                        }
                    }
                }
                Stack(width: 64, height: 64, appearance: dark) {
                    Canvas(width: 64, height: 64) {
                        Shape(kind: ellipse, fill: surface.canvas, opacity: 0.45)
                    }
                    Label(title: tr! { "zh-Hans" => "播放", "en" => "Play" }, icon: "play.fill", display: icon, font_size: 28)
                }
            }
            ContextMenu {
                MenuItem(id: ctx_phone_stage_play, label: tr! { "zh-Hans" => "播放", "en" => "Play" }, icon: "play.fill") => anime.resume(anime.stage.id)
                MenuItem(id: ctx_phone_stage_details, label: tr! { "zh-Hans" => "查看番剧详情", "en" => "Show Details" }, icon: "info.circle") => anime.open(anime.stage.id)
                Divider
                MenuItem(id: ctx_phone_stage_remove, label: tr! { "zh-Hans" => "移除观看记录", "en" => "Remove from History" }, icon: "trash", role: destructive) => anime.remove_watching(anime.stage.id)
            }
        } => anime.resume(anime.stage.id)
    }
}

/// One card of `.ph-cards`: a 168 × 94.5 thumbnail (12-point corners,
/// 4-point progress, a 30-point play button 8 and 10 from the corner),
/// then the title (13 / 19, semibold) and how far it is.
#[component]
pub fn phone_card(anime: anime::Client, watching: anime::Watching) -> impl View {
    ui! {
        Stack(align: top_leading) {
            Button(id: phone_swap, label: watching.title, variant: phone_card) {
                Column(gap: 0, width: 168) {
                    Stack(align: bottom_leading, variant: phone_thumb) {
                        Image(source: watching.still, width: 168, height: 94.5, fit: cover, corner: 12, label: watching.title, hero: frame, hero_key: watching.title)
                        Stack(appearance: dark) {
                            Canvas(height: 4) {
                                Shape(kind: rect, fill: surface.canvas, opacity: 0.35)
                            }
                        }
                        Rail {
                            Canvas(from: 0, to: watching.progress, height: 4) {
                                Shape(kind: rect, fill: accent)
                            }
                        }
                    }
                    Canvas(height: 8.6)
                    Text(content: watching.title, style: headline, font_size: 13, lines: 1)
                    Canvas(height: 4)
                    Row(gap: 6) {
                        if watching.chapter != "" {
                            Text(content: watching.chapter, style: caption, emphasis: secondary, lines: 1)
                        }
                        Text(content: tr! { "zh-Hans" => "剩 {left} 分钟", "en" => "{left} min left"; left: watching.left }, style: caption, emphasis: secondary, lines: 1)
                    }
                }
            } => anime.stage(watching.id)
            Stack(align: bottom_trailing, width: 168, height: 94.5) {
                Column(gap: 0, align: trailing) {
                    Row(gap: 0) {
                        Button(id: phone_play_also, label: tr! { "zh-Hans" => "直接播放", "en" => "Play" }, variant: preview_play) {
                            Stack(width: 30, height: 30, appearance: dark) {
                                Canvas(width: 30, height: 30) {
                                    Shape(kind: ellipse, fill: surface.canvas, opacity: 0.55)
                                }
                                Label(title: tr! { "zh-Hans" => "直接播放", "en" => "Play" }, icon: "play.fill", display: icon, font_size: 15)
                            }
                        } => anime.resume(watching.id)
                        Canvas(width: 8, height: 1)
                    }
                    Canvas(width: 1, height: 10)
                }
            }
            ContextMenu {
                MenuItem(id: ctx_phone_card_play, label: tr! { "zh-Hans" => "播放", "en" => "Play" }, icon: "play.fill") => anime.resume(watching.id)
                MenuItem(id: ctx_phone_card_details, label: tr! { "zh-Hans" => "查看番剧详情", "en" => "Show Details" }, icon: "info.circle") => anime.open(watching.id)
                Divider
                MenuItem(id: ctx_phone_card_remove, label: tr! { "zh-Hans" => "移除观看记录", "en" => "Remove from History" }, icon: "trash", role: destructive) => anime.remove_watching(watching.id)
            }
        }
    }
}

/// The phone's details (`detailHTML(…, true)`, next.css `.d-head`,
/// `.d-acts`, `.d-strip`): the poster 118 × 177 beside its facts, the main
/// button across, the status, rating and more, the synopsis, then the
/// film, which is the desktop's. The wash of the poster's color lies
/// behind the shell's header row too, which the page holds at its top.
#[component]
pub fn phone_details(anime: anime::Client, #[session] draft: AnimeDraft) -> impl View {
    ui! {
        ScrollView(appear: page_in) {
            Stack(align: top_leading) {
            Column(gap: 0) {
                // Beside the page that opened them the details close by
                // themselves; the rest of the header stays on that page.
                if window.unfolded {
                    Canvas(height: 7)
                    Row(gap: 0, padding_x: 16, height: 48, align: center) {
                        IconButton(id: fold_back, icon: "chevron.left", font_size: 18, height: 44, label: anime.back) => anime.close()
                        Spacer
                    }
                } else if window.compact {
                    Slot(id: page_header)
                }
                Column(gap: 0, padding_x: 16) {
                    Canvas(height: 8)
                    Row(gap: 16, align: top) {
                        if anime.hover_glow {
                            Stack(variant: detail_poster, width: 118, height: 177, glow: 1, glow_opacity: 0.35) {
                                Image(source: anime.show.poster, width: 118, height: 177, fit: cover, corner: poster, label: anime.show.title, hero: poster, hero_key: anime.hero_id)
                            }
                        } else {
                            Stack(variant: detail_poster, width: 118, height: 177) {
                                Image(source: anime.show.poster, width: 118, height: 177, fit: cover, corner: poster, label: anime.show.title, hero: poster, hero_key: anime.hero_id)
                            }
                        }
                        // Use the space left by the poster, including narrow
                        // phones and foldable columns, not a prototype width.
                        Column(gap: 0) {
                            Canvas(height: 4)
                            Stack(height: 16, align: leading) {
                                if anime.detail_body_ready {
                                    detail_kind(anime: anime)
                                }
                            }
                            Canvas(height: 6)
                            if anime.show.logo.url != "" {
                                Image(source: anime.show.logo, height: 72, aspect: 3.0555555556, fit: contain, label: anime.show.title) {
                                    Text(content: anime.show.title, style: title3, font_size: 21, lines: 2)
                                }
                            } else {
                                Text(content: anime.show.title, style: title3, font_size: 21, lines: 2)
                            }
                            if anime.detail_body_ready {
                                Canvas(height: 8)
                                Row(gap: 10, align: center) {
                                    if anime.show.rating > 0.0 {
                                        Text(content: tr! { "zh-Hans" => "★ {rating}", "en" => "★ {rating}"; rating: anime.show.rating }, style: headline, font_size: 16)
                                    }
                                }
                                Canvas(height: 8)
                                ScrollView(axis: horizontal, indicators: mouse) {
                                    Row(gap: 6) {
                                        ForEach(items: anime.show.tags, key: name) |tag| {
                                            tag_chip(name: tag.name)
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if anime.detail_actions_ready {
                        Canvas(height: 16)
                        Row(gap: 10, align: center) {
                            Button(id: phone_watch, label: anime.next, icon: "play.fill", shape: capsule, height: 36, width: fill) => anime.play_episode(anime.next_episode)
                            detail_action_capsule(anime: anime)
                        }
                        Canvas(height: 6)
                        sync_status(anime: anime)
                    }
                    Canvas(height: 14)
                    Text(content: anime.show.summary, font_size: 13, line_height: 18, lines: 5)
                    if anime.detail_body_ready {
                        detail_fetch_status(anime: anime)
                    }
                    if anime.detail_film_ready {
                        Canvas(height: 24)
                        Row(gap: 10, align: center) {
                            Spacer
                            ControlGroup(label: tr! { "zh-Hans" => "剧集翻页", "en" => "Page episodes" }, height: 36) {
                                IconButton(id: phone_film_back, icon: "chevron.left", label: tr! { "zh-Hans" => "上一页", "en" => "Previous" }) => draft.film_page.add(-1)
                                IconButton(id: phone_film_on, icon: "chevron.right", label: tr! { "zh-Hans" => "下一页", "en" => "Next" }) => draft.film_page.add(1)
                                IconButton(id: phone_film_list, icon: "list.bullet", label: tr! { "zh-Hans" => "剧集列表", "en" => "Episodes" }, anchor: episode_list) => anime.show_episode_list(true)
                            }
                        }
                        Canvas(height: 6)
                    }
                }
                if anime.detail_film_ready {
                    // `.d-strip`: 21.5 points above and below the cells; a
                    // scroll bar only for a mouse.
                    ScrollView(axis: horizontal, position: draft.episode, page: draft.film_page, wheel: cross, drag_scroll: true, indicators: mouse) {
                        Row(gap: 30, padding_x: 16, padding_y: 21.5) {
                            ForEach(items: anime.episodes, key: id) |episode| {
                                film_entry(anime: anime, episode: episode)
                            }
                        }
                    }
                }
                Canvas(height: 32)
            }
            }
        }
    }
}

/// Content kind and only a known premiere date: missing metadata is not 1970.
#[component]
pub fn detail_kind(anime: anime::Client) -> impl View {
    ui! {
        Row(gap: 6, align: baseline) {
            if anime.show.movie {
                Text(content: tr! { "zh-Hans" => "电影", "en" => "Film" }, style: caption, emphasis: secondary)
            } else {
                Text(content: tr! { "zh-Hans" => "剧集", "en" => "Series" }, style: caption, emphasis: secondary)
            }
            if anime.selected_season_title != "" {
                Text(content: anime.selected_season_title, style: caption, emphasis: secondary)
            }
            if anime.show.has_premiere {
                Text(content: tr! { "zh-Hans" => "{premiere, date, y 年 M 月}", "en" => "{premiere, date, MMM y}"; premiere: anime.show.premiere }, style: caption, emphasis: secondary)
            }
        }
    }
}

#[component]
pub fn detail_fetch_status(anime: anime::Client) -> impl View {
    ui! {
        Column(gap: 8) {
            if anime.details_failed {
                Text(content: anime.details_error, style: caption, emphasis: secondary)
                Button(id: retry_details, label: tr! { "zh-Hans" => "重试", "en" => "Retry" }, icon: "arrow.triangle.2.circlepath") => anime.refresh_details()
            }
        }
    }
}

#[component]
pub fn review_section(anime: anime::Client) -> impl View {
    ui! {
        Column(gap: 14) {
            if anime.comments_loading {
                Text(content: tr! { "zh-Hans" => "正在更新评论…", "en" => "Updating comments…" }, style: caption, emphasis: secondary)
            } else if !anime.has_comments {
                Text(content: tr! { "zh-Hans" => "暂无评论", "en" => "No comments yet" }, emphasis: secondary)
            }
            Text(content: anime.comments_error, style: caption, emphasis: secondary)
            ForEach(items: anime.comments, key: id) |comment| {
                Column(gap: 8) {
                    Row(gap: 10, align: center) {
                        Image(source: comment.avatar, width: 32, height: 32, fit: cover, corner: poster, label: comment.author)
                        Text(content: comment.author, style: headline, lines: 1)
                        Spacer
                        if comment.rating > 0 {
                            Text(content: tr! { "zh-Hans" => "★ {rating}", "en" => "★ {rating}"; rating: comment.rating }, style: caption)
                        }
                        Text(content: comment.updated, style: caption, emphasis: secondary)
                    }
                    Text(content: comment.text, emphasis: secondary)
                    Divider
                }
            }
        }
    }
}
